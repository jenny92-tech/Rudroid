"""Prepare an opt-in, separate RomFS overlay for Soul Knight NS 1.2.0 on Vulkan ASTC."""
import argparse
from copy import copy
from hashlib import sha256
import lzma
from pathlib import Path
import struct
import sys
import tempfile
from types import SimpleNamespace

ROOT = Path(__file__).resolve().parents[6]
REL = Path("Data/StreamingAssets/AssetBundles")
HEADER = b"UnityFS\0\0\0\0\x065.x.x\x002018.4.12f1\0"
# Exact inputs only. Directory layout, serialized object offsets and streaming
# conventions are build specific. Never infer compatibility from a bundle name.
SOURCES = {
    "common": "ca7416d65ff3776fe114b0be299f5ab2882971ff2feffe2ffbc32b910aee670c",
    "hall": "8a6d1355575ac027f83a6d14f20081b30f28bf42d9fdc775b034348aa31ff815",
    "level-common": "7cbd6367f6554d3d3b94cb58ac634e55988072d466c3f89de769fd201ddc4e94",
    "level-objects": "40fc706d62079e3f9e3d841ebdeb3e0a1b73076aad1240cf32416f0955620395",
    "loading": "562c773d96f0895df0dcf9188bd33137aaf0ad5fb0ac12711007831cef522de8",
    "scene_game": "b77c0a122058f198758591b100525d2a87d41260f3941e1c3838298ae45a4937",
    "scene_tutorial": "4dc645fbe349ce34fd94b859239137bc7bd861b455e546be80181c35d8cfa754",
    "statements": "c15ad3c6ca7c67bce89c65790f2a65d753f512a0a17e69a40ea3e2b292a94147",
}


def unpack(raw):
    import lz4.block
    size, stored, length, flags = struct.unpack_from(">QIII", raw, len(HEADER))
    if not raw.startswith(HEADER) or size != len(raw) or flags != 0x43:
        raise ValueError("Unexpected UnityFS header")
    start = len(HEADER) + 20
    table = lz4.block.decompress(raw[start:start+stored], uncompressed_size=length)
    count, expanded, physical, codec = struct.unpack_from(">IIIH", table, 16)
    data = raw[start+stored:]
    if count != 1 or physical != len(data) or codec not in (64, 65):
        raise ValueError("Expected a single raw or LZMA block")
    if codec == 65:
        if data[:5] != bytes.fromhex("5d00000800"):
            raise ValueError("Unexpected LZMA properties")
        filters = [dict(id=lzma.FILTER_LZMA1, dict_size=524288, lc=3, lp=0, pb=2)]
        data = lzma.LZMADecompressor(format=lzma.FORMAT_RAW, filters=filters).decompress(
            data[5:], max_length=expanded+1)
    if len(data) != expanded:
        raise ValueError("Wrong payload length")
    return bytearray(table), data


def pack_raw(table, data):
    import lz4.block
    struct.pack_into(">IIH", table, 20, len(data), len(data), 64)
    meta = lz4.block.compress(bytes(table), mode="high_compression", compression=9, store_size=False)
    size = len(HEADER) + 20 + len(meta) + len(data)
    return HEADER + struct.pack(">QIII", size, len(meta), len(table), 0x43) + meta + data


def font_keys(env):
    from unity_astc.astc_retier import collect_font_textures
    # SerializedFile.files is keyed by integer path ID, unlike UnityFS.files.
    # Expose only the objects for a loose file to the font reference walker.
    return collect_font_textures(env if getattr(env.file, "signature", None) == "UnityFS"
                                 else SimpleNamespace(objects=env.objects))


def catalog_reason(t, key, fonts):
    """Shared with the offline audit. Only for the fingerprinted ASTC/BC-fallback profile."""
    from UnityPy.enums import TextureFormat as TF
    from unity_astc.texture_policy import keep_reason
    if not t.image_data and not t.m_StreamData.size:
        return "no-pixels"
    reason = keep_reason(t, key, fonts)
    if reason:
        return reason
    if t.m_MipCount != 1:
        return "mip-chain"
    if t.m_TextureFormat not in (TF.RGBA32, TF.RGB24, TF.DXT1, TF.DXT5, TF.DXT1Crunched):
        return "other-format"
    if t.m_Width*t.m_Height < 256*256:
        return "small"
    return None


