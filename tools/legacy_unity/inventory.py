# INPUT:  UnityWeb path or extracted Data directory
# OUTPUT: Per-file / per-type / per-pathID inventory JSON
# POS:    Repeatable read-only baseline for legacy Web Player packages
# SPDX-License-Identifier: LicenseRef-Rudroid-NC-SourceShare-1.0
from __future__ import annotations

import hashlib
import json
from collections import Counter, defaultdict
from pathlib import Path
from typing import Any

from .references import build_reference_index, summarize_unresolved
from .unityweb import open_unityweb


def file_sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def _object_type_name(obj: Any) -> str:
    typ = getattr(obj, "type", None)
    if typ is not None and getattr(typ, "name", None):
        return str(typ.name)
    return str(getattr(obj, "class_id", "unknown"))


def inventory_environment(env: Any, *, source_label: str) -> dict[str, Any]:
    files: list[dict[str, Any]] = []
    type_totals: Counter[str] = Counter()
    class_id_totals: Counter[int] = Counter()
    assets = list(getattr(env, "assets", []) or [])
    for asset in assets:
        name = Path(str(getattr(asset, "name", "unknown"))).name
        type_counts: Counter[str] = Counter()
        class_counts: Counter[int] = Counter()
        path_ids: list[int] = []
        for path_id, obj in getattr(asset, "objects", {}).items():
            path_ids.append(int(path_id))
            type_name = _object_type_name(obj)
            class_id = int(getattr(obj, "class_id", -1))
            type_counts[type_name] += 1
            class_counts[class_id] += 1
            type_totals[type_name] += 1
            class_id_totals[class_id] += 1
        files.append(
            {
                "name": name,
                "unity_version": getattr(asset, "unity_version", None),
                "object_count": len(path_ids),
                "types": dict(sorted(type_counts.items())),
                "class_ids": {str(key): value for key, value in sorted(class_counts.items())},
                "path_id_min": min(path_ids) if path_ids else None,
                "path_id_max": max(path_ids) if path_ids else None,
                "externals": [
                    Path(str(getattr(external, "pathName", getattr(external, "name", "")))).name
                    for external in (getattr(asset, "externals", []) or [])
                ],
            }
        )
    result = {
        "source": source_label,
        "asset_count": len(files),
        "object_count": sum(item["object_count"] for item in files),
        "types": dict(sorted(type_totals.items())),
        "class_ids": {str(key): value for key, value in sorted(class_id_totals.items())},
        "files": sorted(files, key=lambda item: item["name"]),
    }
    return result


def attach_references(report: dict[str, Any], env: Any) -> dict[str, Any]:
    reference_index = build_reference_index(getattr(env, "assets", []) or [])
    report["references"] = {
        "object_count": len(reference_index.objects),
        "edge_count": len(reference_index.edges),
        "unresolved": summarize_unresolved(reference_index),
    }
    return report


def build_inventory(
    source: Path | str,
    *,
    payload_offset: int | None = None,
    include_references: bool = True,
) -> dict[str, Any]:
    """Inventory a UnityWeb package or an extracted game Data directory."""
    path = Path(source)
    if not path.exists():
        raise FileNotFoundError(path)

    report: dict[str, Any] = {
        "input": str(path),
        "sha256": file_sha256(path) if path.is_file() else None,
        "kind": None,
    }

    try:
        import UnityPy
    except ImportError as exc:  # pragma: no cover - exercised in environments without UnityPy
        raise RuntimeError("UnityPy is required for legacy_unity inventory") from exc

    if path.is_file():
        package = open_unityweb(path, payload_offset=payload_offset)
        report["kind"] = "unityweb"
        report["unityweb"] = {
            "format_version": package.format_version,
            "web_version": package.web_version,
            "engine_version": package.engine_version,
            "payload_offset": package.payload_offset,
            "member_count": len(package.entries),
            "members": [
                {"name": entry.name, "offset": entry.offset, "size": entry.size}
                for entry in package.entries
            ],
        }
        env = UnityPy.load(str(path))
        body = inventory_environment(env, source_label=path.name)
        report.update(body)
        if include_references:
            attach_references(report, env)
        return report

    report["kind"] = "data_directory"
    env = UnityPy.load(str(path))
    body = inventory_environment(env, source_label=path.name)
    report.update(body)
    if include_references:
        attach_references(report, env)
    return report


def write_report(report: dict[str, Any], destination: Path | str) -> Path:
    path = Path(destination)
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(report, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    return path


def group_levels(report: dict[str, Any]) -> dict[str, Any]:
    levels = [item for item in report.get("files", []) if str(item["name"]).startswith("level")]
    return {
        "level_count": len(levels),
        "levels": [
            {
                "name": item["name"],
                "object_count": item["object_count"],
                "GameObject": item["types"].get("GameObject", 0),
                "Transform": item["types"].get("Transform", 0),
                "Camera": item["types"].get("Camera", 0),
                "MeshFilter": item["types"].get("MeshFilter", 0),
                "MeshRenderer": item["types"].get("MeshRenderer", 0),
            }
            for item in levels
        ],
    }
