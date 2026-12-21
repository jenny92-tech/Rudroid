# INPUT:  Synthetic typetrees and object maps
# OUTPUT: Resolved / unresolved / null PPtr classifications
# POS:    Protects cross-file identity rules used by migration tools
# SPDX-License-Identifier: LicenseRef-Rudroid-NC-SourceShare-1.0
import unittest
from types import SimpleNamespace

from tools.legacy_unity.references import (
    ObjectId,
    build_reference_index,
    iter_pptrs,
    resolve_pptr,
)


class ReferenceTests(unittest.TestCase):
    def test_iter_pptrs_walks_nested_structures(self):
        tree = {
            "m_GameObject": {"m_FileID": 0, "m_PathID": 10},
            "m_Children": [{"m_FileID": 1, "m_PathID": 2}],
            "m_Materials": [{"m_FileID": 0, "m_PathID": 0}],
        }
        paths = dict(iter_pptrs(tree))
        self.assertIn("m_GameObject", paths)
        self.assertIn("m_Children[0]", paths)
        self.assertIn("m_Materials[0]", paths)

    def test_resolve_same_file_external_and_null(self):
        objects = {ObjectId("level0", 10): object()}
        externals = {"level0": ["sharedassets0.assets"]}
        target, external, is_null = resolve_pptr("level0", 0, 0, objects=objects, externals=externals)
        self.assertTrue(is_null)
        self.assertIsNone(target)

        target, external, is_null = resolve_pptr("level0", 0, 10, objects=objects, externals=externals)
        self.assertEqual(target, ObjectId("level0", 10))
        self.assertFalse(is_null)

        objects[ObjectId("sharedassets0.assets", 2)] = object()
        target, external, is_null = resolve_pptr("level0", 1, 2, objects=objects, externals=externals)
        self.assertEqual(target, ObjectId("sharedassets0.assets", 2))
        self.assertEqual(external, "sharedassets0.assets")

        target, external, is_null = resolve_pptr("level0", 1, 99, objects=objects, externals=externals)
        self.assertIsNone(target)
        self.assertEqual(external, "sharedassets0.assets")

    def test_build_reference_index_reports_unresolved(self):
        def typetree_ok():
            return {
                "m_GameObject": {"m_FileID": 0, "m_PathID": 1},
                "m_Mesh": {"m_FileID": 1, "m_PathID": 5},
            }

        def typetree_missing():
            return {"m_Father": {"m_FileID": 0, "m_PathID": 99}}

        external = SimpleNamespace(pathName="shared.assets")
        asset = SimpleNamespace(
            name="level0",
            externals=[external],
            objects={
                1: SimpleNamespace(class_id=1, read_typetree=typetree_ok),
                2: SimpleNamespace(class_id=4, read_typetree=typetree_missing),
            },
        )
        shared = SimpleNamespace(
            name="shared.assets",
            externals=[],
            objects={5: SimpleNamespace(class_id=43, read_typetree=lambda: {})},
        )
        index = build_reference_index([asset, shared])
        self.assertEqual(len(index.objects), 3)
        self.assertEqual(len(index.unresolved), 1)
        self.assertEqual(index.unresolved[0].path_id, 99)
        self.assertEqual(index.unresolved[0].field, "m_Father")


if __name__ == "__main__":  # pragma: no cover
    unittest.main()
