# INPUT:  Extracted Unity Data directory and a level asset name
# OUTPUT: Intermediate scene dump (hierarchy, cameras, OBJ meshes, material map)
# POS:    Offline 2A specimen path before target Player import
# SPDX-License-Identifier: LicenseRef-Rudroid-NC-SourceShare-1.0
from __future__ import annotations

import json
import re
from collections import Counter, defaultdict
from dataclasses import asdict
from pathlib import Path
from typing import Any

from .asset_index import AssetIndex
from .references import ObjectId

BUILTIN_EXTERNAL = "unity default resources"


def _safe_name(text: str, fallback: str) -> str:
    cleaned = re.sub(r"[^A-Za-z0-9._-]+", "_", text.strip())[:80].strip("._")
    return cleaned or fallback


def _vec(value: Any) -> list[float] | None:
    if value is None:
        return None
    if isinstance(value, dict):
        return [float(value.get("x", 0.0)), float(value.get("y", 0.0)), float(value.get("z", 0.0))]
    if hasattr(value, "x"):
        return [float(value.x), float(value.y), float(getattr(value, "z", 0.0))]
    if isinstance(value, (list, tuple)) and len(value) >= 3:
        return [float(value[0]), float(value[1]), float(value[2])]
    return None


def _quat(value: Any) -> list[float] | None:
    if value is None:
        return None
    if isinstance(value, dict):
        return [
            float(value.get("x", 0.0)),
            float(value.get("y", 0.0)),
            float(value.get("z", 0.0)),
            float(value.get("w", 1.0)),
        ]
    if hasattr(value, "x"):
        return [float(value.x), float(value.y), float(value.z), float(value.w)]
    return None


def _pptr(value: Any) -> dict[str, int] | None:
    if not isinstance(value, dict):
        return None
    return {"m_FileID": int(value.get("m_FileID", 0)), "m_PathID": int(value.get("m_PathID", 0))}


def export_mesh_obj(mesh_obj: Any, destination: Path) -> dict[str, Any]:
    mesh = mesh_obj.read()
    name = getattr(mesh, "m_Name", None) or "mesh"
    text = mesh.export(format="obj")
    destination.parent.mkdir(parents=True, exist_ok=True)
    destination.write_text(text, encoding="utf-8")
    vertex_lines = sum(1 for line in text.splitlines() if line.startswith("v "))
    face_lines = sum(1 for line in text.splitlines() if line.startswith("f "))
    return {
        "name": name,
        "path": destination.name,
        "vertex_lines": vertex_lines,
        "face_lines": face_lines,
        "bytes": destination.stat().st_size,
    }


def _material_summary(tree: dict[str, Any]) -> dict[str, Any]:
    saved = tree.get("m_SavedProperties") or {}
    textures = []
    for entry in saved.get("m_TexEnvs") or []:
        if isinstance(entry, dict) and len(entry) == 1:
            key, value = next(iter(entry.items()))
        elif isinstance(entry, (list, tuple)) and len(entry) == 2:
            key, value = entry
        else:
            continue
        tex = value.get("m_Texture") if isinstance(value, dict) else None
        textures.append(
            {
                "name": key,
                "texture": _pptr(tex) if tex else None,
                "scale": _vec(value.get("m_Scale")) if isinstance(value, dict) else None,
                "offset": _vec(value.get("m_Offset")) if isinstance(value, dict) else None,
            }
        )
    colors = []
    for entry in saved.get("m_Colors") or []:
        if isinstance(entry, dict) and len(entry) == 1:
            key, value = next(iter(entry.items()))
            colors.append({"name": key, "value": value})
    floats = []
    for entry in saved.get("m_Floats") or []:
        if isinstance(entry, dict) and len(entry) == 1:
            key, value = next(iter(entry.items()))
            floats.append({"name": key, "value": value})
    return {
        "name": tree.get("m_Name"),
        "shader": _pptr(tree.get("m_Shader")),
        "textures": textures,
        "colors": colors,
        "floats": floats,
    }


