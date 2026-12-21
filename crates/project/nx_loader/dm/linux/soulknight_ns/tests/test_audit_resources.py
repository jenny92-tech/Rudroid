"""Synthetic coverage for the offline audit. No RomFS or hardware required."""
from hashlib import sha256
import importlib.util
from pathlib import Path
import sys
import tempfile
from types import SimpleNamespace as NS
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import audit_resources as audit
import prepare_atlas_overlay as overlay


class AuditTests(unittest.TestCase):
    def test_modified_player_settings_are_rejected_before_inspection(self):
        with tempfile.TemporaryDirectory() as temp, patch.object(audit, "catalog_inputs", return_value=[]):
            root = Path(temp)
            settings = root / "overlay" / audit.PLAYER_SETTINGS
            settings.parent.mkdir(parents=True)
            settings.write_bytes(b"unverified")
            with self.assertRaisesRegex(ValueError, "Unexpected PlayerSettings"):
                audit.audit(root / "base", root / "overlay")

    def test_complete_set_includes_sidecars_and_rejects_links(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            metadata = root / "index.manifest"
            metadata.write_bytes(b"test")
            row = f"{sha256(b'test').hexdigest()}  index.manifest\n"
            with patch.object(overlay, "CATALOG_DIGEST", sha256(row.encode()).hexdigest()):
                self.assertEqual(overlay.catalog_inputs(root), [Path("index.manifest")])
                metadata.write_bytes(b"bad")
                with self.assertRaisesRegex(ValueError, "Unsupported"):
                    overlay.catalog_inputs(root)
                (root / "link").symlink_to(metadata)
                with self.assertRaisesRegex(ValueError, "Linked"):
                    overlay.catalog_inputs(root)

    def test_manifest_does_not_assume_acyclic_or_rely_on_scene_header(self):
        obj = NS(AssetBundleNames=[(0, "a"), (2, "b")],
                 AssetBundleInfos=[(0, NS(AssetBundleDependencies=[2])),
                                   (2, NS(AssetBundleDependencies=[0]))])
        sidecars = {"AssetBundles": "      Name: a\n        Dependency_0: b\n"
                                   "      Name: b\n        Dependency_0: a\n",
                    "a": "header\nDependencies:\n- root/AssetBundles/b",
                    "b": "header\nDependencies:\n- root/AssetBundles/a"}
        self.assertEqual(audit.bundle_graph(obj, sidecars), {"a": ["b"], "b": ["a"]})
        sidecars["b"] = "header\nDependencies: []"
        with self.assertRaisesRegex(ValueError, "Dependency mismatch"):
            audit.bundle_graph(obj, sidecars)

    def test_stream_validation_and_nested_pointers(self):
        self.assertEqual(audit.read_span(b"abcd", 1, 3, "stream"), b"bcd")
        for start, size in ((-1, 1), (0, 0), (2, 3)):
            with self.assertRaises(ValueError):
                audit.read_span(b"abcd", start, size, "stream")
        value = {"pairs": [("entry", {"m_FileID": 2, "m_PathID": -12}),
                           ("null", {"m_FileID": 0, "m_PathID": 0})], "untyped": 12}
        self.assertEqual(list(audit.pointers(value)), [(2, -12)])

    def test_path_ids_are_local_and_unresolved_references_are_visible(self):
        refs = audit.References()

        def obj(name, link):
            return NS(assets_file=NS(name=name, externals=[NS(path="archive:/x/B")]),
                      path_id=1, type=NS(name="MonoBehaviour"),
                      read_typetree=lambda: {"m_FileID": 1, "m_PathID": link})
        refs.collect("first", obj("A", 1))
        refs.collect("second", obj("B", 7))
        result = refs.report()
        self.assertEqual(result["non_null"], 2)
        self.assertEqual([r["path_id"] for r in result["unresolved"]], [7])
        with self.assertRaises(ValueError):
            refs.collect("third", obj("B", 7))

    def test_stripped_script_requires_both_identity_and_layout_hash(self):
        refs = audit.References()
        template = object()
        parent = NS(name="scripts", externals=[])
        script = {"m_Script": {"m_FileID": 0, "m_PathID": 1}}

        def stripped(nodes=None, check_read=True):
            if nodes is template:
                self.assertTrue(check_read)
                return dict(script, image={"m_FileID": 0, "m_PathID": 99})
            if check_read:
                raise ValueError("Expected to read 44 bytes, but only read 32 bytes")
            return script

        for pid, code, layout in ((1, "a", "b"), (2, "a", "b"), (3, "c", "b"), (4, "a", "d")):
            identity = NS(script_id=code, old_type_hash=layout, node=template if pid == 1 else None)
            obj = NS(type=NS(name="MonoBehaviour"), serialized_type=identity, path_id=pid,
                     assets_file=parent, read_typetree=(lambda: script) if pid == 1 else stripped)
            refs.collect("game", obj)
        report = refs.report()
        self.assertEqual(report["recovered_scripts"], 1)
        self.assertEqual([r["id"] for r in report["partial_objects"]], [3, 4])
        self.assertEqual([r["path_id"] for r in report["unresolved"]], [99])


@unittest.skipUnless(importlib.util.find_spec("UnityPy"), "requires UnityPy")
class ProfileTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        sys.path.insert(0, str(overlay.ROOT / "tools"))

    def test_requires_ordinary_color_pixels_and_protects_fonts(self):
        from UnityPy.enums import TextureFormat as TF
        t = NS(image_data=b"data", m_MipCount=1, m_TextureFormat=TF.DXT1Crunched,
               m_IsReadable=False, m_Name="menu", m_Width=512, m_Height=128)
        key = ("test", 2)
        self.assertIsNone(overlay.catalog_reason(t, key, set()))
        self.assertEqual(overlay.catalog_reason(t, key, {key}), "font-or-data-texture")
        t.m_Name = "promo_mask"
        self.assertEqual(overlay.catalog_reason(t, key, set()), "font-or-data-texture")
        t.m_IsReadable = True
        self.assertEqual(overlay.catalog_reason(t, key, set()), "cpu-readable-or-unknown")
        t.m_IsReadable, t.m_Name, t.m_Width = False, "menu", 511
        self.assertEqual(overlay.catalog_reason(t, key, set()), "small")
        t.m_MipCount = 2
        self.assertEqual(overlay.catalog_reason(t, key, set()), "mip-chain")

    def test_byte_count_and_non_texture_changes_are_checked(self):
        key = ("a", 1, "Texture2D")
        src = dict(sha256="old", format="RGBA32", width=512, height=128, reason="eligible",
                   quality="pass", candidate_sha256="new")
        dst = dict(sha256="new", format="ASTC_RGBA_4x4", bytes=65536, complete_size=65536)
        before = ({key: "attrs"}, {key: src}, {})
        after = ({key: "attrs"}, {key: dst}, {})
        self.assertEqual(next(audit.compare(before, after))["status"], "converted")
        dst["sha256"] = "corrupt"
        with self.assertRaisesRegex(ValueError, "Pixels differ"):
            list(audit.compare(before, after))
        dst["bytes"] -= 1
        with self.assertRaisesRegex(ValueError, "Unexpected conversion"):
            list(audit.compare(before, after))
        after[0]["other"] = "added"
        with self.assertRaisesRegex(ValueError, "Object identities"):
            list(audit.compare(before, after))

    def test_padding_accepts_only_zeroes_to_4_byte_boundary(self):
        def convert(padding):
            sd = NS(path="archive:/owner/data.resS", size=6, offset=0)
            texture = NS(m_StreamData=sd)
            obj = NS(assets_file=NS(name="owner", header=NS(version=17, endian="<", data_offset=0)),
                     type=NS(name="Texture2D"), read=lambda: texture, path_id=1,
                     byte_start=0, byte_size=1, save_typetree=lambda t: b"x")
            pixels = bytearray(b"abcdef" + padding)
            with patch.object(overlay, "atlas", return_value=None):
                overlay.convert_node([obj], bytearray(1), [None, (0, "data.resS", pixels)], {}, set(), {})
            return pixels
        self.assertEqual(convert(bytes(2)), b"abcdef\0\0")
        for padding in (b"\x00a", bytes(3)):
            with self.assertRaisesRegex(ValueError, "tail"):
                convert(padding)
