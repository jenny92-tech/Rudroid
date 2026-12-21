#!/usr/bin/env python3
# INPUT:  Unity resource tree, optional archive entry sizes and original audit JSON
# OUTPUT:  read-only texture/audio/video/stream audit and gated original comparison
# POS:    finds resource conversion defects and candidates without rewriting games
# SPDX-License-Identifier: LicenseRef-Rudroid-NC-SourceShare-1.0
# Copyright (c) 2026 jenny92-tech and the Rudroid contributors
"""Read-only resource audit. Payload totals describe files, not live game RAM."""
import argparse
from collections import Counter, defaultdict
import gc
import hashlib
import re
import json
import math
import ntpath
from pathlib import Path
import time

import UnityPy
from UnityPy.enums import TextureFormat

if __package__ and "." in __package__:
    from ..legacy_unity.references import ObjectId, _external_names, iter_pptrs, resolve_pptr
    from ..unity_assets import _is_bundle, atomic_json, fingerprint
    from .texture_policy import astc_block_of, astc_bytes, sensitive_name_reason
    from .astc_retier import STREAM_FIELDS, _stream_ref, collect_font_textures
else:
    import sys
    sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
    from legacy_unity.references import ObjectId, _external_names, iter_pptrs, resolve_pptr
    from unity_assets import _is_bundle, atomic_json, fingerprint
    from unity_astc.texture_policy import astc_block_of, astc_bytes, sensitive_name_reason
    from unity_astc.astc_retier import STREAM_FIELDS, _stream_ref, collect_font_textures


def container_key(relative):
    """Keep PAD namespaces apart; strip only the generic FAT32 shard segment."""
    parts = list(Path(relative).parts)
    prefix = "base"
    if "assetpacks" in parts:
        index = parts.index("assetpacks")
        if index + 1 < len(parts):
            prefix = "assetpack/" + parts[index + 1]
    return prefix + "/" + parts[-1].replace("|", "-")


def external_sizes(root, archive_index):
    sizes = {}
    if archive_index:
        data = json.loads(Path(archive_index).read_text())
        for item in data["entries"]:
            if "Size" in item:
                sizes[item["Path"]] = int(item["Size"])
    for path in root.rglob("*"):
        if path.is_file() and path.suffix.lower() in (".ress", ".resource"):
            sizes[path.relative_to(root).as_posix()] = path.stat().st_size
    return sizes


def stream_location(env, container, ref, sizes):
    name, offset, size = ref
    base = ntpath.basename(name)
    # Exact stream names only; an audio .resource must never alias a texture .resS.
    reader = env.get_cab(base)
    length = getattr(reader, "Length", None)
    if length is not None:
        return {"path": name, "offset": offset, "size": size,
                "storage": "internal", "available": length,
                "valid_range": offset >= 0 and size >= 0 and offset + size <= length}
    relative = (Path(container).parent / base).as_posix()
    if relative in sizes:
        return {"path": name, "offset": offset, "size": size,
                "storage": "external", "available": sizes[relative],
                "valid_range": offset >= 0 and size >= 0 and offset + size <= sizes[relative]}
    return {"path": name, "offset": offset, "size": size,
            "storage": "unresolved", "valid_range": None}


def texture_record(texture, obj, fonts):
    width, height = texture.m_Width, texture.m_Height
    count = texture.m_MipCount or 1
    fmt = TextureFormat(texture.m_TextureFormat).name
    block = astc_block_of(texture.m_TextureFormat)
    stream = getattr(texture, "m_StreamData", None)
    data = texture.image_data
    payload = len(data) if data else (stream.size if stream and stream.path else 0)
    font = (texture.m_Name.endswith(" Atlas") or
            (ntpath.basename(obj.assets_file.name), obj.path_id) in fonts)
    protected = font or bool(sensitive_name_reason(texture.m_Name))
    images = getattr(texture, "m_ImageCount", 1)
    expected = (astc_bytes(width, height, block, count) * images
                if block and min(width, height) > 0 and images > 0 else None)
    raw = fmt in ("RGBA32", "RGB24", "ARGB32", "BGRA32")
    readable = getattr(texture, "m_IsReadable", None)
    candidate = raw and readable is False and not protected and max(width, height) > 256 and images == 1
    saving = (max(0, payload - astc_bytes(width, height, (8, 8), count))
              if candidate else 0)
    return {"assets_file": obj.assets_file.name, "path_id": obj.path_id,
            "name": texture.m_Name, "width": width, "height": height,
            "mips": count, "images": images, "format": fmt, "payload_bytes": payload,
            "expected_astc_bytes": expected,
            "astc_payload_matches": expected == payload if expected is not None else None,
            "cpu_readable": readable, "font": font, "protected": protected,
            "raw_astc8_candidate": candidate, "astc8_payload_reduction_estimate": saving,
            "decoded_rgba_base_bytes": max(0, width) * max(0, height) * 4}


