# INPUT:  Game Managed/*.dll and optional target Unity Managed directory
# OUTPUT: Assembly / TypeRef / MemberRef compatibility report
# POS:    Static feasibility scan for Unity 3.x Mono assemblies on modern Players
# SPDX-License-Identifier: LicenseRef-Rudroid-NC-SourceShare-1.0
from __future__ import annotations

import json
import re
from collections import Counter, defaultdict
from dataclasses import asdict, dataclass, field
from pathlib import Path
from typing import Any, Iterable

# APIs frequently removed or relocated after Unity 3.x / early 5.x.
LEGACY_API_HINTS = {
    "UnityEngine.Application::LoadLevel": "scene_manager",
    "UnityEngine.Application::LoadLevelAdditive": "scene_manager",
    "UnityEngine.Application::LoadLevelAsync": "scene_manager",
    "UnityEngine.Application::ExternalCall": "webplayer",
    "UnityEngine.Application::ExternalEval": "webplayer",
    "UnityEngine.Application::get_absoluteURL": "webplayer",
    "UnityEngine.Application::get_isWebPlayer": "webplayer",
    "UnityEngine.WWW": "www",
    "UnityEngine.WWW::": "www",
    "UnityEngine.Component::get_rigidbody": "helper_property",
    "UnityEngine.Component::get_renderer": "helper_property",
    "UnityEngine.Component::get_camera": "helper_property",
    "UnityEngine.Component::get_animation": "helper_property",
    "UnityEngine.Component::get_audio": "helper_property",
    "UnityEngine.Component::get_collider": "helper_property",
    "UnityEngine.GUITexture": "legacy_gui",
    "UnityEngine.GUIText": "legacy_gui",
    "UnityEngine.ParticleEmitter": "legacy_particle",
    "UnityEngine.ParticleAnimator": "legacy_particle",
    "UnityEngine.ParticleRenderer": "legacy_particle",
}

UNITYENGINE_SPLIT_HINTS = {
    "UnityEngine": "split_into_modules",
}


@dataclass
class AssemblyScan:
    path: str
    name: str
    assembly_refs: list[str] = field(default_factory=list)
    type_refs: list[dict[str, str]] = field(default_factory=list)
    member_refs: list[dict[str, str]] = field(default_factory=list)
    legacy_hits: list[dict[str, str]] = field(default_factory=list)
    missing_assembly_refs: list[str] = field(default_factory=list)
    string_hits: dict[str, bool] = field(default_factory=dict)


def _heap_str(value: Any) -> str:
    return str(value) if value is not None else ""


def _member_parent_name(member: Any) -> tuple[str, str]:
    parent = getattr(member, "Class", None)
    row = getattr(parent, "row", None) if parent is not None else None
    if row is None:
        return "", ""
    if hasattr(row, "TypeName"):
        return _heap_str(getattr(row, "TypeNamespace", "")), _heap_str(row.TypeName)
    if hasattr(row, "Name"):
        ns = _heap_str(getattr(row, "TypeNamespace", ""))
        return ns, _heap_str(row.Name)
    return "", ""


def _classify_legacy(namespace: str, type_name: str, member_name: str) -> str | None:
    full_type = f"{namespace}.{type_name}" if namespace else type_name
    member_key = f"{full_type}::{member_name}" if member_name else full_type
    for needle, category in LEGACY_API_HINTS.items():
        if needle.endswith("::"):
            if member_key.startswith(needle) or full_type == needle.rstrip(":"):
                return category
        elif "::" in needle:
            if member_key == needle or member_key.startswith(needle):
                return category
        elif full_type == needle or full_type.startswith(needle + "."):
            return category
    return None