def export_scene(
    data_dir: Path | str,
    *,
    level: str = "level1",
    out_dir: Path | str,
    max_meshes: int | None = None,
    include_combined: bool = True,
) -> dict[str, Any]:
    try:
        import UnityPy
    except ImportError as exc:  # pragma: no cover
        raise RuntimeError("UnityPy is required for scene export") from exc

    source = Path(data_dir)
    destination = Path(out_dir)
    destination.mkdir(parents=True, exist_ok=True)
    meshes_dir = destination / "meshes"
    meshes_dir.mkdir(exist_ok=True)

    env = UnityPy.load(str(source))
    index = AssetIndex(env)
    level_asset = index.assets_by_name.get(level)
    if level_asset is None:
        raise FileNotFoundError(f"Level asset not found: {level}")

    transforms: dict[int, dict[str, Any]] = {}
    game_objects: dict[int, dict[str, Any]] = {}
    for path_id, obj in level_asset.objects.items():
        if obj.class_id == 1:
            tree = obj.read_typetree()
            # Unity 3.5 component pairs may be (class_id, pptr) tuples.
            comps = []
            for item in tree.get("m_Component") or []:
                if isinstance(item, dict) and "component" in item:
                    comps.append(_pptr(item["component"]))
                elif isinstance(item, (list, tuple)) and len(item) == 2 and isinstance(item[1], dict):
                    comps.append(_pptr(item[1]))
                elif isinstance(item, dict) and "m_PathID" in item:
                    comps.append(_pptr(item))
            game_objects[int(path_id)] = {
                "path_id": int(path_id),
                "name": tree.get("m_Name"),
                "components": [c for c in comps if c],
            }
        elif obj.class_id == 4:
            tree = obj.read_typetree()
            transforms[int(path_id)] = {
                "path_id": int(path_id),
                "game_object": _pptr(tree.get("m_GameObject")),
                "father": _pptr(tree.get("m_Father")),
                "children": [_pptr(child) for child in (tree.get("m_Children") or []) if _pptr(child)],
                "local_position": _vec(tree.get("m_LocalPosition")),
                "local_rotation": _quat(tree.get("m_LocalRotation")),
                "local_scale": _vec(tree.get("m_LocalScale")),
            }

    cameras = []
    for path_id, obj in level_asset.objects.items():
        if obj.class_id != 20:
            continue
        tree = obj.read_typetree()
        go_ref = _pptr(tree.get("m_GameObject"))
        go_name = None
        transform = None
        if go_ref and go_ref["m_FileID"] == 0:
            go_name = (game_objects.get(go_ref["m_PathID"]) or {}).get("name")
            for tr_id, tr in transforms.items():
                if tr.get("game_object") and tr["game_object"]["m_PathID"] == go_ref["m_PathID"]:
                    transform = tr
                    break
        cameras.append(
            {
                "path_id": int(path_id),
                "game_object": go_ref,
                "name": go_name,
                "enabled": tree.get("m_Enabled"),
                "orthographic": tree.get("orthographic"),
                "field_of_view": tree.get("field of view"),
                "near_clip": tree.get("near clip plane"),
                "far_clip": tree.get("far clip plane"),
                "depth": tree.get("m_Depth"),
                "clear_flags": tree.get("m_ClearFlags"),
                "culling_mask": tree.get("m_CullingMask"),
                "transform": transform,
            }
        )

    mesh_exports: dict[str, dict[str, Any]] = {}
    materials: dict[str, dict[str, Any]] = {}
    renderers = []
    builtin_refs: Counter[str] = Counter()
    mesh_failures: list[dict[str, Any]] = []
    exported_count = 0

    for path_id, obj in level_asset.objects.items():
        if obj.class_id not in (23, 33):  # MeshRenderer, MeshFilter
            continue
        tree = obj.read_typetree()
        go_ref = _pptr(tree.get("m_GameObject"))
        entry: dict[str, Any] = {
            "path_id": int(path_id),
            "class_id": int(obj.class_id),
            "type": "MeshRenderer" if obj.class_id == 23 else "MeshFilter",
            "game_object": go_ref,
            "enabled": tree.get("m_Enabled", 1),
        }
        if obj.class_id == 33:
            mesh_ref = _pptr(tree.get("m_Mesh"))
            entry["mesh"] = mesh_ref
            if mesh_ref and mesh_ref["m_PathID"]:
                mesh_obj, object_id, external = index.resolve(
                    level_asset, mesh_ref["m_FileID"], mesh_ref["m_PathID"]
                )
                if external == BUILTIN_EXTERNAL or (object_id and object_id.file == BUILTIN_EXTERNAL):
                    builtin_refs["mesh"] += 1
                    entry["mesh_id"] = object_id.key() if object_id else None
                    entry["builtin"] = True
                elif mesh_obj is None:
                    entry["mesh_missing"] = True
                else:
                    assert object_id is not None
                    key = object_id.key()
                    entry["mesh_id"] = key
                    if key not in mesh_exports:
                        if max_meshes is not None and exported_count >= max_meshes:
                            entry["mesh_skipped"] = True
                        else:
                            try:
                                mesh_name = mesh_obj.read_typetree().get("m_Name") or f"mesh_{object_id.path_id}"
                            except Exception:  # noqa: BLE001
                                mesh_name = f"mesh_{object_id.path_id}"
                            if not include_combined and "Combined Mesh" in str(mesh_name):
                                entry["mesh_skipped_combined"] = True
                            else:
                                file_name = (
                                    f"{_safe_name(object_id.file, 'file')}_"
                                    f"{object_id.path_id}_"
                                    f"{_safe_name(str(mesh_name), 'mesh')}.obj"
                                )
                                try:
                                    info = export_mesh_obj(mesh_obj, meshes_dir / file_name)
                                    info.update({"id": key, "source": asdict(object_id)})
                                    mesh_exports[key] = info
                                    exported_count += 1
                                except Exception as exc:  # noqa: BLE001
                                    mesh_failures.append({"id": key, "error": f"{exc.__class__.__name__}: {exc}"})
                                    entry["mesh_export_failed"] = True
        else:
            mat_refs = []
            for ref in tree.get("m_Materials") or []:
                pptr = _pptr(ref)
                if not pptr or not pptr["m_PathID"]:
                    continue
                mat_obj, object_id, external = index.resolve(level_asset, pptr["m_FileID"], pptr["m_PathID"])
                if external == BUILTIN_EXTERNAL or (object_id and object_id.file == BUILTIN_EXTERNAL):
                    builtin_refs["material"] += 1
                    mat_refs.append({"id": object_id.key() if object_id else None, "builtin": True})
                    continue
                if mat_obj is None or object_id is None:
                    mat_refs.append({"missing": True, "pptr": pptr})
                    continue
                key = object_id.key()
                if key not in materials:
                    materials[key] = {
                        "id": key,
                        "source": asdict(object_id),
                        **_material_summary(mat_obj.read_typetree()),
                    }
                mat_refs.append({"id": key})
            entry["materials"] = mat_refs
        renderers.append(entry)

    hierarchy = {
        "level": level,
        "game_object_count": len(game_objects),
        "transform_count": len(transforms),
        "game_objects": list(game_objects.values()),
        "transforms": list(transforms.values()),
    }
    manifest = {
        "source": str(source),
        "level": level,
        "out": str(destination),
        "game_objects": len(game_objects),
        "transforms": len(transforms),
        "cameras": cameras,
        "mesh_export_count": len(mesh_exports),
        "material_count": len(materials),
        "renderer_records": len(renderers),
        "builtin_refs": dict(builtin_refs),
        "mesh_failures": mesh_failures,
        "notes": [
            "OBJ meshes are intermediate specimens for target-engine import, not Player-ready assets.",
            f"Builtin external '{BUILTIN_EXTERNAL}' entries need placeholders in the target project.",
            "MainCamera candidate is the non-orthographic camera with a non-zero culling mask.",
        ],
    }

    (destination / "manifest.json").write_text(json.dumps(manifest, indent=2, sort_keys=True) + "\n")
    (destination / "hierarchy.json").write_text(json.dumps(hierarchy, indent=2, sort_keys=True) + "\n")
    (destination / "cameras.json").write_text(json.dumps(cameras, indent=2, sort_keys=True) + "\n")
    (destination / "materials.json").write_text(json.dumps(list(materials.values()), indent=2, sort_keys=True) + "\n")
    (destination / "renderers.json").write_text(json.dumps(renderers, indent=2, sort_keys=True) + "\n")
    (destination / "meshes.json").write_text(json.dumps(list(mesh_exports.values()), indent=2, sort_keys=True) + "\n")
    return manifest