class DependencyAudit:
    """Keep identities and references only, never retain a UnityPy environment."""
    def __init__(self, resident_scenes=0, min_seconds=2.0):
        self.resident_scenes = resident_scenes
        self.min_seconds = min_seconds
        self.scenes = {}
        self.audio = {}
        self.objects = {}
        self.external = {}
        self.names = defaultdict(set)
        self.edges = []
        self.failures = Counter()
        self.shaders = defaultdict(list)
        self.scripts = {}
        self.header_only = 0

    def add(self, relative, obj):
        asset = obj.assets_file
        scope = relative + "::" + asset.name
        if scope not in self.external:
            self.names[ntpath.basename(asset.name).lower()].add(scope)
            self.external[scope] = _external_names(asset)
            # Pair levelN and sharedassetsN within one Data directory only.
            match = re.fullmatch(r"(?:level([0-9]+)|sharedassets([0-9]+)\.assets)", Path(relative).name)
            if match and ntpath.basename(asset.name) == Path(relative).name:
                self.scenes[scope] = (str(Path(relative).parent), int(match[1] or match[2]))
        source = ObjectId(scope, obj.path_id)
        kind = obj.type.name
        self.objects[source] = kind
        if kind in {"Texture2D", "AudioClip", "TextAsset"}:
            return
        try:
            if kind == "MonoScript":
                script = obj.read()
                name = ".".join(filter(None, (script.m_Namespace, script.m_ClassName)))
                self.scripts[source] = f"{script.m_AssemblyName}:{name}"
                return
            if kind == "Shader":
                digest = hashlib.sha256(obj.get_raw_data()).hexdigest()
                self.shaders[digest].append(source.key())
            try:
                tree = obj.read_typetree()
            except ValueError:
                if kind != "MonoBehaviour":
                    raise
                # Unity's common header is known even when game fields are stripped.
                # Never treat a recovered header as a complete dependency list.
                head = obj.parse_monobehaviour_head()
                tree = {key: {"m_FileID": ptr.m_FileID, "m_PathID": ptr.m_PathID}
                        for key, ptr in (("m_Script", head.m_Script), ("m_GameObject", head.m_GameObject))}
                self.header_only += 1
            for field, ptr in iter_pptrs(tree):
                file_id, path_id = int(ptr["m_FileID"]), int(ptr["m_PathID"])
                if file_id or path_id:
                    preload = ((kind == "PreloadData" and field.startswith("m_Assets[")) or
                               (kind == "AssetBundle" and field.startswith("m_PreloadTable[")))
                    script_ref = kind == "MonoBehaviour" and field == "m_Script"
                    role = None
                    if kind == "SpriteAtlas" and field.startswith("m_RenderDataMap[") and field.endswith(".texture"):
                        role = "atlas_entries"
                    elif kind == "Sprite" and field == "m_RD.texture":
                        role = "sprite_render_data"
                    self.edges.append((source, file_id, path_id, preload, script_ref, role))
        except Exception as exc:
            self.failures[kind + ":" + type(exc).__name__] += 1

    def scene_audio(self, held):
        # Static working sets overlap. A clip shared by several scenes is counted
        # once per scene, never as a sum of resident allocations across scenes.
        base = defaultdict(set)
        for key in self.audio:
            if key.file in self.scenes:
                held[self.scenes[key.file]].add(key)
        for (root, index), keys in held.items():
            if index < self.resident_scenes:
                base[root].update(keys)
        rows = []
        for root, index in sorted(set(self.scenes.values())):
            keys = held[root, index] | base[root]
            pcm = [k for k in keys if self.audio[k]["load_type"] == 0]
            candidates = [k for k in pcm if self.audio[k]["compression"] == 1
                          and self.audio[k]["seconds"] >= self.min_seconds]
            def size(k):
                return self.audio[k]["pcm16_bytes_estimate"]
            rows.append({"directory": root, "scene": index, "clips": len(keys),
                         "pcm16_bytes_estimate": sum(map(size, pcm)),
                         "candidate_pcm16_bytes": sum(map(size, candidates)),
                         "candidates": [k.key() for k in sorted(candidates, key=lambda k: (-size(k), k.key()))]})
        return {"resident_scenes": self.resident_scenes, "min_seconds": self.min_seconds,
                "unassigned_clips": len(self.audio.keys() - set().union(*held.values())), "scenes": rows}

    def report(self):
        # A same-named file in another bundle is not evidence of identity.
        unique = {name: next(iter(files)) for name, files in self.names.items() if len(files) == 1}
        external = {scope: [unique.get(ntpath.basename(n).lower(), "") for n in names]
                    for scope, names in self.external.items()}
        counts = Counter()
        missing = Counter()
        preloads = defaultdict(set)
        other = Counter()
        components = Counter()
        by_file = defaultdict(Counter)
        held = defaultdict(set)
        sprite_refs = defaultdict(Counter)
        texture_users = defaultdict(set)
        for source, file_id, path_id, preload, script_ref, role in self.edges:
            target, _, _ = resolve_pptr(source.file, file_id, path_id,
                                        objects=self.objects, externals=external)
            if target is None:
                counts["unresolved"] += 1
                names = self.external[source.file]
                name = (source.file if not file_id else names[file_id - 1]
                        if 0 < file_id <= len(names) else "<invalid file ID>")
                missing[name] += 1
            elif preload:
                counts["preload"] += 1
                preloads[target].add(source.key())
                if target in self.audio and source.file in self.scenes and self.objects[source] == "PreloadData":
                    held[self.scenes[source.file]].add(target)
            else:
                counts["other"] += 1
                other[target] += 1
                if role and self.objects[target] == "Texture2D":
                    sprite_refs[target][role] += 1
                    if file_id:
                        sprite_refs[target]["external_refs"] += 1
                elif self.objects[target] == "Texture2D":
                    texture_users[target].add((source.key(), self.objects[source]))
                if script_ref and target in self.scripts:
                    components[self.scripts[target]] += 1
                    by_file[source.file][self.scripts[target]] += 1
        # Other users may sample pixel coordinates directly. Even a zero
        # count does not exclude dynamic loads or stripped script fields.
        textures = [{"target": k.key(), "atlas_entries": refs["atlas_entries"],
                     "sprite_render_data": refs["sprite_render_data"],
                     "external_refs": refs["external_refs"],
                     "other_users": [{"source": src, "type": kind}
                                     for src, kind in sorted(texture_users[k])],
                     "other_nonpreload_refs": other[k] - refs["atlas_entries"] - refs["sprite_render_data"]}
                    for k, refs in sorted(sprite_refs.items(), key=lambda item: item[0].key())]
        return {"scene_audio": self.scene_audio(held), "sprite_texture_refs": textures,
                "edges": dict(counts), "unresolved_by_file": dict(missing),
                "failed_objects": dict(self.failures), "header_only": self.header_only,
                "script_references": dict(components.most_common()),
                "script_references_by_file": dict(by_file),
                "preload_targets": [{"target": target.key(), "type": self.objects[target],
                                     "sources": sorted(sources), "other_incoming": other[target]}
                                    for target, sources in preloads.items()],
                "identical_shader_bytes": {h: ids for h, ids in self.shaders.items() if len(ids) > 1}}


