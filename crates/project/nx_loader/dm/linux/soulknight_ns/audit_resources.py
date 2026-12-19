"""Read-only audit of the fingerprinted Soul Knight NS RomFS and an optional overlay."""
import argparse
from collections import Counter
import csv
from hashlib import sha256
import json
from pathlib import Path
import re
import sys
import tempfile
import zlib

from prepare_atlas_overlay import (CATALOG_LOOSE, COMPACT_POOLS_DIGEST, PLAYER_SETTINGS, REL,
                                   ROOT, catalog_inputs, catalog_reason, encode_checked, file_set,
                                   font_keys, unpack)


# No UnityPy import until the caller has checked the private source fingerprint.
def pointers(value):
    """Only typed Unity pointers. A bare integer can be a game ID or arbitrary data."""
    if isinstance(value, dict):
        if "m_PathID" in value and "m_FileID" in value:
            if value["m_PathID"]:
                yield value["m_FileID"], value["m_PathID"]
            return
        value = value.values()
    for item in value:
        if isinstance(item, (dict, list, tuple)):
            yield from pointers(item)


def read_span(data, offset, size, name):
    if offset < 0 or size <= 0 or offset + size > len(data):
        raise ValueError(f"Invalid stream range: {name}")
    return data[offset:offset+size]


def bundle_graph(manifest, sidecars):
    # Scene AssetBundle.m_Dependencies can be empty. Use the root manifest,
    # cross-check its text export and all per-bundle dependency lists.
    names = dict(manifest.AssetBundleNames)
    graph = {names[index]: sorted(names[d] for d in item.AssetBundleDependencies)
             for index, item in manifest.AssetBundleInfos}
    text_graph = {}
    for line in sidecars["AssetBundles"].splitlines():
        if line.startswith("      Name: "):
            owner = line.split(": ", 1)[1]
            text_graph[owner] = []
        elif line.strip().startswith("Dependency_"):
            text_graph[owner].append(line.split(": ", 1)[1])
    if (graph != {k: sorted(v) for k, v in text_graph.items()} or
            set(graph) != set(sidecars) - {"AssetBundles"}):
        raise ValueError("Manifest disagrees with the bundle set")
    for name, deps in graph.items():
        data = sidecars[name].split("\nDependencies:", 1)[1]
        listed = sorted(line.rsplit("/AssetBundles/", 1)[-1]
                        for line in data.splitlines() if line.startswith("- "))
        if listed != deps:
            raise ValueError(f"Dependency mismatch: {name}")
    return graph


