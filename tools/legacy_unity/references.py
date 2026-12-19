# INPUT:  UnityPy assets / typetree dictionaries
# OUTPUT: Cross-file PPtr reference map and unresolved reference reports
# POS:    Tracks source (file, pathID) identity through externals tables
# SPDX-License-Identifier: LicenseRef-Rudroid-NC-SourceShare-1.0
from __future__ import annotations

from collections import defaultdict
from dataclasses import asdict, dataclass, field
from pathlib import Path
from typing import Any, Iterable, Iterator, Mapping


@dataclass(frozen=True)
class ObjectId:
    file: str
    path_id: int

    def key(self) -> str:
        return f"{self.file}:{self.path_id}"


@dataclass(frozen=True)
class ReferenceEdge:
    source: ObjectId
    field: str
    file_id: int
    path_id: int
    target: ObjectId | None
    external_name: str | None = None
    null: bool = False


@dataclass
class ReferenceIndex:
    objects: set[ObjectId] = field(default_factory=set)
    edges: list[ReferenceEdge] = field(default_factory=list)
    unresolved: list[ReferenceEdge] = field(default_factory=list)
    externals_by_file: dict[str, list[str]] = field(default_factory=dict)

    def to_dict(self) -> dict[str, Any]:
        return {
            "object_count": len(self.objects),
            "edge_count": len(self.edges),
            "unresolved_count": len(self.unresolved),
            "externals_by_file": self.externals_by_file,
            "unresolved": [asdict(edge) for edge in self.unresolved],
        }


def _is_pptr(value: Any) -> bool:
    return isinstance(value, Mapping) and "m_FileID" in value and "m_PathID" in value


def iter_pptrs(tree: Any, prefix: str = "") -> Iterator[tuple[str, Mapping[str, Any]]]:
    if _is_pptr(tree):
        yield prefix or "$", tree
        return
    if isinstance(tree, Mapping):
        for key, value in tree.items():
            path = f"{prefix}.{key}" if prefix else str(key)
            if _is_pptr(value):
                yield path, value
            else:
                yield from iter_pptrs(value, path)
    elif isinstance(tree, (list, tuple)):
        for index, value in enumerate(tree):
            path = f"{prefix}[{index}]"
            if _is_pptr(value):
                yield path, value
            else:
                yield from iter_pptrs(value, path)


def _asset_name(asset: Any, fallback: str) -> str:
    name = getattr(asset, "name", None) or getattr(asset, "file_name", None)
    if name:
        return Path(str(name)).name
    return Path(fallback).name


def _external_names(asset: Any) -> list[str]:
    names: list[str] = []
    for external in getattr(asset, "externals", []) or []:
        path_name = (
            getattr(external, "pathName", None)
            or getattr(external, "path", None)
            or getattr(external, "name", None)
            or ""
        )
        names.append(Path(str(path_name)).name if path_name else "")
    return names


def resolve_pptr(
    source_file: str,
    file_id: int,
    path_id: int,
    *,
    objects: Mapping[ObjectId, Any],
    externals: Mapping[str, list[str]],
) -> tuple[ObjectId | None, str | None, bool]:
    if path_id == 0 and file_id == 0:
        return None, None, True
    if file_id == 0:
        target = ObjectId(source_file, path_id)
        return (target if target in objects else None), None, False
    names = externals.get(source_file, [])
    index = file_id - 1
    if index < 0 or index >= len(names) or not names[index]:
        return None, None, False
    external_name = names[index]
    target = ObjectId(external_name, path_id)
    if target in objects:
        return target, external_name, False
    return None, external_name, False


def build_reference_index(
    assets: Iterable[Any],
    *,
    read_typetree: bool = True,
    class_ids: set[int] | None = None,
) -> ReferenceIndex:
    """Index PPtr edges across SerializedFiles loaded by UnityPy."""
    index = ReferenceIndex()
    asset_list = list(assets)
    objects: dict[ObjectId, Any] = {}
    for asset in asset_list:
        name = _asset_name(asset, "unknown")
        index.externals_by_file[name] = _external_names(asset)
        for path_id, obj in getattr(asset, "objects", {}).items():
            if class_ids is not None and getattr(obj, "class_id", None) not in class_ids:
                continue
            objects[ObjectId(name, int(path_id))] = obj
    index.objects = set(objects)

    for asset in asset_list:
        source_file = _asset_name(asset, "unknown")
        for path_id, obj in getattr(asset, "objects", {}).items():
            if class_ids is not None and getattr(obj, "class_id", None) not in class_ids:
                continue
            source = ObjectId(source_file, int(path_id))
            if not read_typetree:
                continue
            try:
                tree = obj.read_typetree()
            except Exception as exc:  # noqa: BLE001 - collect per-object failures
                edge = ReferenceEdge(
                    source=source,
                    field="<typetree>",
                    file_id=-1,
                    path_id=0,
                    target=None,
                    external_name=f"read_typetree_failed:{exc.__class__.__name__}",
                )
                index.edges.append(edge)
                index.unresolved.append(edge)
                continue
            for field_path, pptr in iter_pptrs(tree):
                file_id = int(pptr["m_FileID"])
                target_path = int(pptr["m_PathID"])
                target, external_name, is_null = resolve_pptr(
                    source_file,
                    file_id,
                    target_path,
                    objects=objects,
                    externals=index.externals_by_file,
                )
                edge = ReferenceEdge(
                    source=source,
                    field=field_path,
                    file_id=file_id,
                    path_id=target_path,
                    target=target,
                    external_name=external_name,
                    null=is_null,
                )
                index.edges.append(edge)
                if not is_null and target is None:
                    index.unresolved.append(edge)
    return index


def summarize_unresolved(index: ReferenceIndex, *, limit: int = 50) -> dict[str, Any]:
    by_field: dict[str, int] = defaultdict(int)
    for edge in index.unresolved:
        by_field[edge.field] += 1
    return {
        "unresolved_count": len(index.unresolved),
        "by_field": dict(sorted(by_field.items(), key=lambda item: (-item[1], item[0]))),
        "samples": [asdict(edge) for edge in index.unresolved[:limit]],
    }
