# INPUT:  Synthetic inventory dictionaries
# OUTPUT: Level grouping summaries
# POS:    Keeps inventory helpers free of licensed game inputs
# SPDX-License-Identifier: LicenseRef-Rudroid-NC-SourceShare-1.0
import unittest

from tools.legacy_unity.inventory import group_levels


class InventoryHelperTests(unittest.TestCase):
    def test_group_levels_filters_and_projects_counts(self):
        report = {
            "files": [
                {
                    "name": "resources.assets",
                    "object_count": 10,
                    "types": {"Texture2D": 2},
                },
                {
                    "name": "level0",
                    "object_count": 100,
                    "types": {
                        "GameObject": 40,
                        "Transform": 40,
                        "Camera": 1,
                        "MeshFilter": 10,
                        "MeshRenderer": 10,
                    },
                },
                {
                    "name": "level1",
                    "object_count": 50,
                    "types": {"GameObject": 20, "Transform": 20},
                },
            ]
        }
        grouped = group_levels(report)
        self.assertEqual(grouped["level_count"], 2)
        self.assertEqual(grouped["levels"][0]["Camera"], 1)
        self.assertEqual(grouped["levels"][1]["MeshFilter"], 0)


if __name__ == "__main__":  # pragma: no cover
    unittest.main()
