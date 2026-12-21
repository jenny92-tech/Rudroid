"""Synthetic UnityFS fixtures. Original game files are never needed."""
from pathlib import Path
import hashlib
import importlib.util
import struct
import sys
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import prepare_atlas_overlay as overlay


@unittest.skipUnless(importlib.util.find_spec("lz4"), "requires lz4")
class OverlayTests(unittest.TestCase):
    def fixture(self):
        body = bytes(range(251)) * 4
        table = bytearray(16) + struct.pack(">IIIHIQQI", 1, 0, 0, 0, 1, 0, len(body), 4) + b"node\0"
        return body, overlay.pack_raw(table, body)

    def test_one_block_and_directory(self):
        body, raw = self.fixture()
        table, decoded = overlay.unpack(raw)
        self.assertEqual(body, decoded)
        self.assertEqual(struct.unpack_from(">IIIH", table, 16), (1, len(body), len(body), 64))
        self.assertEqual(table[34:], struct.pack(">QQI", 0, len(body), 4) + b"node\0")
        with self.assertRaises(ValueError):
            overlay.unpack(raw[:-1])

    def test_wrong_revision_does_not_publish(self):
        _, raw = self.fixture()
        with tempfile.TemporaryDirectory() as tmp, patch.dict(sys.modules, {"UnityPy": object()}):
            source, output = Path(tmp)/"input", Path(tmp)/"output"
            folder = source/overlay.REL
            folder.mkdir(parents=True)
            (folder/"hall").write_bytes(raw)
            with patch.object(overlay, "SOURCES", {"hall": "0"*64}):
                with self.assertRaisesRegex(ValueError, "Unsupported source"):
                    overlay.prepare(source, output)
            self.assertFalse(output.exists())
            with patch.object(overlay, "SOURCES", {"hall": hashlib.sha256(raw).hexdigest()}):
                with self.assertRaises(ValueError):
                    overlay.prepare(source, source/"child")
                overlay.prepare(source, output)
                self.assertEqual((output/overlay.REL/"hall").read_bytes(), raw)
                with self.assertRaises(ValueError):
                    overlay.prepare(source, output)
            self.assertEqual((folder/"hall").read_bytes(), raw)


class SceneTests(unittest.TestCase):
    def test_shrink_inline_updates_alignment_and_preserves_next_object(self):
        header = bytearray(64)
        struct.pack_into("<qII", header, 16, 6, 0, 24)
        struct.pack_into("<qII", header, 36, 10, 24, 4)
        objects = [SimpleNamespace(path_id=6, byte_start=64, byte_size=24),
                   SimpleNamespace(path_id=10, byte_start=88, byte_size=4)]
        asset = header + bytes(24) + b"tail"
        overlay.rebuild_inline(asset, 64, objects, {6: b"abcde"})
        self.assertEqual(asset[64:], b"abcde\0\0\0tail")
        self.assertEqual(struct.unpack_from(">I", asset, 4)[0], len(asset))
        self.assertEqual(struct.unpack_from("<qII", asset, 16), (6, 0, 5))
        self.assertEqual(struct.unpack_from("<qII", asset, 36), (10, 8, 4))

    def test_ambiguous_record_rejected_before_mutation(self):
        row = struct.pack("<qII", 9, 0, 8)
        original = row*2 + bytes(8)
        asset = bytearray(original)
        obj = SimpleNamespace(path_id=9, byte_start=32, byte_size=8)
        with self.assertRaisesRegex(ValueError, "Ambiguous"):
            overlay.rebuild_inline(asset, 32, [obj], {9: b"short"})
        self.assertEqual(asset, original)


class PoolSettingsTests(unittest.TestCase):
    def test_pool_fields_and_entire_file_are_pinned(self):
        names = ["switchNVN" + name + "PoolsGranularity" for name in ("Shader", "Default", "Other")]
        tree = dict(zip(names, (32 << 20, 16 << 20, 16 << 20)), unrelated=7)

        def encode(values):
            return struct.pack("<IIII", *(values[key] for key in names), values["unrelated"])

        settings = SimpleNamespace(type=SimpleNamespace(name="PlayerSettings"), byte_start=4, byte_size=16,
                                   read_typetree=tree.copy, save_typetree=encode)
        unity = SimpleNamespace(load=lambda _: SimpleNamespace(objects=[settings]))
        original = b"head" + encode(tree) + b"tail"
        expected = b"head" + struct.pack("<IIII", 8 << 20, 4 << 20, 4 << 20, 7) + b"tail"
        with tempfile.TemporaryDirectory() as tmp, patch.dict(sys.modules, {"UnityPy": unity}), \
                patch.object(overlay, "COMPACT_POOLS_DIGEST", hashlib.sha256(expected).hexdigest()):
            source = Path(tmp) / "settings"
            source.write_bytes(original)
            self.assertEqual(overlay.compact_nvn_pools(source), expected)
            self.assertEqual(source.read_bytes(), original)
            tree["unrelated"] = 8
            with self.assertRaisesRegex(ValueError, "serialization"):
                overlay.compact_nvn_pools(source)
            tree[names[0]] = 0
            with self.assertRaisesRegex(ValueError, "granularity"):
                overlay.compact_nvn_pools(source)

    def test_pool_changes_require_verified_catalog(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            with self.assertRaisesRegex(ValueError, "requires --catalog"):
                overlay.prepare(root / "source", root / "out", compact_pools=True)
            self.assertFalse((root / "out").exists())


class DungeonTests(unittest.TestCase):
    def test_fingerprint_covers_nested_rooms_and_loose_streams_only(self):
        with tempfile.TemporaryDirectory() as tmp, patch.object(overlay, "LOOSE", {"scene.assets": 1}):
            root = Path(tmp)
            (root/overlay.REL/"room").mkdir(parents=True)
            paths = [overlay.REL/"room/r1", overlay.REL/"common",
                     Path("Data/scene.assets"), Path("Data/scene.assets.resS")]
            for rel in paths:
                (root/rel).write_bytes(rel.name.encode())
            digest = hashlib.sha256()
            for rel in sorted(paths):
                value = hashlib.sha256((root/rel).read_bytes()).hexdigest()
                digest.update(f"{value}  {rel.as_posix()}\n".encode())
            with patch.object(overlay, "DUNGEON_DIGEST", digest.hexdigest()):
                (root/overlay.REL/"room/r1.manifest").write_bytes(b"ignored")
                self.assertEqual(overlay.dungeon_inputs(root), ["common", "room/r1"])
                for rel in paths:
                    original = (root/rel).read_bytes()
                    (root/rel).write_bytes(b"other")
                    with self.assertRaisesRegex(ValueError, "Unsupported dungeon"):
                        overlay.dungeon_inputs(root)
                    (root/rel).write_bytes(original)
                (root/paths[-1]).unlink()
                with self.assertRaisesRegex(ValueError, "Missing or linked"):
                    overlay.dungeon_inputs(root)

    def test_wrong_count_fails_before_publishing(self):
        with tempfile.TemporaryDirectory() as tmp, patch.dict(sys.modules, {"UnityPy": object()}):
            with self.assertRaisesRegex(ValueError, "Unexpected atlas selection"):
                overlay.verify_atlases(Path(tmp)/"edited", {}, 1)