def atlas(texture, key, cache, fonts=None):
    from UnityPy.enums import TextureFormat as TF
    from unity_astc.texture_policy import keep_reason
    t = texture
    if fonts is not None:
        if catalog_reason(t, key, fonts):
            return None
    elif (t.m_TextureFormat != TF.RGBA32 or t.m_MipCount != 1 or
          not t.m_Name.startswith("SpriteAtlasTexture-") or
          t.m_Width*t.m_Height < 512*512 or keep_reason(t, key, set())):
        return None
    pixels = encode_checked(t, cache)
    if not pixels:
        raise ValueError(f"Atlas did not pass quality checks: {key}")
    return pixels


def encode_checked(t, cache):
    from UnityPy.enums import TextureFormat as TF
    from unity_astc.texture_policy import image_passes
    # Share encoding work, not guest objects. Their owners unload independently.
    identity = (t.m_Width, t.m_Height, int(t.m_TextureFormat), sha256(t.get_image_data()).digest())
    if identity not in cache:
        ref = t.image.convert("RGBA")
        candidate = copy(t)
        candidate.m_StreamData = copy(t.m_StreamData)
        candidate.set_image(ref, target_format=TF.ASTC_RGBA_4x4, mipmap_count=1)
        passed = image_passes(ref, candidate.image.convert("RGBA"))
        cache[identity] = candidate.image_data if passed else None
    return cache[identity]


def rebuild_inline(original, base, objects, chunks):
    # Inline scene atlases shrink the serialized file itself. Patch the v17
    # object table, preserving path IDs, 8-byte alignment and unrelated objects.
    metadata = original[:base]
    asset = bytearray(metadata)
    for o in sorted(objects, key=lambda obj: obj.byte_start):
        asset.extend(bytes(-len(asset) % 8))
        key = struct.pack("<qII", o.path_id, o.byte_start-base, o.byte_size)
        if metadata.count(key) != 1:
            raise ValueError("Ambiguous object record")
        chunk = chunks.get(o.path_id)
        if chunk is None:
            chunk = original[o.byte_start:o.byte_start+o.byte_size]
        struct.pack_into("<II", asset, metadata.index(key)+8, len(asset)-base, len(chunk))
        asset.extend(chunk)
    struct.pack_into(">I", asset, 4, len(asset))
    original[:] = asset


def convert(path, table, data, cache, catalog=False):
    import UnityPy
    nodes = []
    pos = 34
    for _ in range(struct.unpack_from(">I", table, 30)[0]):
        start, length = struct.unpack_from(">QQ", table, pos)
        end = table.index(0, pos+20)
        nodes.append((pos, table[pos+20:end].decode(), bytearray(data[start:start+length])))
        pos = end+1
    env = UnityPy.load(str(path))
    by_owner = {}
    for obj in env.objects:
        by_owner.setdefault(obj.assets_file.name, []).append(obj)
    fonts = font_keys(env) if catalog else None
    expected = {}
    # A scene pack can contain several independent .sharedAssets nodes with
    # identical path IDs. Never use a bundle-wide path-ID index.
    for _, name, original in nodes:
        objects = by_owner.get(name, [])
        if any(o.type.name == "Texture2D" for o in objects):
            convert_node(objects, original, nodes, cache, fonts, expected)
    payload = bytearray()
    for pos, _, node in nodes:
        struct.pack_into(">QQ", table, pos, len(payload), len(node))
        payload.extend(node)
    return payload, expected