class References:
    def __init__(self):
        self.owners = {}
        self.targets = Counter()
        self.first = {}
        self.templates = {}
        self.resolved = 0
        self.scripts = {}
        self.incomplete = []
        self.partial = Counter()
        self.opaque = Counter()
        self.preloads = 0

    def collect(self, rel, obj):
        owner = obj.assets_file
        name = owner.name.lower()
        if name not in self.owners:
            self.owners[name] = (rel, set(), [name] + [Path(e.path).name.lower() for e in owner.externals])
        container, ids, names = self.owners[name]
        if container != rel or obj.path_id in ids:
            raise ValueError(f"Ambiguous serialized owner: {name}")
        ids.add(obj.path_id)
        kind = obj.type.name
        # The same IL2CPP scripts appear with type trees in the bundles and
        # without them in loose levels. Reuse only an exact script ID AND
        # serialized layout hash from this build, requiring a full byte read.
        layout = getattr(obj, "serialized_type", None)
        template = None
        if kind == "MonoBehaviour" and layout and layout.script_id and layout.old_type_hash:
            identity = (layout.script_id, layout.old_type_hash)
            if layout.node:
                self.templates[identity] = layout.node
            else:
                template = self.templates.get(identity)
        try:
            tree = obj.read_typetree()
        except (ValueError, EOFError) as error:
            # IL2CPP loose scenes can lack script field layouts. Keep the
            # known base pointers but never count the tail as fully parsed.
            if kind == "MonoBehaviour" and "Expected to read" in str(error):
                if template is not None:
                    tree = obj.read_typetree(nodes=template)
                    self.resolved += 1
                else:
                    tree = obj.read_typetree(check_read=False)
                    self.partial[str(rel)] += 1
                    script = tree["m_Script"]
                    target = (names[script["m_FileID"]], script["m_PathID"])
                    self.incomplete.append((target, str(rel), name, obj.path_id))
            elif kind == "UnityConnectSettings" and isinstance(error, EOFError):
                self.opaque[str(rel)] += 1
                return
            else:
                raise
        if kind == "AssetBundle":
            self.preloads += len(tree["m_PreloadTable"])
        if kind == "MonoScript":
            self.scripts[name, obj.path_id] = ".".join(filter(None, (
                tree.get("m_Namespace"), tree.get("m_ClassName"))))
        for fid, pid in pointers(tree):
            if not 0 <= fid < len(names):
                raise ValueError(f"Out of bounds file ID: {name}/{obj.path_id}")
            key = (names[fid], pid)
            self.targets[key] += 1
            if key not in self.first:
                is_script = tree.get("m_Script") == {"m_FileID": fid, "m_PathID": pid}
                self.first[key] = (name, obj.path_id, kind, tree.get("m_Name", ""),
                                   "m_Script" if is_script else "")

    def report(self):
        missing = []
        for (name, pid), count in self.targets.items():
            if name not in self.owners or pid not in self.owners[name][1]:
                owner, obj_id, kind, label, field = self.first[name, pid]
                missing.append(dict(target=name, path_id=pid, references=count,
                                    first_file=str(self.owners[owner][0]), first_node=owner,
                                    first_id=obj_id, first_type=kind, first_name=label, field=field))
        incomplete = [dict(file=rel, node=owner, id=pid, script=self.scripts.get(target, ""),
                           script_node=target[0], script_id=target[1])
                      for target, rel, owner, pid in self.incomplete]
        return dict(nodes=len(self.owners), non_null=sum(self.targets.values()),
                    preload_slots=self.preloads, unique_targets=len(self.targets),
                    recovered_scripts=self.resolved, partial_scripts=self.partial,
                    partial_objects=incomplete, opaque_settings=self.opaque, unresolved=missing)


def stream_bytes(env, paths, rel, ref, streams):
    from unity_astc.resource_refs import internal_resource_name, resource_basename
    path, offset, size = ref
    if REL in rel.parents:
        node = internal_resource_name(env.file, path)
        if node is None:
            raise ValueError(f"Missing embedded stream: {rel}/{path}")
        if node not in streams:
            streams[node] = env.file.files[node].bytes
    else:
        node = rel.parent / resource_basename(path)
        if node not in streams:
            streams[node] = paths[node].read_bytes()
    return read_span(streams[node], offset, size, node)