def scan_container(path, root, sizes, audit=None):
    relative = path.relative_to(root).as_posix()
    before = path.stat()
    result = {"container": relative, "key": container_key(relative),
              "fingerprint": fingerprint(path), "textures": [], "audio": [],
              "video": [], "streams": [], "errors": [], "objects": 0}
    try:
        env = UnityPy.load(str(path))
        if not env.objects:
            result["errors"].append("no serialized objects; not a verified Unity container")
        fonts = collect_font_textures(env)
        versions = set()
        for obj in env.objects:
            result["objects"] += 1
            versions.add(str(obj.assets_file.unity_version))
            kind = obj.type.name
            if audit is not None:
                audit.add(relative, obj)
            if kind not in STREAM_FIELDS:
                continue
            try:
                data = obj.read()
                if kind == "Texture2D":
                    result["textures"].append(texture_record(data, obj, fonts))
                elif kind == "AudioClip":
                    duration = float(data.m_Length)
                    channels, frequency = int(data.m_Channels), int(data.m_Frequency)
                    if not math.isfinite(duration) or duration < 0 or channels < 0 or frequency < 0:
                        raise ValueError("invalid audio metadata")
                    result["audio"].append({"assets_file": obj.assets_file.name, "path_id": obj.path_id,
                                            "name": data.m_Name, "seconds": duration,
                                            "channels": channels, "frequency": frequency,
                                            "load_type": int(data.m_LoadType),
                                            "preload": bool(data.m_PreloadAudioData),
                                            "compression": int(data.m_CompressionFormat),
                                            "pcm16_bytes_estimate": int(duration * channels * frequency * 2)})
                    if audit is not None:
                        audit.audio[ObjectId(relative + "::" + obj.assets_file.name, obj.path_id)] = result["audio"][-1]
                elif kind == "VideoClip":
                    result["video"].append({"name": data.m_Name,
                                            "metadata_width": getattr(data, "m_Width", None),
                                            "metadata_height": getattr(data, "m_Height", None),
                                            "note": "metadata dimensions do not prove coded stream dimensions"})
                field = STREAM_FIELDS.get(kind)
                ref = _stream_ref(data, field) if field else None
                if ref:
                    item = stream_location(env, relative, ref, sizes)
                    item.update(kind=kind, name=getattr(data, "m_Name", ""), path_id=obj.path_id)
                    result["streams"].append(item)
                    if kind == "AudioClip":
                        result["audio"][-1]["storage"] = item["storage"]
            except Exception as error:
                result["errors"].append(f"{kind}/{obj.path_id}: {type(error).__name__}: {error}")
        result["unity_versions"] = sorted(versions)
        flags = getattr(env.file, "dataflags", None)
        result["unityfs_flags"] = int(flags) if flags is not None else None
    except Exception as error:
        result["errors"].append(f"{type(error).__name__}: {error}")
    after = path.stat()
    if (before.st_size, before.st_mtime_ns, before.st_ctime_ns) != (
            after.st_size, after.st_mtime_ns, after.st_ctime_ns):
        result["errors"].append("source changed during scan")
    return result