def convert_node(objects, original, nodes, cache, fonts, expected):
    from UnityPy.enums import TextureFormat as TF
    name = objects[0].assets_file.name
    header = objects[0].assets_file.header
    if header.version != 17 or header.endian != "<":
        raise ValueError("Expected little-endian serialized file v17")
    base = header.data_offset
    chunks, streamed = {}, []
    for o in objects:
        if o.type.name != "Texture2D":
            continue
        t = o.read()
        key = (name, o.path_id)
        block = atlas(t, key, cache, fonts)
        if block:
            expected[key] = block
            t.m_TextureFormat = TF.ASTC_RGBA_4x4
            t.m_CompleteImageSize = len(block)
        if t.m_StreamData.size:
            if not t.m_StreamData.path.endswith(nodes[1][1]) or not nodes[1][1].endswith(".resS"):
                raise ValueError("Unexpected stream")
            streamed.append((t.m_StreamData.offset, o, t, block))
        elif block:
            t.image_data = block
            chunks[o.path_id] = o.save_typetree(t)

    # Remove stale RGBA spans. Keep audio and other nodes byte-for-byte intact.
    if streamed:
        if chunks:
            raise ValueError("Mixed inline and streamed conversions")
        compact = bytearray()
        source = nodes[1][2]
        cursor = 0
        for offset, o, t, block in sorted(streamed, key=lambda item: item[0]):
            # The two Crunch images in draw have two bytes of zero padding
            # each. Never discard arbitrary gaps or infer unknown stream owners.
            if offset != cursor + (-cursor % 4) or any(source[cursor:offset]):
                raise ValueError("Non-contiguous input texture stream")
            cursor = offset + t.m_StreamData.size
            pixels = block or source[offset:cursor]
            t.m_StreamData.offset = len(compact)
            t.m_StreamData.size = len(pixels)
            compact.extend(pixels)
            compact.extend(bytes(-len(compact) % 4))
            # Only fixed-width fields change for external pixels. Keep all
            # object offsets and non-texture bytes in place.
            chunk = o.save_typetree(t)
            if len(chunk) != o.byte_size:
                raise ValueError("Unexpected streaming object size")
            original[o.byte_start:o.byte_start+o.byte_size] = chunk
        if cursor + (-cursor % 4) != len(source) or any(source[cursor:]):
            raise ValueError("Unaccounted stream tail")
        source[:] = compact
    elif chunks:
        rebuild_inline(original, base, objects, chunks)


TUTORIAL = {"common": 11, "scene_tutorial": 3}
DUNGEON = {**TUTORIAL, "hall": 5, "scene_game": 3, "level-common": 5, "level-objects": 6,
           "loading": 2, "statements": 3, "res/charactor_common": 2}
LOOSE = {"resources.assets": 8, "sharedassets0.assets": 2,
         "sharedassets1.assets": 1, "sharedassets2.assets": 1}
DUNGEON_DIGEST = "071ca815f576f428fc5effce86705cc5346308ee29e329da90d61283101f3f81"
CATALOG_DIGEST = "f8e65a9ee1ed86d1f5fd5a6020fd7a2c489e9f5512965e19a6db2ff29da33c06"
CATALOG = {
    "celler": 5, "common": 35, "defence": 7, "draw": 3, "hall": 7, "level-1": 1,
    "level-common": 6, "level-objects": 16, "loading": 2, "multi_room": 10, "race": 1,
    "res/charactor_common": 2, "res/floor": 1, "sandbox": 5, "scene_game": 7,
    "scene_plot_defence": 1, "scene_splash": 2, "scene_tutorial": 7, "statements": 8,
    "test": 8, "toturial_advance": 9, "tutorial": 2,
}
CATALOG_LOOSE = {"resources.assets": 16, "sharedassets0.assets": 3, "sharedassets1.assets": 1,
                 "sharedassets2.assets": 5, "sharedassets3.assets": 9, "sharedassets4.assets": 2}
PLAYER_SETTINGS = Path("Data/globalgamemanagers")
# Whole file from the isolated RG VITA Pro trial. A writer may only change
# these three granularity fields, even if it knows other PlayerSettings fields.
COMPACT_POOLS_DIGEST = "9a63600697c3429891e9745cd85ad615ee730c1d350001bbe1632c1db0d8e1c6"