def inspect(rel, paths, refs=None, screen=None):
    import UnityPy
    from UnityPy.enums import TextureFormat
    from unity_astc.astc_retier import STREAM_FIELDS, _stream_ref

    env = UnityPy.load(str(paths[rel]))
    objects, textures, audio, streams = {}, {}, {}, {}
    manifest = None
    fonts = font_keys(env) if any(o.type.name == "Texture2D" for o in env.objects) else set()
    for obj in env.objects:
        owner, pid, kind = obj.assets_file.name, obj.path_id, obj.type.name
        key = (owner, pid, kind)
        if key in objects:
            raise ValueError(f"Duplicate object in {rel}: {key}")
        if refs is not None:
            refs.collect(rel, obj)
        if kind == "AssetBundleManifest":
            manifest = obj.read()
        if kind != "Texture2D":
            objects[key] = sha256(obj.get_raw_data()).digest()
        if kind not in STREAM_FIELDS:
            continue
        asset = obj.read()
        ref = _stream_ref(asset, STREAM_FIELDS[kind])
        data = stream_bytes(env, paths, rel, ref, streams) if ref else b""
        if kind not in ("AudioClip", "Texture2D"):
            if ref:
                objects[key] = (objects[key], sha256(data).digest())
            continue
        if kind == "Texture2D" and asset.image_data:
            if ref:
                raise ValueError(f"Mixed pixel storage in {rel}: {key}")
            data = asset.image_data
        row = dict(file=rel.as_posix(), node=owner, id=pid, name=asset.m_Name, bytes=len(data),
                   sha256=sha256(data).hexdigest() if data else "", stream=ref[0] if ref else "",
                   offset=ref[1] if ref else 0)
        if kind == "AudioClip":
            if not data.startswith(b"FSB5"):
                raise ValueError(f"Unexpected audio payload in {rel}: {key}")
            audio[key] = dict(row, load=asset.m_LoadType, preload=asset.m_PreloadAudioData,
                              seconds=asset.m_Length, channels=asset.m_Channels,
                              hz=asset.m_Frequency, codec=asset.m_CompressionFormat)
            continue

        # Object offsets can move. Keep sampling settings, dimensions, alpha
        # flags, mip count, owner, name and all other unrelated fields fixed.
        fields = obj.read_typetree()
        for field in ("image data", "m_CompleteImageSize", "m_TextureFormat", "m_StreamData"):
            fields.pop(field, None)
        objects[key] = (fields, row["stream"])
        reason = ("engine" if rel.parent.name == "Resources" else
                  catalog_reason(asset, (owner, pid), fonts))
        quality, candidate = "unchecked", None
        if screen is not None and reason in (None, "small"):
            candidate = encode_checked(asset, screen)
            quality = "pass" if candidate else "keep-original"
        textures[key] = dict(row, width=asset.m_Width, height=asset.m_Height,
                             mips=asset.m_MipCount, readable=asset.m_IsReadable,
                             color_space=asset.m_ColorSpace, format=TextureFormat(asset.m_TextureFormat).name,
                             complete_size=asset.m_CompleteImageSize, quality=quality,
                             candidate_bytes=len(candidate) if candidate else 0,
                             candidate_sha256=sha256(candidate).hexdigest() if candidate else "",
                             reason=reason or "eligible")
    return objects, textures, audio, manifest


def compare(before, after):
    from unity_astc.texture_policy import astc_bytes
    if before[0] != after[0] or before[2] != after[2]:
        raise ValueError("Object identities, unrelated fields or audio changed")
    for key, row in before[1].items():
        dst = after[1][key]
        changed = (row["sha256"], row["format"]) != (dst["sha256"], dst["format"])
        if changed:
            expected = astc_bytes(row["width"], row["height"], (4, 4), 1)
            if (row["reason"] != "eligible" or dst["format"] != "ASTC_RGBA_4x4" or
                    dst["bytes"] != expected or dst["complete_size"] != expected):
                raise ValueError(f"Unexpected conversion: {key}")
            if row["quality"] != "unchecked" and row["candidate_sha256"] != dst["sha256"]:
                raise ValueError(f"Pixels differ from quality-checked result: {key}")
        elif row["complete_size"] != dst["complete_size"]:
            raise ValueError(f"Unexpected image size change: {key}")
        yield dict(row, status="converted" if changed else row["reason"],
                   output_format=dst["format"], output_bytes=dst["bytes"], output_sha256=dst["sha256"])


