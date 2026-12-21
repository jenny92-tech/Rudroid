#!/usr/bin/env python3
# INPUT:  private Unity Web Player runtime tree (loader/player/mono) outside git
# OUTPUT:  inventory JSON + gate verdict for Route A smoke prep
# POS:    verifies ClosedNetwork-style materials before any Je-Wine session
"""Validate a private Web Player runtime tree for Free Running 2 Route A.

Example (paths stay outside the repo):

  python3 scripts/webplayer_material_probe.py \\
    --runtime /path/to/runtime-3x-closed \\
    --game /path/to/3D极限跑酷.unity3d \\
    --out /path/to/notes/probe.json
"""
from __future__ import annotations

import argparse
import hashlib
import json
import struct
import sys
from pathlib import Path


REQUIRED = (
    "loader/npUnity3D32.dll",
    "loader/info.plist",
    "player/3.x.x/webplayer_win.dll",
    "player/3.x.x/info.plist",
    "player/3.x.x/Data/unity default resources",
    "mono/3.x.x/mono-1-vc.dll",
    "mono/3.x.x/info.plist",
    "mono/3.x.x/Data/lib/mscorlib.dll",
)


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def pe_machine(path: Path) -> str | None:
    data = path.read_bytes()
    if len(data) < 0x40 or data[:2] != b"MZ":
        return None
    pe = struct.unpack_from("<I", data, 0x3C)[0]
    if pe + 6 > len(data) or data[pe : pe + 4] != b"PE\0\0":
        return None
    machine = struct.unpack_from("<H", data, pe + 4)[0]
    return {0x14C: "i386", 0x8664: "x86_64", 0xAA64: "arm64"}.get(machine, hex(machine))


def read_plist_version(path: Path) -> dict[str, str]:
    text = path.read_text(encoding="utf-8", errors="replace")
    out: dict[str, str] = {}
    for key in ("CFBundleVersion", "UnityBuildNumber", "monoVersion", "monoMinimumRevision"):
        token = f"<key>{key}</key>"
        index = text.find(token)
        if index < 0:
            continue
        start = text.find("<string>", index)
        end = text.find("</string>", start)
        if start >= 0 and end > start:
            out[key] = text[start + 8 : end]
    return out


def unityweb_header(path: Path) -> dict[str, object]:
    tools_root = Path(__file__).resolve().parents[4] / "tools"
    if str(tools_root) not in sys.path:
        sys.path.insert(0, str(tools_root))
    from legacy_unity.unityweb import read_unityweb_header

    data = path.read_bytes()[:64]
    ok = data.startswith(b"UnityWeb")
    parsed = read_unityweb_header(data) if ok else None
    engine = parsed[2] if parsed is not None else None
    return {
        "path": str(path),
        "sha256": sha256(path),
        "bytes": path.stat().st_size,
        "unityweb_magic": ok,
        "engine_version_guess": engine,
    }


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--runtime", type=Path, required=True, help="directory with loader/player/mono")
    parser.add_argument("--game", type=Path, default=None, help="optional .unity3d sample")
    parser.add_argument("--out", type=Path, default=None, help="write JSON report")
    args = parser.parse_args(argv)

    runtime = args.runtime.resolve()
    missing = [rel for rel in REQUIRED if not (runtime / rel).is_file()]
    files = []
    for path in sorted(runtime.rglob("*")):
        if not path.is_file():
            continue
        rel = path.relative_to(runtime).as_posix()
        entry = {
            "path": rel,
            "bytes": path.stat().st_size,
            "sha256": sha256(path),
        }
        if path.suffix.lower() in {".dll", ".exe", ".ocx"} or path.name.endswith(".dll"):
            entry["pe_machine"] = pe_machine(path)
        if path.name == "info.plist":
            entry["plist"] = read_plist_version(path)
        files.append(entry)

    report = {
        "runtime": str(runtime),
        "missing_required": missing,
        "ok": not missing,
        "loader_version": read_plist_version(runtime / "loader/info.plist") if not missing else {},
        "player_channel": "3.x.x" if (runtime / "player/3.x.x").is_dir() else None,
        "mono_channel": "3.x.x" if (runtime / "mono/3.x.x").is_dir() else None,
        "files": files,
        "warnings": [
            "Do not use http://webplayer.unity3d.com/download_webplayer-3.x/UnityWebPlayerFull.exe as of 2026-12-14; it ships Stable5.x.x / 5.3.8f2.",
            "Prefer ClosedNetworkPlayer_4.7.0f1.zip → UnityWebPlayerFull.exe (NSIS) → loader/player/mono with channel 3.x.x.",
            "All PE modules observed so far are i386; Je-Wine needs wow64 path under win64 prefix.",
        ],
        "next_je_wine_steps": [
            "Keep runtime and .unity3d outside git (e.g. rudroid/.scratch/webplayer-materials/).",
            "On device, install Je-Wine components (box64 + wine-10.0-amd64-wow64).",
            "Create an isolated win64 prefix; runner wine-wow64.",
            "First smoke: run a known win32 PE (e.g. from Wine examples) to prove i386 WoW64.",
            "Second smoke: register/load loader/npUnity3D32.dll or host a tiny HTML with embed type application/vnd.unity pointing at the local .unity3d.",
            "Success = any first frame or clear engine init log; keep the session offline.",
        ],
    }
    if args.game:
        report["game"] = unityweb_header(args.game.resolve())

    text = json.dumps(report, indent=2, sort_keys=True) + "\n"
    if args.out:
        args.out.parent.mkdir(parents=True, exist_ok=True)
        args.out.write_text(text, encoding="utf-8")
        print(args.out)
    else:
        sys.stdout.write(text)
    return 0 if report["ok"] else 2


if __name__ == "__main__":
    raise SystemExit(main())
