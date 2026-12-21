# INPUT:  Helper fixtures for scene export naming and material summaries
# OUTPUT: Stable intermediate-field shaping without licensed game assets
# POS:    Guards export helpers used by the level1 specimen path
# SPDX-License-Identifier: LicenseRef-Rudroid-NC-SourceShare-1.0
import unittest

from tools.legacy_unity.export_scene import _material_summary, _safe_name, _vec


class ExportHelperTests(unittest.TestCase):
    def test_safe_name_strips_unsafe_characters(self):
        self.assertEqual(_safe_name("Combined Mesh (root: scene) 3", "mesh"), "Combined_Mesh_root_scene_3")
        self.assertEqual(_safe_name("   ", "mesh"), "mesh")

    def test_vec_and_material_summary(self):
        self.assertEqual(_vec({"x": 1, "y": 2, "z": 3}), [1.0, 2.0, 3.0])
        summary = _material_summary(
            {
                "m_Name": "Wall",
                "m_Shader": {"m_FileID": 0, "m_PathID": 9},
                "m_SavedProperties": {
                    "m_TexEnvs": [
                        {
                            "_MainTex": {
                                "m_Texture": {"m_FileID": 1, "m_PathID": 12},
                                "m_Scale": {"x": 1, "y": 1, "z": 1},
                                "m_Offset": {"x": 0, "y": 0, "z": 0},
                            }
                        }
                    ],
                    "m_Colors": [{"_Color": {"r": 1, "g": 1, "b": 1, "a": 1}}],
                    "m_Floats": [{"_Cutoff": 0.5}],
                },
            }
        )
        self.assertEqual(summary["name"], "Wall")
        self.assertEqual(summary["textures"][0]["name"], "_MainTex")
        self.assertEqual(summary["textures"][0]["texture"]["m_PathID"], 12)
        self.assertEqual(summary["floats"][0]["value"], 0.5)


if __name__ == "__main__":  # pragma: no cover
    unittest.main()