def compact_nvn_pools(source):
    """Only after catalog_inputs verified this build, never edit the source."""
    import UnityPy

    raw = source.read_bytes()
    env = UnityPy.load(str(source))
    settings, = [obj for obj in env.objects if obj.type.name == "PlayerSettings"]
    tree = settings.read_typetree()
    fields = ("switchNVNShaderPoolsGranularity", "switchNVNDefaultPoolsGranularity",
              "switchNVNOtherPoolsGranularity")
    if tuple(tree[field] for field in fields) != (32 << 20, 16 << 20, 16 << 20):
        raise ValueError("Unexpected NVN pool granularity")
    tree.update(zip(fields, (8 << 20, 4 << 20, 4 << 20)))
    start, size = settings.byte_start, settings.byte_size
    block = settings.save_typetree(tree)
    result = raw[:start] + block + raw[start + size:]
    if len(block) != size or sha256(result).hexdigest() != COMPACT_POOLS_DIGEST:
        raise ValueError("Unexpected PlayerSettings serialization")
    return result


def file_set(root):
    if root.is_symlink() or not root.is_dir():
        raise ValueError("Expected a regular input directory")
    files = []
    for path in root.rglob("*"):
        if path.is_symlink() or not (path.is_file() or path.is_dir()):
            raise ValueError(f"Linked or special input: {path}")
        if path.is_file():
            files.append(path.relative_to(root))
    return sorted(files, key=Path.as_posix)


def catalog_inputs(romfs):
    paths = file_set(romfs)
    digest = sha256()
    for rel in paths:
        value = sha256((romfs / rel).read_bytes()).hexdigest()
        digest.update(f"{value}  {rel.as_posix()}\n".encode())
    if digest.hexdigest() != CATALOG_DIGEST:
        raise ValueError("Unsupported full RomFS source set")
    return paths


def dungeon_inputs(romfs):
    # Check the complete set before decoding any private file. Include nested
    # room bundles, not the .manifest sidecars the game reads separately.
    names = []
    for path in (romfs / REL).rglob("*"):
        if path.is_symlink():
            raise ValueError("Linked bundle")
        if path.is_file() and not path.name.endswith(".manifest"):
            names.append(path.relative_to(romfs / REL).as_posix())
    paths = [REL / name for name in names]
    for name in LOOSE:
        paths.extend([Path("Data") / name, Path("Data") / (name + ".resS")])
    digest = sha256()
    for rel in sorted(paths):
        source = romfs / rel
        if source.is_symlink() or not source.is_file():
            raise ValueError(f"Missing or linked source: {rel}")
        digest.update(f"{sha256(source.read_bytes()).hexdigest()}  {rel.as_posix()}\n".encode())
    if digest.hexdigest() != DUNGEON_DIGEST:
        raise ValueError("Unsupported dungeon source set")
    return sorted(names)


def verify_atlases(result, expected, count):
    import UnityPy
    if len(expected) != count:
        raise ValueError(f"Unexpected atlas selection: {result.name}")
    from UnityPy.enums import TextureFormat as TF
    found = {}
    for obj in UnityPy.load(str(result)).objects:
        key = (obj.assets_file.name, obj.path_id)
        if obj.type.name == "Texture2D" and key in expected:
            t = obj.read()
            if t.m_TextureFormat != TF.ASTC_RGBA_4x4 or t.m_CompleteImageSize != len(expected[key]):
                raise ValueError(f"Atlas metadata mismatch: {key}")
            found[key] = t.get_image_data()
    if found != expected:
        raise ValueError(f"Atlas verification failed: {result.name}")


