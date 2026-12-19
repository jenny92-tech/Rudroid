# INPUT:  Synthetic assembly bytes and classifier fixtures
# OUTPUT: Legacy API categories and string harvest results
# POS:    Keeps managed compatibility heuristics stable without licensed game DLLs
# SPDX-License-Identifier: LicenseRef-Rudroid-NC-SourceShare-1.0
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from tools.legacy_unity import managed_scan
from tools.legacy_unity.managed_scan import (
    AssemblyScan,
    _classify_legacy,
    load_level_mentions,
    scan_managed_directory,
)


class ManagedScanTests(unittest.TestCase):
    def test_classify_legacy_categories(self):
        self.assertEqual(_classify_legacy("UnityEngine", "Application", "LoadLevel"), "scene_manager")
        self.assertEqual(_classify_legacy("UnityEngine", "Application", "ExternalCall"), "webplayer")
        self.assertEqual(_classify_legacy("UnityEngine", "WWW", ""), "www")
        self.assertEqual(_classify_legacy("UnityEngine", "Component", "get_rigidbody"), "helper_property")
        self.assertIsNone(_classify_legacy("UnityEngine", "Transform", "get_position"))

    def test_load_level_mentions_from_raw_bytes(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "Assembly-CSharp.dll").write_bytes(
                b"xxxxLoadLevel\x00MenuScene\x00Level_01\x00OtherThing\x00"
            )
            mentions = load_level_mentions(root)
            self.assertIn("MenuScene", mentions)
            self.assertIn("Level_01", mentions)

    def test_scan_managed_directory_aggregates_mocked_assemblies(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "Game.dll").write_bytes(b"MZ")
            fake = AssemblyScan(
                path=str(root / "Game.dll"),
                name="Game",
                assembly_refs=["UnityEngine", "mscorlib"],
                type_refs=[{"namespace": "UnityEngine", "name": "WWW"}],
                member_refs=[],
                legacy_hits=[
                    {
                        "namespace": "UnityEngine",
                        "type": "Application",
                        "member": "LoadLevel",
                        "category": "scene_manager",
                    }
                ],
                missing_assembly_refs=[],
                string_hits={"LoadLevel": True},
            )
            with patch.object(managed_scan, "scan_assembly", return_value=fake):
                report = scan_managed_directory(root)
            self.assertEqual(report["assembly_count"], 1)
            self.assertEqual(report["legacy_category_counts"]["scene_manager"], 1)
            self.assertEqual(report["assemblies"][0]["name"], "Game")


if __name__ == "__main__":  # pragma: no cover
    unittest.main()