def summarize(containers):
    textures = [t for c in containers for t in c["textures"]]
    audio = [t for c in containers for t in c["audio"]]
    streams = [t for c in containers for t in c["streams"]]
    formats = Counter()
    payloads = Counter()
    for texture in textures:
        formats[texture["format"]] += 1
        payloads[texture["format"]] += texture["payload_bytes"]
    duplicates = defaultdict(list)
    for container in containers:
        duplicates[container["fingerprint"]["sha256"]].append(container["container"])
    return {"containers": len(containers), "objects": sum(c["objects"] for c in containers),
            "textures": len(textures), "formats": dict(formats),
            "texture_payload_bytes_by_format": dict(payloads),
            "cpu_readable": sum(t["cpu_readable"] is True for t in textures),
            "readability_unknown": sum(t["cpu_readable"] is None for t in textures),
            "raw_astc8_candidates": sum(t["raw_astc8_candidate"] for t in textures),
            "astc8_payload_reduction_estimate": sum(t["astc8_payload_reduction_estimate"] for t in textures),
            "astc_payload_mismatches": sum(t["astc_payload_matches"] is False for t in textures),
            "multi_mip_textures": sum(t["mips"] > 1 for t in textures),
            "large_textures_over_2048": sum(max(t["width"], t["height"]) > 2048 for t in textures),
            "audio_clips": len(audio),
            "long_nonstream_audio": sum(t["seconds"] >= 30 and t["load_type"] in (0, 1) for t in audio),
            "long_external_nonstream_audio": sum(t["seconds"] >= 30 and t["load_type"] in (0, 1)
                                                  and t.get("storage") == "external" for t in audio),
            "video_clips": sum(len(c["video"]) for c in containers),
            "invalid_stream_ranges": sum(t["valid_range"] is False for t in streams),
            "unresolved_streams": sum(t["valid_range"] is None for t in streams),
            "parse_errors": sum(len(c["errors"]) for c in containers),
            "identical_container_groups": [group for group in duplicates.values() if len(group) > 1]}