def convert_loose(source, dest, count, cache, catalog=False):
    import UnityPy
    from UnityPy.enums import TextureFormat as TF
    # Re-entering the lobby reads these streams again after the tutorial has
    # released its copy. Keep offsets stable for sibling assets and clear gaps.
    stream_path = source.with_suffix(".assets.resS")
    stream = bytearray(stream_path.read_bytes())
    asset = bytearray(source.read_bytes())
    expected = {}
    env = UnityPy.load(str(source))
    fonts = font_keys(env) if catalog else None
    for obj in env.objects:
        if obj.type.name != "Texture2D":
            continue
        texture = obj.read()
        key = (obj.assets_file.name, obj.path_id)
        block = atlas(texture, key, cache, fonts)
        if not block:
            continue
        sd = texture.m_StreamData
        end = sd.offset + sd.size
        if (sd.path != stream_path.name or texture.image_data or
                end > len(stream) or stream[sd.offset:end] != texture.get_image_data()):
            raise ValueError("Unexpected or overlapping texture stream")
        if len(block) > sd.size:
            # DXT1 is smaller on disk, but expands to RGBA8 on this device.
            # Append ASTC instead of moving a stream referenced by a sibling.
            stream[sd.offset:end] = bytes(sd.size)
            stream.extend(bytes(-len(stream) % 16))
            sd.offset = len(stream)
            stream.extend(block)
        else:
            stream[sd.offset:end] = block.ljust(sd.size, bytes(1))
        sd.size = texture.m_CompleteImageSize = len(block)
        texture.m_TextureFormat = TF.ASTC_RGBA_4x4
        updated = obj.save_typetree(texture)
        if len(updated) != obj.byte_size:
            raise ValueError("Unexpected object layout")
        asset[obj.byte_start:obj.byte_start+obj.byte_size] = updated
        expected[key] = block
    (dest / stream_path.name).write_bytes(stream)
    result = dest / source.name
    result.write_bytes(asset)
    verify_atlases(result, expected, count)


def prepare(romfs, output, dungeon=False, catalog=False, compact_pools=False):
    if str(ROOT / "tools") not in sys.path:
        sys.path.insert(0, str(ROOT / "tools"))
    if output.exists() or output.is_symlink() or romfs.resolve() in output.resolve().parents:
        raise ValueError("Use a new output directory outside RomFS")
    if compact_pools and not catalog:
        raise ValueError("--compact-pools requires --catalog")
    if catalog:
        paths = catalog_inputs(romfs)
        names = [p.relative_to(REL).as_posix() for p in paths
                 if REL in p.parents and p.suffix != ".manifest"]
        counts, loose = CATALOG, CATALOG_LOOSE
    elif dungeon:
        names, counts = dungeon_inputs(romfs), DUNGEON
        loose = LOOSE
    else:
        names, counts = list(SOURCES), TUTORIAL
        loose = {}
        for name, digest in SOURCES.items():
            if sha256((romfs / REL / name).read_bytes()).hexdigest() != digest:
                raise ValueError(f"Unsupported source: {name}")
    cache = {}
    with tempfile.TemporaryDirectory(dir=output.parent) as tmp:
        if compact_pools:
            settings = Path(tmp) / "overlay" / PLAYER_SETTINGS
            settings.parent.mkdir(parents=True)
            settings.write_bytes(compact_nvn_pools(romfs / PLAYER_SETTINGS))
        dest = Path(tmp) / "overlay" / REL
        for name in names:
            path = romfs / REL / name
            table, data = unpack(path.read_bytes())
            expected = {}
            if name in counts:
                data, expected = convert(path, table, data, cache, catalog)
            result = dest / name
            result.parent.mkdir(parents=True, exist_ok=True)
            result.write_bytes(pack_raw(table, data))
            if unpack(result.read_bytes()) != (table, data):
                raise ValueError(f"Round-trip failed: {name}")
            if name in counts:
                verify_atlases(result, expected, counts[name])
            print(name, len(expected), result.stat().st_size, flush=True)
        for name, count in loose.items():
            convert_loose(romfs / "Data" / name, Path(tmp) / "overlay/Data", count, cache, catalog)
        (Path(tmp) / "overlay").rename(output)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("romfs", type=Path)
    parser.add_argument("output", type=Path)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--dungeon", action="store_true",
                        help="Expand all 132 bundles and convert the tested dungeon and lobby atlases")
    mode.add_argument("--catalog", action="store_true",
                      help="Experimental full scan profile for native ASTC without BC support")
    parser.add_argument("--compact-pools", action="store_true",
                        help="With --catalog, test smaller Unity NVN allocation pools on RG VITA Pro")
    args = parser.parse_args()
    prepare(args.romfs, args.output, args.dungeon, args.catalog, args.compact_pools)
