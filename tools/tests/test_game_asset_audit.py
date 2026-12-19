# INPUT:  unittest, synthetic texture/stream metadata and audited object identities
# OUTPUT:  strict range/ASTC validation and original comparison regression tests
# POS:    prevents false attribution across engines, object versions and namespaces
# SPDX-License-Identifier: LicenseRef-Rudroid-NC-SourceShare-1.0
from types import SimpleNamespace
import unittest

from UnityPy.enums import TextureFormat

from tools.unity_astc.audit_game_assets import DependencyAudit, ObjectId, compare, container_key, stream_location, texture_record


class ResourceAuditTest(unittest.TestCase):
    def test_scene_audio_deduplicates_and_isolates_data_trees(self):
        audit = DependencyAudit(resident_scenes=1)
        def add(path, pid, kind, tree=None):
            asset = SimpleNamespace(name=path.split("/")[-1], externals=[SimpleNamespace(path="resources.assets")])
            audit.add(path, SimpleNamespace(assets_file=asset, path_id=pid,
                      type=SimpleNamespace(name=kind), read_typetree=lambda: tree or {}))
            return ObjectId(path + "::" + asset.name, pid)

        ptr = {"m_FileID": 1, "m_PathID": 1}
        add("a/level0", 9, "PreloadData", {"m_Assets": [ptr, ptr]})
        for path, pid, load, fmt, length in [
                ("a/resources.assets", 1, 0, 1, 2), ("a/sharedassets1.assets", 2, 0, 1, 1),
                ("a/sharedassets1.assets", 3, 0, 2, 3), ("a/sharedassets1.assets", 4, 2, 1, 4),
                ("b/sharedassets1.assets", 1, 1, 1, 3), ("a/resources.assets", 8, 0, 1, 9)]:
            key = add(path, pid, "AudioClip")
            audit.audio[key] = dict(load_type=load, compression=fmt, seconds=length,
                                    pcm16_bytes_estimate=length * 100)
        result = audit.report()["scene_audio"]
        self.assertEqual(result["unassigned_clips"], 1)
        self.assertEqual([(r["directory"], r["scene"], r["pcm16_bytes_estimate"], r["candidate_pcm16_bytes"])
                          for r in result["scenes"]], [("a", 0, 200, 200), ("a", 1, 600, 200), ("b", 1, 0, 0)])
        add("b/resources.assets", 1, "AudioClip")
        self.assertEqual(audit.report()["scene_audio"]["scenes"][0]["clips"], 0)

    def test_sprite_reference_roles_are_not_interchangeable(self):
        audit = DependencyAudit()
        asset = SimpleNamespace(name="page", externals=[])
        ptr = {"m_FileID": 0, "m_PathID": 1}
        for pid, (kind, tree) in enumerate([
                ("Texture2D", {}), ("SpriteAtlas", {"m_RenderDataMap": [(1, {"texture": ptr})]}),
                ("Sprite", {"m_RD": {"texture": ptr, "alphaTexture": ptr}}),
                ("Material", {"m_Texture": ptr})], 1):
            audit.add("page", SimpleNamespace(assets_file=asset, path_id=pid,
                      type=SimpleNamespace(name=kind), read_typetree=lambda: tree))
        self.assertEqual(audit.report()["sprite_texture_refs"], [
            dict(target="page::page:1", atlas_entries=1, sprite_render_data=1,
                 external_refs=0, other_nonpreload_refs=2,
                 other_users=[{"source": "page::page:3", "type": "Sprite"},
                              {"source": "page::page:4", "type": "Material"}])])

    def test_preloads_are_distinct_from_other_edges_and_ambiguous_external_files(self):
        audit = DependencyAudit()
        def add(scope, name, kind, tree):
            asset = SimpleNamespace(name=name, externals=[SimpleNamespace(path="archive:/CAB")])
            audit.add(scope, SimpleNamespace(assets_file=asset, path_id=1,
                      type=SimpleNamespace(name=kind), read_typetree=lambda: tree))
        ptr = {"m_FileID": 1, "m_PathID": 1}
        add("a", "cab", "Texture2D", {})
        add("level0", "level0", "PreloadData", {"m_Assets": [ptr]})
        add("b", "bundle", "AssetBundle", {"m_PreloadTable": [ptr], "map": [("k", ptr)]})
        report = audit.report()
        self.assertEqual(report["edges"], {"preload": 2, "other": 1})
        self.assertEqual(report["preload_targets"][0]["other_incoming"], 1)
        add("c", "cab", "Texture2D", {})
        self.assertEqual(audit.report()["edges"], {"unresolved": 3})

    def test_script_header_recovers_component_but_marks_dependencies_partial(self):
        audit = DependencyAudit()
        asset = SimpleNamespace(name="level2", externals=[])
        script = SimpleNamespace(m_AssemblyName="Game.dll", m_Namespace="AI", m_ClassName="State")
        audit.add("pack", SimpleNamespace(assets_file=asset, path_id=1,
                  type=SimpleNamespace(name="MonoScript"), read=lambda: script))

        def stripped():
            raise ValueError("stripped")

        head = SimpleNamespace(m_Script=SimpleNamespace(m_FileID=0, m_PathID=1),
                               m_GameObject=SimpleNamespace(m_FileID=0, m_PathID=0))
        audit.add("pack", SimpleNamespace(assets_file=asset, path_id=2,
                  type=SimpleNamespace(name="MonoBehaviour"), read_typetree=stripped,
                  parse_monobehaviour_head=lambda: head))
        audit.add("pack", SimpleNamespace(assets_file=asset, path_id=3,
                  type=SimpleNamespace(name="MonoBehaviour"),
                  read_typetree=lambda: {"custom": {"m_FileID": 0, "m_PathID": 1}}))
        report = audit.report()
        self.assertEqual(report["header_only"], 1)
        self.assertEqual(report["script_references_by_file"]["pack::level2"], {"Game.dll:AI.State": 1})
        self.assertEqual(report["edges"], {"other": 2})

    def test_readable_or_unknown_texture_is_not_a_conversion_candidate(self):
        texture = SimpleNamespace(m_Name="landscape", m_Width=512, m_Height=512,
                                  m_MipCount=1, m_ImageCount=1, m_TextureFormat=TextureFormat.RGBA32,
                                  m_StreamData=None, image_data=bytes(512 * 512 * 4))
        obj = SimpleNamespace(assets_file=SimpleNamespace(name="CAB"), path_id=1)
        for flag in (None, True, False):
            texture.m_IsReadable = flag
            self.assertEqual(texture_record(texture, obj, set())["raw_astc8_candidate"], flag is False)

    def container(self, key="base/a.bundle", mips=7, version="6000.0.61f1", **updates):
        texture = dict(assets_file="CAB-id", path_id=7, name="image", width=64, height=64, mips=mips)
        texture.update(updates)
        return {"key": key, "unity_versions": [version], "textures": [texture]}

    def test_reduced_mips_are_detected_only_for_the_same_build_and_object(self):
        original = {"containers": [self.container()]}
        result = compare(original, {"containers": [self.container(mips=5)]})
        self.assertEqual(result["reduced_mip_textures"], 1)
        for changes in ({"path_id": 8}, {"name": "another-image"}, {"width": 128}):
            result = compare(original, {"containers": [self.container(mips=5, **changes)]})
            self.assertEqual(result["paired_textures"], 0)
        result = compare(original, {"containers": [self.container(mips=5, version="6000.0.62f1")]})
        self.assertEqual(result["reduced_mip_textures"], 0)
        self.assertEqual(len(result["incompatible_unity_builds"]), 1)

    def test_duplicate_basenames_are_ambiguous_not_silently_paired(self):
        result = compare({"containers": [self.container(), self.container()]},
                         {"containers": [self.container(mips=5)]})
        self.assertEqual(result["paired_textures"], 0)
        self.assertEqual(result["ambiguous_containers"], ["base/a.bundle"])

    def test_pad_namespaces_stay_separate_and_fat32_names_can_be_paired(self):
        base = container_key("game/gamedata/assets/bin/Data/data.unity3d")
        pack = container_key("game/gamedata/assetpacks/UnityDataAssetPack/assets/bin/Data/data.unity3d")
        self.assertNotEqual(base, pack)
        self.assertEqual(container_key("assets/aa/Android/a|b.bundle"),
                         container_key("game/assets/aa/Android/0/a-b.bundle"))

    def test_stream_bounds_and_missing_files_have_different_results(self):
        env = SimpleNamespace(get_cab=lambda _name: None)
        sizes = {"a/texture.resS": 100, "b/texture.resS": 200}
        ref = ("archive:/CAB/texture.resS", 90, 20)
        self.assertFalse(stream_location(env, "a/data.unity3d", ref, sizes)["valid_range"])
        self.assertTrue(stream_location(env, "b/data.unity3d", ref, sizes)["valid_range"])
        self.assertIsNone(stream_location(env, "c/data.unity3d", ref, sizes)["valid_range"])

    def test_internal_stream_wins_over_an_external_file_with_same_name(self):
        env = SimpleNamespace(get_cab=lambda name: SimpleNamespace(Length=50) if name == "pixels.resS" else None)
        result = stream_location(env, "a.bundle", ("pixels.resS", 40, 20), {"pixels.resS": 100})
        self.assertEqual(result["storage"], "internal")
        self.assertFalse(result["valid_range"])

    def test_external_audio_resource_does_not_alias_internal_texture_stream(self):
        env = SimpleNamespace(get_cab=lambda name: SimpleNamespace(Length=100)
                              if name == "sharedassets0.assets.resS" else None)
        sizes = {"sharedassets0.resource": 1000}
        result = stream_location(env, "data.unity3d",
                                 ("sharedassets0.resource", 900, 100), sizes)
        self.assertEqual(result["storage"], "external")
        self.assertTrue(result["valid_range"])

    def test_astc_payload_must_include_tail_blocks_and_empty_placeholders_are_allowed(self):
        texture = SimpleNamespace(m_Name="image", m_Width=7, m_Height=3,
                                  m_MipCount=3, m_ImageCount=1,
                                  m_TextureFormat=TextureFormat.ASTC_RGB_8x8,
                                  m_StreamData=None, image_data=bytes(48))
        obj = SimpleNamespace(assets_file=SimpleNamespace(name="CAB"), path_id=1)
        self.assertTrue(texture_record(texture, obj, set())["astc_payload_matches"])
        texture.image_data = bytes(32)
        self.assertFalse(texture_record(texture, obj, set())["astc_payload_matches"])
        texture.m_Width = texture.m_Height = 0
        texture.image_data = b""
        self.assertIsNone(texture_record(texture, obj, set())["astc_payload_matches"])


if __name__ == "__main__":
    unittest.main()