def scan_assembly(path: Path, *, target_assemblies: set[str] | None = None) -> AssemblyScan:
    import dnfile

    pe = dnfile.dnPE(str(path))
    if pe.net is None or pe.net.mdtables is None:
        raise ValueError(f"Not a managed assembly: {path}")
    tables = pe.net.mdtables
    asm_name = path.stem
    if tables.Assembly and tables.Assembly.rows:
        asm_name = _heap_str(tables.Assembly.rows[0].Name) or asm_name

    assembly_refs = sorted({_heap_str(row.Name) for row in (tables.AssemblyRef.rows if tables.AssemblyRef else [])})
    type_refs = []
    for row in tables.TypeRef.rows if tables.TypeRef else []:
        type_refs.append(
            {
                "namespace": _heap_str(row.TypeNamespace),
                "name": _heap_str(row.TypeName),
            }
        )
    member_refs = []
    legacy_hits = []
    for row in tables.MemberRef.rows if tables.MemberRef else []:
        namespace, type_name = _member_parent_name(row)
        member_name = _heap_str(row.Name)
        item = {"namespace": namespace, "type": type_name, "member": member_name}
        member_refs.append(item)
        category = _classify_legacy(namespace, type_name, member_name)
        if category:
            legacy_hits.append({**item, "category": category})

    for item in type_refs:
        category = _classify_legacy(item["namespace"], item["name"], "")
        if category:
            legacy_hits.append(
                {
                    "namespace": item["namespace"],
                    "type": item["name"],
                    "member": "",
                    "category": category,
                }
            )

    raw = path.read_bytes()
    string_needles = [
        "LoadLevel",
        "ExternalCall",
        "ExternalEval",
        "absoluteURL",
        "isWebPlayer",
        "WWW",
        "GUITexture",
        "GUIText",
        "GetAxis",
        "GetKey",
    ]
    string_hits = {needle: needle.encode("utf-8") in raw for needle in string_needles}

    missing = []
    if target_assemblies is not None:
        for ref in assembly_refs:
            # UnityEngine.dll is expected to be redirected into modules on modern Players.
            if ref == "UnityEngine" or ref in target_assemblies:
                continue
            if f"{ref}.dll" in target_assemblies or ref in {Path(name).stem for name in target_assemblies}:
                continue
            missing.append(ref)

    return AssemblyScan(
        path=str(path),
        name=asm_name,
        assembly_refs=assembly_refs,
        type_refs=type_refs,
        member_refs=member_refs,
        legacy_hits=legacy_hits,
        missing_assembly_refs=missing,
        string_hits=string_hits,
    )


def scan_managed_directory(
    managed: Path | str,
    *,
    target_managed: Path | str | None = None,
) -> dict[str, Any]:
    root = Path(managed)
    if not root.is_dir():
        raise NotADirectoryError(root)
    target_names: set[str] | None = None
    if target_managed is not None:
        target_root = Path(target_managed)
        if not target_root.is_dir():
            raise NotADirectoryError(target_root)
        target_names = {path.name for path in target_root.glob("*.dll")}

    assemblies = []
    category_counts: Counter[str] = Counter()
    unityengine_types: Counter[str] = Counter()
    for path in sorted(root.glob("*.dll")):
        scan = scan_assembly(path, target_assemblies=target_names)
        for hit in scan.legacy_hits:
            category_counts[hit["category"]] += 1
            if hit["namespace"] == "UnityEngine" or hit["namespace"].startswith("UnityEngine."):
                unityengine_types[f"{hit['namespace']}.{hit['type']}::{hit['member']}".rstrip(":")] += 1
        assemblies.append(
            {
                "name": scan.name,
                "path": Path(scan.path).name,
                "assembly_refs": scan.assembly_refs,
                "type_ref_count": len(scan.type_refs),
                "member_ref_count": len(scan.member_refs),
                "legacy_hit_count": len(scan.legacy_hits),
                "legacy_hits": scan.legacy_hits,
                "missing_assembly_refs": scan.missing_assembly_refs,
                "string_hits": scan.string_hits,
                "unityengine_type_refs": sorted(
                    {
                        f"{item['namespace']}.{item['name']}" if item["namespace"] else item["name"]
                        for item in scan.type_refs
                        if item["namespace"] == "UnityEngine" or item["namespace"].startswith("UnityEngine.")
                    }
                ),
            }
        )

    return {
        "managed": str(root),
        "target_managed": str(target_managed) if target_managed else None,
        "assembly_count": len(assemblies),
        "legacy_category_counts": dict(sorted(category_counts.items())),
        "top_unityengine_legacy": [
            {"api": name, "count": count}
            for name, count in unityengine_types.most_common(40)
        ],
        "assemblies": assemblies,
        "notes": [
            "Static metadata only; method bodies and runtime binders are not executed.",
            "UnityEngine.dll references require module remapping on modern Players.",
            "Categories are heuristic gates for follow-up IL rewrite or compatibility shims.",
        ],
    }


def write_report(report: dict[str, Any], destination: Path | str) -> Path:
    path = Path(destination)
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(report, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    return path


def load_level_mentions(managed: Path | str) -> list[str]:
    """Best-effort string harvest for Application.LoadLevel arguments."""
    root = Path(managed)
    pattern = re.compile(rb"LoadLevel(?:Additive|Async)?")
    mentions: set[str] = set()
    for path in root.glob("*.dll"):
        data = path.read_bytes()
        if not pattern.search(data):
            continue
        # Extract nearby ASCII strings that look like scene names.
        for match in re.finditer(rb"([A-Za-z][A-Za-z0-9_ \-]{2,40})", data):
            text = match.group(1).decode("ascii", errors="ignore")
            lower = text.lower()
            if "level" in lower or "menu" in lower or "scene" in lower:
                mentions.add(text)
    return sorted(mentions)