def audit(romfs, overlay=None, screen=False):
    sys.path.insert(0, str(ROOT / "tools"))
    base = {p: romfs / p for p in catalog_inputs(romfs)}
    bundles = {p for p in base if REL in p.parents and p.suffix != ".manifest"}
    loose = {p for p in base if p.suffix == ".assets" or
             p.name in ("unity default resources", "unity_builtin_extra", "globalgamemanagers")
             or re.fullmatch(r"level\d+", p.name)}
    effective = base.copy()
    compact_pools = False
    if overlay:
        allowed = bundles | {Path("Data") / (name + suffix)
                             for name in CATALOG_LOOSE for suffix in ("", ".resS")}
        changes = set(file_set(overlay))
        if PLAYER_SETTINGS in changes:
            # Check the complete file separately. The generic texture comparison
            # must still reject every other non-texture change.
            if sha256((overlay / PLAYER_SETTINGS).read_bytes()).hexdigest() != COMPACT_POOLS_DIGEST:
                raise ValueError("Unexpected PlayerSettings overlay")
            changes.remove(PLAYER_SETTINGS)
            compact_pools = True
        if not changes or changes - allowed:
            raise ValueError("Unexpected overlay file set")
        for name in CATALOG_LOOSE:
            file = Path("Data") / name
            if (file in changes) != (file.with_suffix(".assets.resS") in changes):
                raise ValueError(f"Unpaired loose stream: {file}")
        effective.update({p: overlay / p for p in changes})

    refs, sidecars, counts, types = References(), {}, {}, Counter()
    textures, audio, manifest = [], [], None
    cache = {} if screen else None
    # Read bundle type trees before processing the stripped loose scenes.
    for rel in sorted(bundles) + sorted(loose):
        if rel in bundles:
            text = base[rel.with_suffix(".manifest")].read_text()
            sidecars[rel.relative_to(REL).as_posix()] = text
            crc = int(re.search(r"^CRC: (\d+)$", text, re.M)[1])
            if zlib.crc32(unpack(base[rel].read_bytes())[1]) != crc:
                raise ValueError(f"Original CRC failed: {rel}")
        src = inspect(rel, base, refs, cache)
        dst = src if base[rel] == effective[rel] else inspect(rel, effective)
        if src[3] is not None:
            manifest = src[3]
        try:
            textures.extend(compare(src, dst))
        except ValueError as error:
            raise ValueError(f"{rel}: {error}") from error
        audio.extend(src[2].values())
        counts[str(rel)] = Counter(k[2] for k in src[0])
        types.update(counts[str(rel)])
    graph = bundle_graph(manifest, sidecars)
    references = refs.report()
    partial = references.pop("partial_objects")
    summary = dict(files=len(base), bundles=len(bundles), loose=len(loose),
                   rooms=sum(n.startswith("room/") for n in graph), objects=sum(types.values()),
                   types=types, status=Counter(t["status"] for t in textures),
                   texture_bytes=sum(t["bytes"] for t in textures),
                   output_texture_bytes=sum(t["output_bytes"] for t in textures),
                   compact_nvn_pools=compact_pools, references=references)
    return dict(summary=summary, containers=counts, dependencies=graph, textures=textures, audio=audio,
                partial_scripts=partial)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("romfs", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--overlay", type=Path)
    parser.add_argument("--screen", action="store_true",
                        help="Trial encode all eligible and small images and verify converted pixels")
    args = parser.parse_args()
    roots = [args.romfs] + ([args.overlay] if args.overlay else [])
    if (args.output.exists() or args.output.is_symlink() or
            any(p.resolve() in args.output.resolve().parents for p in roots)):
        parser.error("Choose a new report directory outside the inputs")
    result = audit(args.romfs, args.overlay, args.screen)
    with tempfile.TemporaryDirectory(dir=args.output.parent) as temp:
        dest = Path(temp) / "reports"
        dest.mkdir()
        (dest / "audit.json").write_text(json.dumps(result, indent=2, ensure_ascii=False))
        for name in ("textures", "audio", "partial_scripts"):
            if not result[name]:
                continue
            with (dest / (name + ".csv")).open("w", newline="", encoding="utf-8-sig") as out:
                writer = csv.DictWriter(out, fieldnames=result[name][0].keys())
                writer.writeheader()
                writer.writerows(result[name])
        dest.rename(args.output)
    print(result["summary"]["status"])


if __name__ == "__main__":
    main()