def compare(original, processed):
    originals, results = defaultdict(list), defaultdict(list)
    for container in original["containers"]:
        originals[container["key"]].append(container)
    for container in processed["containers"]:
        results[container["key"]].append(container)
    changes, incompatible, ambiguous = [], [], []
    paired = 0
    for key in sorted(originals.keys() & results.keys()):
        if len(originals[key]) != 1 or len(results[key]) != 1:
            ambiguous.append(key)
            continue
        before, after = originals[key][0], results[key][0]
        if before.get("unity_versions") != after.get("unity_versions"):
            incompatible.append(key)
            continue
        index = {(t["assets_file"], t["path_id"]): t for t in before["textures"]}
        for texture in after["textures"]:
            previous = index.get((texture["assets_file"], texture["path_id"]))
            if previous is None or any(previous[field] != texture[field]
                                       for field in ("name", "width", "height")):
                continue
            paired += 1
            if previous["mips"] != texture["mips"]:
                changes.append({"container": key, "name": texture["name"],
                                "assets_file": texture["assets_file"], "path_id": texture["path_id"],
                                "width": texture["width"], "height": texture["height"],
                                "source_mips": previous["mips"], "processed_mips": texture["mips"]})
    return {"paired_textures": paired, "mip_changes": changes,
            "reduced_mip_textures": sum(t["source_mips"] > t["processed_mips"] for t in changes),
            "incompatible_unity_builds": incompatible, "ambiguous_containers": ambiguous}


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("--archive-index", type=Path)
    parser.add_argument("--compare", type=Path, help="original report; only matching objects/builds are paired")
    parser.add_argument("--dependencies", action="store_true", help="audit static preload references and identical shader bytes")
    parser.add_argument("--resident-scenes", type=int, default=0, help="assume first N scenes remain loaded per Data tree")
    parser.add_argument("--min-seconds", type=float, default=2.0, help="minimum duration for Vorbis candidates")
    args = parser.parse_args(argv)
    if args.resident_scenes < 0 or not math.isfinite(args.min_seconds) or args.min_seconds < 0:
        parser.error("resident scene count and minimum duration must be finite and nonnegative")
    audit = DependencyAudit(args.resident_scenes, args.min_seconds) if args.dependencies else None
    root = args.root.resolve(strict=True)
    output = args.output.resolve()
    if output == root or root in output.parents:
        parser.error("audit output must be outside the resource input tree")
    start = time.monotonic()
    paths = sorted(p for p in root.rglob("*") if p.is_file() and
                   (p.suffix in (".bundle", ".unity3d", ".assets") or
                    p.name in {"globalgamemanagers", "unity default resources", "unity_builtin_extra"}
                    or re.fullmatch(r"level[0-9]+", p.name)
                    or _is_bundle(p)))
    if not paths:
        parser.error("no Unity containers found; do not run this adapter on other engines")
    sizes = external_sizes(root, args.archive_index)
    containers = []
    for index, path in enumerate(paths, 1):
        if path.is_symlink():
            parser.error(f"input symlink is not supported: {path}")
        containers.append(scan_container(path, root, sizes, audit))
        if index % 32 == 0:
            gc.collect()
        if index % 100 == 0 or index == len(paths):
            print(f"SCAN {index}/{len(paths)} ({time.monotonic() - start:.1f}s)", flush=True)
    report = {"root": str(root), "seconds": round(time.monotonic() - start, 3),
              "scope": "all discovered Unity containers; metadata/ranges, no image decode or runtime residency proof",
              "summary": summarize(containers), "containers": containers}
    if args.compare:
        report["comparison"] = compare(json.loads(args.compare.read_text()), report)
    summary = report["summary"]
    incomplete = summary["parse_errors"] or summary["unresolved_streams"]
    if audit is not None:
        deps = report["dependencies"] = audit.report()
        incomplete = incomplete or deps["header_only"] or deps["failed_objects"] or deps["edges"].get("unresolved")
    invalid = summary["invalid_stream_ranges"] or summary["astc_payload_mismatches"]
    report["status"] = "partial" if incomplete else ("issues_found" if invalid else "complete")
    atomic_json(output, report)
    print(json.dumps({"output": str(output), "status": report["status"],
                      "summary": report["summary"]}, ensure_ascii=False), flush=True)
    return 1 if incomplete or invalid else 0


if __name__ == "__main__":
    raise SystemExit(main())
