#!/usr/bin/env python3
# INPUT:  unpacked Unity game directory (or APK/metadata), TOML/Lua plugin files and optional analysis dir
# OUTPUT:  structured JSON analysis (`inspect`), static rule/sandbox diagnostics (`plugin check`), and probe delegation (`profile`)
# POS:    host-side Rudroid SDK CLI for rapid adaptation & investigation without Docker Rust rebuilds
"""Rudroid host-side SDK CLI: offline inspection, static plugin validation, and profiling wrapper.

Zero third-party Python dependencies (stdlib only, Python 3.10+).
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import platform
import re
import struct
import subprocess
import sys
from pathlib import Path
from typing import Any

try:
    import tomllib  # Python 3.11+
except ImportError:  # pragma: no cover
    tomllib = None  # type: ignore[assignment]

IL2CPP_METADATA_MAGIC = 0xFAB11BAF
VALID_MODES = {
    "scale",
    "freeze",
    "force_return",
    "trace",
    "bypass",
    "temp_override",
    "string_fallback",
    "set_hfa",
}
FORBIDDEN_LUA_IDENTIFIERS = ("io.", "os.", "debug.", "dofile(", "loadfile(", "load(")


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        while chunk := f.read(65536):
            h.update(chunk)
    return h.hexdigest()


def read_cstr(blob: bytes, base: int, index: int) -> str:
    start = base + index
    if start < 0 or start >= len(blob):
        return ""
    end = blob.find(b"\x00", start)
    if end < 0:
        end = len(blob)
    return blob[start:end].decode("utf-8", errors="replace")


def parse_il2cpp_metadata(path: Path) -> dict[str, Any]:
    """Read-only parser for standard unencrypted Unity global-metadata.dat (v24..v31)."""
    data = path.read_bytes()
    if len(data) < 256:
        return {"status": "invalid", "reason": "file too small for IL2CPP global-metadata.dat"}
    magic, version = struct.unpack_from("<II", data, 0)
    if magic != IL2CPP_METADATA_MAGIC:
        return {
            "status": "unrecognized",
            "reason": f"unexpected magic 0x{magic:08x} (encrypted or non-standard metadata)",
            "magic": f"0x{magic:08x}",
        }
    if not (24 <= version <= 31):
        return {
            "status": "unsupported_version",
            "version": version,
            "reason": f"metadata version {version} is outside supported range 24..31",
        }

    # Standard Il2CppGlobalMetadataHeader offset/size pairs (int32 each):
    # [0]  magic, version (8 bytes)
    # Pair indices from byte 8 (each pair is 8 bytes = offset, size):
    #  0: stringLiteral          (off 8)
    #  1: stringLiteralData      (off 16)
    #  2: string                 (off 24)
    #  3: events                 (off 32)
    #  4: properties             (off 40)
    #  5: methods                (off 48)
    #  6: parameterDefaultValues (off 56)
    #  7: fieldDefaultValues     (off 64)
    #  8: fieldAndParameterDefaultValueData (off 72)
    #  9: fieldMarshaledSizes    (off 80)
    # 10: parameters             (off 88)
    # 11: fields                 (off 96)
    # 12: genericParameters      (off 104)
    # 13: genericParameterConstraints (off 112)
    # 14: genericContainers      (off 120)
    # 15: nestedTypes            (off 128)
    # 16: interfaces             (off 136)
    # 17: vtableMethods          (off 144)
    # 18: interfaceOffsets       (off 152)
    # 19: typeDefinitions        (off 160)
    # For v24.1..v31 (Unity 2019..6000): rgctxEntries removed in v24.2 -> images at 168, assemblies at 176.
    def pair(byte_off: int) -> tuple[int, int]:
        return struct.unpack_from("<ii", data, byte_off)

    str_off, str_size = pair(24)
    methods_off, methods_size = pair(48)
    fields_off, fields_size = pair(96)
    types_off, types_size = pair(160)
    images_off, images_size = pair(168)

    # Struct sizes vary slightly across versions:
    # Il2CppImageDefinition: v24..24.1=40B, v24.2..24.5=40B, v27+=40B (nameIndex at +0, typeStart at +8, typeCount at +12).
    # Il2CppFieldDefinition: 12B (nameIndex at +0, typeIndex at +4, token at +8) for v24.1..31.
    # Il2CppMethodDefinition:
    #   v31 (Unity 6): 36B (inserted uint32 returnParameterToken at +12 -> flags +28, parameterCount +34).
    #   v24.2..v29:    32B (flags +24, parameterCount +30).
    #   v24.0:         56B (flags +48, parameterCount +54).
    # Check 36 before 32 on v31+ because 36*8k is also divisible by 32.
    img_stride = 40
    field_stride = 12
    if version >= 31 and methods_size % 36 == 0:
        method_stride = 36
    elif methods_size % 32 == 0:
        method_stride = 32
    elif methods_size % 56 == 0:
        method_stride = 56
    else:
        method_stride = 0
    # TypeDefinition stride: v27..31 is 88 bytes (22 int32s), v24.2..24.5 is 92 or 88, v24 is 100.
    type_stride = 0
    for cand in (88, 92, 96, 100, 104):
        if types_size > 0 and types_size % cand == 0:
            # Verify first entry has plausible nameIndex inside string table
            n_idx, ns_idx = struct.unpack_from("<ii", data, types_off)
            if 0 <= n_idx < str_size and 0 <= ns_idx < str_size:
                type_stride = cand
                break

    if (
        str_off < 0
        or str_off + str_size > len(data)
        or images_off < 0
        or images_off + images_size > len(data)
        or types_off < 0
        or types_off + types_size > len(data)
        or methods_off < 0
        or methods_off + methods_size > len(data)
        or fields_off < 0
        or fields_off + fields_size > len(data)
        or images_size % img_stride != 0
        or fields_size % field_stride != 0
        or method_stride == 0
        or type_stride == 0
    ):
        return {
            "status": "partial",
            "version": version,
            "reason": "header table layout did not match standard unencrypted stride; falling back to container scan only",
        }

    assemblies: list[dict[str, Any]] = []
    type_to_assembly: dict[int, str] = {}
    img_count = images_size // img_stride
    for i in range(img_count):
        off = images_off + i * img_stride
        name_idx, _asm_idx, type_start, type_count = struct.unpack_from("<iiii", data, off)
        asm_name = read_cstr(data, str_off, name_idx)
        assemblies.append(
            {
                "index": i,
                "name": asm_name,
                "type_start": type_start,
                "type_count": type_count,
            }
        )
        if type_start >= 0 and type_count > 0:
            for t in range(type_start, type_start + type_count):
                type_to_assembly[t] = asm_name

    # Parse all fields & methods indexed by declaring type or range.
    field_count = fields_size // field_stride
    all_fields: list[tuple[str, int]] = []
    for i in range(field_count):
        off = fields_off + i * field_stride
        name_idx, type_idx, _token = struct.unpack_from("<iii", data, off)
        all_fields.append((read_cstr(data, str_off, name_idx), type_idx))

    method_count = methods_size // method_stride
    all_methods: list[dict[str, Any]] = []
    for i in range(method_count):
        off = methods_off + i * method_stride
        if method_stride == 36:
            name_idx, decl_type = struct.unpack_from("<ii", data, off)
            flags, _iflags, _slot, argc = struct.unpack_from("<HHHH", data, off + 28)
        elif method_stride == 32:
            name_idx, decl_type, _ret_idx, _param_start, _gen_idx, _tok, flags, _iflags, _slot, argc = (
                struct.unpack_from("<iiiiiiHHHH", data, off)
            )
        else:
            name_idx, decl_type = struct.unpack_from("<ii", data, off)
            flags, _iflags, _slot, argc = struct.unpack_from("<HHHH", data, off + 48)
        all_methods.append(
            {
                "name": read_cstr(data, str_off, name_idx),
                "declaring_type": decl_type,
                "argc": argc,
                "static": bool(flags & 0x0010),
                "flags": flags,
            }
        )

    # Extract classes from type definitions (nameIndex @ +0, namespaceIndex @ +4,
    # fieldStart @ +48 for v27..31 / +52, methodStart @ +52, field_count/method_count near end).
    # Instead of guessing per-version fieldStart offsets, link methods via `declaring_type`
    # (present in every version!) and link fields when standard v27..31 layout is confirmed.
    type_count_total = types_size // type_stride
    classes: list[dict[str, Any]] = []
    methods_by_type: dict[int, list[dict[str, Any]]] = {}
    for m in all_methods:
        methods_by_type.setdefault(m["declaring_type"], []).append(m)

    fields_out: list[dict[str, Any]] = []
    methods_out: list[dict[str, Any]] = []
    for t_idx in range(type_count_total):
        off = types_off + t_idx * type_stride
        name_idx, ns_idx = struct.unpack_from("<ii", data, off)
        cname = read_cstr(data, str_off, name_idx)
        cns = read_cstr(data, str_off, ns_idx)
        asm = type_to_assembly.get(t_idx, "")
        cls_methods = methods_by_type.get(t_idx, [])
        # Standard v27..31 TypeDefinition (88 bytes):
        # fieldStart is at +32 (int32), field_count is at +68 (uint16).
        cls_fields: list[str] = []
        if type_stride == 88 and version >= 27:
            f_start = struct.unpack_from("<i", data, off + 32)[0]
            f_cnt = struct.unpack_from("<H", data, off + 68)[0]
            if 0 <= f_start and f_start + f_cnt <= field_count:
                for fi in range(f_start, f_start + f_cnt):
                    fname, ftype = all_fields[fi]
                    cls_fields.append(fname)
                    fields_out.append(
                        {
                            "assembly": asm,
                            "namespace": cns,
                            "class": cname,
                            "name": fname,
                            "type_index": ftype,
                        }
                    )
        classes.append(
            {
                "index": t_idx,
                "assembly": asm,
                "namespace": cns,
                "name": cname,
                "method_count": len(cls_methods),
                "field_count": len(cls_fields),
            }
        )
        for m in cls_methods:
            methods_out.append(
                {
                    "assembly": asm,
                    "namespace": cns,
                    "class": cname,
                    "name": m["name"],
                    "argc": m["argc"],
                    "static": m["static"],
                }
            )

    return {
        "status": "ok",
        "version": version,
        "assemblies": assemblies,
        "classes": classes,
        "methods": methods_out,
        "fields": fields_out,
    }


def detect_unity_version(root: Path) -> str | None:
    pattern = re.compile(rb"\b(?:20\d{2}\.\d+\.\d+[a-z]\d+|6000\.\d+\.\d+[a-z]\d+)\b")
    candidates = [
        "assets/bin/Data/globalgamemanagers",
        "assets/bin/Data/data.unity3d",
        "globalgamemanagers",
        "data.unity3d",
    ]
    for rel in candidates:
        p = root / rel
        if p.is_file():
            head = p.read_bytes()[:4096]
            m = pattern.search(head)
            if m:
                return m.group(0).decode("ascii", errors="ignore")
    return None


def _is_runnable_native_binary(path: Path) -> bool:
    if not path.is_file() or not os.access(path, os.X_OK):
        return False
    try:
        head = path.read_bytes()[:20]
    except OSError:
        return False
    if head.startswith(b"#!"):
        return True
    if head.startswith(b"\x7fELF"):
        if not sys.platform.startswith("linux") or len(head) < 20:
            return False
        machine = struct.unpack_from("<H", head, 18)[0]
        host = platform.machine().lower()
        return (machine == 183 and host in {"aarch64", "arm64"}) or (
            machine == 62 and host in {"x86_64", "amd64"}
        )
    if head[:4] in {b"\xcf\xfa\xed\xfe", b"\xfe\xed\xfa\xcf", b"\xca\xfe\xba\xbe"}:
        return sys.platform == "darwin"
    return False


def find_native_unity_tools() -> Path | None:
    """Locate a runnable native Rust `rudroid-unity-tools` CLI when available on this host."""
    override = os.environ.get("RUDROID_UNITY_TOOLS")
    if override is not None:
        p = Path(override)
        return p if override and _is_runnable_native_binary(p) else None
    repo_root = Path(__file__).resolve().parent.parent
    candidates = [
        repo_root / "bin" / "rudroid-unity-tools",
        repo_root / "crates" / "target" / "docker-linux-arm64" / "target" / "unity-tools" / "release" / "rudroid-unity-tools",
    ]
    return next((p for p in candidates if _is_runnable_native_binary(p)), None)


def cmd_apk(args: argparse.Namespace) -> int:
    native = find_native_unity_tools()
    if native is None:
        print(
            "error: `apk` requires a runnable native `rudroid-unity-tools` binary "
            "(build via `bash crates/scripts/docker-rust.sh unity-tools` on ARM64 Linux "
            "or set RUDROID_UNITY_TOOLS)",
            file=sys.stderr,
        )
        return 2
    return subprocess.call([str(native), "apk", *args.apk_args])


def cmd_inspect(args: argparse.Namespace) -> int:
    native = find_native_unity_tools()
    if native is not None:
        return subprocess.call([str(native), "inspect", args.gamedata, "--output", args.output])
    src = Path(args.gamedata).resolve()
    out = Path(args.output).resolve()
    if not src.is_dir():
        print(f"error: gamedata directory not found: {src}", file=sys.stderr)
        return 2
    if src == out or src in out.parents:
        print("error: --output must be outside the input gamedata directory", file=sys.stderr)
        return 2
    out.mkdir(parents=True, exist_ok=True)

    so_files = sorted(str(p.relative_to(src)) for p in src.rglob("*.so"))
    dll_files = sorted(str(p.relative_to(src)) for p in src.rglob("*.dll"))
    meta_candidates = sorted(src.rglob("global-metadata.dat"))
    unity_version = detect_unity_version(src)

    so_basenames = {Path(p).name for p in so_files}
    if "libil2cpp.so" in so_basenames or meta_candidates:
        backend = "il2cpp"
    elif dll_files:
        backend = "mono"
    else:
        backend = "unknown"

    meta_info: dict[str, Any] = {"status": "absent"}
    if meta_candidates:
        meta_path = meta_candidates[0]
        meta_info = parse_il2cpp_metadata(meta_path)
        meta_info["path"] = str(meta_path.relative_to(src))
        meta_info["sha256"] = sha256_file(meta_path)

    # Capabilities & third-party SDK detection.
    detected_sdks: list[str] = []
    recommended_caps = [
        "platform_log_stderr",
        "android_base",
        "android_jni_vm",
        "reply_catalog",
        "android_elf_load",
        "android_bionic",
        "android_native_events",
        "android_media_fallback",
        "android_zlib",
        "android_assets",
        "platform_sdl_runtime",
        "il2cpp_patch",
    ]
    notes: list[str] = []
    if "libfmod.so" in so_basenames or "libfmodstudio.so" in so_basenames:
        detected_sdks.append("fmod")
        recommended_caps.append("sdk_fmod")
    if "libxlua.so" in so_basenames:
        detected_sdks.append("xlua")
        recommended_caps.append("sdk_xlua")
    if "lib_burst_generated.so" in so_basenames:
        detected_sdks.append("unity_burst")
        recommended_caps.append("sdk_unity_burst")
    if "libanogs.so" in so_basenames or "libanort.so" in so_basenames:
        detected_sdks.append("anogs_anti_cheat_shell")
        notes.append(
            "Detected native anti-cheat shell (libanogs/libanort): bootstrap requires L3 native Android/JNI adapter, not Lua scripting."
        )

    if unity_version:
        if unity_version.startswith("6000."):
            recommended_caps.append("unity_6")
        elif unity_version.startswith("2022."):
            recommended_caps.append("unity_2022_3")
        elif unity_version.startswith(("2021.", "2020.")):
            recommended_caps.append("unity_2021_3")

    game_json = {
        "source_dir": str(src),
        "engine": "unity" if (backend != "unknown" or unity_version) else "unknown",
        "unity_version": unity_version,
        "scripting_backend": backend,
        "native_libraries": so_files,
        "managed_dll_count": len(dll_files),
        "metadata_status": meta_info.get("status"),
        "metadata_version": meta_info.get("version"),
        "metadata_sha256": meta_info.get("sha256"),
    }
    capabilities_json = {
        "detected_sdks": detected_sdks,
        "recommended_runtime_capabilities": recommended_caps,
        "optional_dev_capabilities": ["plugin_lua"],
        "notes": notes,
    }

    def write_json(name: str, payload: Any) -> None:
        (out / name).write_text(json.dumps(payload, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")

    write_json("game.json", game_json)
    write_json("capabilities.json", capabilities_json)
    write_json("assemblies.json", meta_info.get("assemblies", []))
    write_json("classes.json", meta_info.get("classes", []))
    write_json("methods.json", meta_info.get("methods", []))
    write_json("fields.json", meta_info.get("fields", []))

    summary = {
        "output": str(out),
        "engine": game_json["engine"],
        "unity_version": unity_version,
        "scripting_backend": backend,
        "metadata_status": meta_info.get("status"),
        "assemblies": len(meta_info.get("assemblies", [])),
        "classes": len(meta_info.get("classes", [])),
        "methods": len(meta_info.get("methods", [])),
        "fields": len(meta_info.get("fields", [])),
        "detected_sdks": detected_sdks,
    }
    print(json.dumps(summary, indent=2, ensure_ascii=False))
    return 0


def extract_lua_rules(text: str) -> list[dict[str, Any]]:
    """Lightweight static extractor for declarative `unity.rule { ... }` blocks in Lua scripts."""
    rules: list[dict[str, Any]] = []
    for match in re.finditer(r"unity\.rule\s*\{", text):
        start = match.end()
        depth = 1
        pos = start
        while pos < len(text) and depth > 0:
            ch = text[pos]
            if ch == "{":
                depth += 1
            elif ch == "}":
                depth -= 1
            pos += 1
        if depth != 0:
            continue
        body = text[start : pos - 1]
        rule: dict[str, Any] = {"assembly": "Assembly-CSharp", "namespace": "", "argc": 0, "arg": -1}
        for key, val in re.findall(r"(\w+)\s*=\s*\"([^\"]*)\"", body):
            rule[key] = val
        for key, val in re.findall(r"(\w+)\s*=\s*(-?\d+(?:\.\d+)?)", body):
            rule[key] = float(val) if "." in val else int(val)
        for key, val in re.findall(r"(\w+)\s*=\s*(true|false)\b", body):
            rule[key] = val == "true"
        hfa_m = re.search(r"(?:hfa|hfa_values)\s*=\s*\{([^}]*)\}", body)
        if hfa_m:
            nums = [float(x) for x in re.findall(r"-?\d+(?:\.\d+)?", hfa_m.group(1))]
            if nums:
                rule["hfa"] = nums
        if "field" in rule and "field_name" not in rule and isinstance(rule["field"], str):
            rule["field_name"] = rule["field"]
        if "mode" not in rule:
            if rule.get("hfa"):
                rule["mode"] = "set_hfa"
            elif rule.get("match_string") and rule.get("fallback_string"):
                rule["mode"] = "string_fallback"
            elif rule.get("field_name") or isinstance(rule.get("field_offset"), int):
                rule["mode"] = (
                    "temp_override"
                    if (rule.get("restore_after_call") or "expected" in rule)
                    else "freeze"
                )
            else:
                rule["mode"] = "trace"
        rules.append(rule)
    return rules


def validate_rules_against_analysis(
    rules: list[dict[str, Any]],
    analysis_dir: Path | None,
) -> tuple[list[str], list[str]]:
    errors: list[str] = []
    warnings: list[str] = []

    classes_set: set[tuple[str, str, str]] | None = None
    methods_map: dict[tuple[str, str, str, str, int], int] | None = None
    fields_set: set[tuple[str, str, str, str]] | None = None
    if analysis_dir is not None:
        c_path = analysis_dir / "classes.json"
        m_path = analysis_dir / "methods.json"
        f_path = analysis_dir / "fields.json"
        if c_path.is_file() and m_path.is_file():
            classes_data = json.loads(c_path.read_text(encoding="utf-8"))
            methods_data = json.loads(m_path.read_text(encoding="utf-8"))
            classes_set = {
                (c.get("assembly", "").removesuffix(".dll"), c.get("namespace", ""), c.get("name", ""))
                for c in classes_data
            }
            methods_map = {}
            for m in methods_data:
                key = (
                    m.get("assembly", "").removesuffix(".dll"),
                    m.get("namespace", ""),
                    m.get("class", ""),
                    m.get("name", ""),
                    int(m.get("argc", 0)),
                )
                methods_map[key] = methods_map.get(key, 0) + 1
        if f_path.is_file():
            fields_data = json.loads(f_path.read_text(encoding="utf-8"))
            if fields_data:
                fields_set = {
                    (
                        f.get("assembly", "").removesuffix(".dll"),
                        f.get("namespace", ""),
                        f.get("class", ""),
                        f.get("name", ""),
                    )
                    for f in fields_data
                }

    for idx, r in enumerate(rules):
        prefix = f"rule[{idx}]"
        cls = str(r.get("class", ""))
        meth = str(r.get("method", ""))
        asm = str(r.get("assembly", "Assembly-CSharp")).removesuffix(".dll")
        ns = str(r.get("namespace", ""))
        mode = str(r.get("mode", "scale"))
        argc = r.get("argc", 0)
        arg = r.get("arg", 0)
        if not cls or not meth:
            errors.append(f"{prefix}: missing required `class` or `method`")
            continue
        if mode not in VALID_MODES:
            errors.append(f"{prefix}: unsupported mode `{mode}` (valid: {sorted(VALID_MODES)})")
        if not isinstance(argc, int) or not (0 <= argc <= 6):
            errors.append(f"{prefix}: `argc` must be integer in 0..=6 (got {argc!r})")
        if not isinstance(arg, int) or not (-1 <= arg <= 6):
            errors.append(f"{prefix}: `arg` must be integer in -1..=6 (got {arg!r})")
        field_name = r.get("field_name")
        field_off = r.get("field") if isinstance(r.get("field"), int) else r.get("field_offset")
        if mode in {"scale", "freeze", "temp_override"} and not field_name and not (
            isinstance(field_off, int) and field_off >= 0
        ):
            errors.append(f"{prefix}: mode `{mode}` requires `field_name` or non-negative `field` offset")
        if mode == "string_fallback" and (not r.get("match_string") or not r.get("fallback_string")):
            errors.append(f"{prefix}: mode `string_fallback` requires `match_string` and `fallback_string`")

        if classes_set is not None and methods_map is not None:
            if (asm, ns, cls) not in classes_set:
                errors.append(f"{prefix}: class `{ns}.{cls}` not found in assembly `{asm}`")
            else:
                m_count = methods_map.get((asm, ns, cls, meth, int(argc)), 0)
                if m_count == 0:
                    errors.append(f"{prefix}: method `{cls}.{meth}(argc={argc})` not found in `{asm}`")
                elif m_count > 1:
                    warnings.append(
                        f"{prefix}: method `{cls}.{meth}(argc={argc})` has {m_count} overloads (unique_method may reject)"
                    )
            if field_name and fields_set is not None and (asm, ns, cls, str(field_name)) not in fields_set:
                errors.append(f"{prefix}: field `{field_name}` not found on `{ns}.{cls}` in `{asm}`")
    return errors, warnings


def _strip_lua_comments_and_strings(text: str) -> str:
    out_lines: list[str] = []
    for line in text.splitlines():
        buf: list[str] = []
        in_str = False
        quote = ""
        escaped = False
        i = 0
        n = len(line)
        while i < n:
            ch = line[i]
            if in_str:
                if escaped:
                    escaped = False
                elif ch == "\\":
                    escaped = True
                elif ch == quote:
                    in_str = False
                buf.append(" ")
            elif ch in ('"', "'"):
                in_str = True
                quote = ch
                buf.append(" ")
            elif ch == "-" and i + 1 < n and line[i + 1] == "-":
                break
            else:
                buf.append(ch)
            i += 1
        out_lines.append("".join(buf))
    return "\n".join(out_lines)


def _contains_lua_global_token(code: str, token: str) -> bool:
    offset = 0
    while True:
        idx = code.find(token, offset)
        if idx < 0:
            return False
        if idx == 0 or not (code[idx - 1].isalnum() or code[idx - 1] in "_.:"):
            return True
        offset = idx + 1


def cmd_plugin_check(args: argparse.Namespace) -> int:
    native = find_native_unity_tools()
    if native is not None:
        cmd = [str(native), "plugin-check", args.target]
        if args.analysis:
            cmd.extend(["--analysis", args.analysis])
        return subprocess.call(cmd)
    target = Path(args.target).resolve()
    analysis = Path(args.analysis).resolve() if args.analysis else None
    if not target.exists():
        print(f"error: target path not found: {target}", file=sys.stderr)
        return 2
    files = sorted(target.rglob("*")) if target.is_dir() else [target]
    checked: list[dict[str, Any]] = []
    total_errors = 0
    for path in files:
        if not path.is_file() or path.suffix not in {".toml", ".lua"}:
            continue
        errors: list[str] = []
        warnings: list[str] = []
        rules: list[dict[str, Any]] = []
        text = path.read_text(encoding="utf-8")
        if path.suffix == ".toml":
            if tomllib is None:
                errors.append("Python 3.11+ tomllib required to parse TOML files")
            else:
                try:
                    doc = tomllib.loads(text)
                    rules = list(doc.get("il2cpp_patch", []))
                except Exception as exc:  # noqa: BLE001
                    errors.append(f"TOML parse error: {exc}")
        elif path.suffix == ".lua":
            code_only = _strip_lua_comments_and_strings(text)
            for bad in FORBIDDEN_LUA_IDENTIFIERS:
                if _contains_lua_global_token(code_only, bad):
                    errors.append(f"sandbox violation: forbidden Lua call `{bad}`")
            rules = extract_lua_rules(text)
        r_err, r_warn = validate_rules_against_analysis(rules, analysis)
        errors.extend(r_err)
        warnings.extend(r_warn)
        total_errors += len(errors)
        checked.append(
            {
                "file": str(path),
                "kind": path.suffix.lstrip("."),
                "rule_count": len(rules),
                "ok": len(errors) == 0,
                "errors": errors,
                "warnings": warnings,
            }
        )
    report = {"ok": total_errors == 0, "files": checked}
    print(json.dumps(report, indent=2, ensure_ascii=False))
    return 0 if total_errors == 0 else 1


def cmd_stage(args: argparse.Namespace) -> int:
    """Assemble a ready-to-run `jeloader` + `jeloader.runtime/` directory from a prebuilt kit."""
    kit_dir = Path(args.kit).resolve()
    out_dir = Path(args.out).resolve()
    if not kit_dir.is_dir():
        print(f"error: kit directory not found: {kit_dir}", file=sys.stderr)
        return 2
    script_root = Path(__file__).resolve().parent.parent
    deploy_candidates = [
        script_root / "scripts" / "deploy-select.py",
        script_root / "crates" / "scripts" / "deploy-select.py",
    ]
    deploy_script = next((p for p in deploy_candidates if p.is_file()), None)
    if deploy_script is None:
        print("error: deploy-select.py not found beside SDK tools", file=sys.stderr)
        return 2

    unity_map = {
        "2021_3": "unity_2021_3",
        "2022_3": "unity_2022_3",
        "6": "unity_6",
    }
    caps = [
        "platform_log_stderr",
        "android_base",
        "android_jni_vm",
        "reply_catalog",
        "android_elf_load",
        "android_bionic",
        "android_native_events",
        "android_media_fallback",
        "android_zlib",
        "android_assets",
        "platform_android_asset_packs",
        "platform_sdl_runtime",
        unity_map[args.unity],
    ]
    if args.mono:
        caps.append("unity_mono")
        if args.with_lua:
            print("error: --with-lua requires IL2CPP (il2cpp_patch cannot be combined with unity_mono)", file=sys.stderr)
            return 2
    else:
        caps.append("il2cpp_patch")
        if args.with_lua:
            caps.append("plugin_lua")

    addon_map = {
        "fmod": "sdk_fmod",
        "xlua": "sdk_xlua",
        "burst": "sdk_unity_burst",
        "helpers": "sdk_unity_helpers",
        "gms": "sdk_google_gms",
        "play_core": "sdk_google_play_core",
        "levelplay": "sdk_levelplay",
        "memory_policy": "unity_memory_policy",
    }
    if args.addons:
        for raw in args.addons.split(","):
            name = raw.strip()
            if not name:
                continue
            if name not in addon_map:
                print(f"error: unknown addon `{name}` (valid: {sorted(addon_map)})", file=sys.stderr)
                return 2
            caps.append(addon_map[name])

    runtime_dir = out_dir / "jeloader.runtime"
    out_dir.mkdir(parents=True, exist_ok=True)
    cmd = [
        sys.executable,
        str(deploy_script),
        "--build",
        str(kit_dir),
        "--dest",
        str(runtime_dir),
        "--include-loader",
        "--max-glibc",
        str(args.max_glibc),
        *caps,
    ]
    manifest = kit_dir / ".deploy-select-manifest.json"
    if manifest.is_file():
        cmd.extend(["--expect-manifest", str(manifest)])
    rc = subprocess.call(cmd)
    if rc != 0:
        return rc
    # Place `jeloader` binary beside `jeloader.runtime/` (standard Rudroid layout: `jeloader <config.toml>`).
    loader_in_runtime = runtime_dir / "jeloader"
    loader_top = out_dir / "jeloader"
    if loader_in_runtime.is_file():
        loader_in_runtime.replace(loader_top)
    print(
        json.dumps(
            {
                "staged_dir": str(out_dir),
                "loader": str(loader_top),
                "runtime_dir": str(runtime_dir),
                "capabilities": caps,
                "with_lua": bool(args.with_lua),
            },
            indent=2,
            ensure_ascii=False,
        )
    )
    return 0


def cmd_profile(args: argparse.Namespace) -> int:
    repo_root = Path(__file__).resolve().parent.parent
    probe_candidates = [
        repo_root / "tools" / "handheld_probe" / "game_io.py",
        repo_root / "crates" / "project" / "handheld_probe" / "game_io.py",
    ]
    probe_py = next((p for p in probe_candidates if p.is_file()), None)
    if probe_py is None:
        print("error: handheld_probe game_io.py not found beside SDK tools", file=sys.stderr)
        return 2
    if args.transport != "local" and not args.endpoint:
        print(f"error: --endpoint is required for --transport {args.transport}", file=sys.stderr)
        return 2
    cmd = [
        sys.executable,
        str(probe_py),
        "--transport",
        args.transport,
    ]
    if args.endpoint:
        cmd.extend(["--endpoint", args.endpoint])
    if args.helper_dir:
        cmd.extend(["--helper-dir", args.helper_dir])
    cmd.extend(["diagnose", "--seconds", str(args.duration), "--output", args.output])
    if args.pid:
        cmd.extend(["--pid", str(args.pid)])
    return subprocess.call(cmd)


def build_parser() -> argparse.ArgumentParser:
    p = argparse.ArgumentParser(
        prog="rudroid-sdk",
        description="Rudroid host-side SDK: offline game inspection, static rule validation, and device profiling.",
    )
    sub = p.add_subparsers(dest="command", required=True)

    p_apk = sub.add_parser("apk", help="Delegate APK/XAPK/PAD inspect/extract to native `rudroid-unity-tools`.")
    p_apk.add_argument("apk_args", nargs=argparse.REMAINDER, help="Arguments forwarded to `rudroid-unity-tools apk`.")
    p_apk.set_defaults(func=cmd_apk)

    p_ins = sub.add_parser("inspect", help="Inspect unpacked Unity game data and emit structured JSONs.")
    p_ins.add_argument("gamedata", help="Path to unpacked game directory (read-only).")
    p_ins.add_argument("--output", "-o", required=True, help="Output directory outside gamedata.")
    p_ins.set_defaults(func=cmd_inspect)

    p_plug = sub.add_parser("plugin", help="Validate TOML/Lua adaptation rules statically.")
    plug_sub = p_plug.add_subparsers(dest="plugin_cmd", required=True)
    p_chk = plug_sub.add_parser("check", help="Check TOML/Lua plugin syntax, sandbox rules, and metadata match.")
    p_chk.add_argument("target", help="TOML/Lua file or directory containing plugin files.")
    p_chk.add_argument("--analysis", "-a", help="Optional `inspect` output directory for metadata cross-check.")
    p_chk.set_defaults(func=cmd_plugin_check)

    p_stage = sub.add_parser(
        "stage",
        help="Assemble a ready-to-run `jeloader` + `jeloader.runtime/` kit from a prebuilt SDK/Runtime archive.",
    )
    p_stage.add_argument("--kit", required=True, help="Path to prebuilt `kit/` directory containing lib*.so and jeloader.")
    p_stage.add_argument("--unity", required=True, choices=("2021_3", "2022_3", "6"), help="Target Unity EngineProfile.")
    p_stage.add_argument("--mono", action="store_true", help="Select ARM64 Mono bridge instead of IL2CPP.")
    p_stage.add_argument("--with-lua", action="store_true", help="Include optional `plugin_lua` capability for rapid adaptation.")
    p_stage.add_argument(
        "--addons",
        default="fmod",
        help="Comma-separated optional addons (fmod,xlua,burst,helpers,gms,play_core,levelplay,memory_policy; default: fmod).",
    )
    p_stage.add_argument("--max-glibc", default="2.28", help="Maximum allowed direct GLIBC version (default: 2.28).")
    p_stage.add_argument("--out", "-o", required=True, help="Destination run directory.")
    p_stage.set_defaults(func=cmd_stage)

    p_prof = sub.add_parser("profile", help="Delegate bounded read-only profiling to handheld_probe.")
    p_prof.add_argument("--transport", default="adb", choices=("adb", "ssh", "local", "docker"))
    p_prof.add_argument("--endpoint", help="Device serial, SSH host, or Docker container (optional for --transport local).")
    p_prof.add_argument("--helper-dir", help="Remote helper directory on device.")
    p_prof.add_argument("--duration", type=int, default=10, help="Sampling window in seconds (1..10).")
    p_prof.add_argument("--pid", type=int, help="Optional target process PID.")
    p_prof.add_argument("--output", "-o", required=True, help="Output directory for JSON/Markdown reports.")
    p_prof.set_defaults(func=cmd_profile)

    return p


def main(argv: list[str] | None = None) -> int:
    args = build_parser().parse_args(argv)
    return int(args.func(args))


if __name__ == "__main__":
    raise SystemExit(main())
