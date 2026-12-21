# INPUT:  Temporary data trees and synthetic source fingerprints
# OUTPUT: Resume, recipe invalidation, and source-change gate regressions
# POS:    Own convert journal contract above upstream .pmunity.json
import sys
import tempfile
import unittest
from pathlib import Path

TOOLS = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(TOOLS))
import convert_journal


class ConvertJournalTests(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory(prefix="convert-journal-")
        self.addCleanup(work.cleanup)
        self.work = Path(work.name)
        self.data = self.work / "data"
        self.source = self.work / "source"
        self.data.mkdir()
        self.source.mkdir()
        (self.source / "globalgamemanagers").write_bytes(b"ggm-v1")
        (self.source / "sharedassets0.assets").write_bytes(b"tex-v1")
        self.recipe = "a" * 64
        self.tool = {"upstream_revision": "7f617e28", "entry": "test"}

    def test_begin_resume_and_complete(self):
        first = convert_journal.begin(
            self.data, recipe_hash=self.recipe, tool=self.tool, source_root=self.source,
        )
        self.assertEqual(first["status"], "in_progress")
        convert_journal.record_task(self.data, "convert", status="complete")
        (self.data / "globalgamemanagers").write_bytes(b"converted")
        convert_journal.mark_complete(self.data, output_names=["globalgamemanagers"])
        self.assertTrue(convert_journal.is_complete(
            self.data, recipe_hash=self.recipe, tool=self.tool, source_root=self.source,
        ))
        again = convert_journal.begin(
            self.data, recipe_hash=self.recipe, tool=self.tool, source_root=self.source,
        )
        self.assertEqual(again["status"], "complete")

    def test_recipe_change_rejects_resume(self):
        convert_journal.begin(
            self.data, recipe_hash=self.recipe, tool=self.tool, source_root=self.source,
        )
        with self.assertRaisesRegex(convert_journal.JournalError, "recipe changed"):
            convert_journal.begin(
                self.data, recipe_hash="b" * 64, tool=self.tool, source_root=self.source,
            )

    def test_source_change_rejects_resume(self):
        convert_journal.begin(
            self.data, recipe_hash=self.recipe, tool=self.tool, source_root=self.source,
        )
        (self.source / "sharedassets0.assets").write_bytes(b"tex-v2")
        with self.assertRaisesRegex(convert_journal.JournalError, "game data changed"):
            convert_journal.begin(
                self.data, recipe_hash=self.recipe, tool=self.tool, source_root=self.source,
            )

    def test_interrupted_convert_may_resume_same_inputs(self):
        convert_journal.begin(
            self.data, recipe_hash=self.recipe, tool=self.tool, source_root=self.source,
        )
        convert_journal.record_task(self.data, "convert", status="running")
        resumed = convert_journal.begin(
            self.data, recipe_hash=self.recipe, tool=self.tool, source_root=self.source,
        )
        self.assertEqual(resumed["status"], "in_progress")
        self.assertEqual(resumed["tasks"]["convert"]["status"], "running")

    def test_complete_source_change_is_not_complete(self):
        convert_journal.begin(
            self.data, recipe_hash=self.recipe, tool=self.tool, source_root=self.source,
        )
        (self.data / "out.bin").write_bytes(b"ok")
        convert_journal.mark_complete(self.data, output_names=["out.bin"])
        (self.source / "sharedassets0.assets").write_bytes(b"tex-v2")
        self.assertFalse(convert_journal.is_complete(
            self.data, recipe_hash=self.recipe, source_root=self.source,
        ))

    def test_deleted_output_is_not_complete(self):
        convert_journal.begin(
            self.data, recipe_hash=self.recipe, tool=self.tool, source_root=self.source,
        )
        (self.data / "out.bin").write_bytes(b"ok")
        convert_journal.mark_complete(self.data, output_names=["out.bin"])
        (self.data / "out.bin").unlink()
        self.assertFalse(convert_journal.is_complete(self.data, recipe_hash=self.recipe))

    def test_tool_change_rejects_resume(self):
        convert_journal.begin(
            self.data, recipe_hash=self.recipe, tool=self.tool, source_root=self.source,
        )
        with self.assertRaisesRegex(convert_journal.JournalError, "tool identity changed"):
            convert_journal.begin(
                self.data,
                recipe_hash=self.recipe,
                tool={"upstream_revision": "deadbeef", "entry": "test"},
                source_root=self.source,
            )

    def test_fast_stamp_match_skips_rehash_until_mtime_changes(self):
        convert_journal.begin(
            self.data, recipe_hash=self.recipe, tool=self.tool, source_root=self.source,
        )
        convert_journal.mark_complete(self.data)
        self.assertFalse(convert_journal.sources_changed(
            convert_journal.load_journal(self.data)["sources"], self.source,
        ))
        target = self.source / "sharedassets0.assets"
        target.write_bytes(b"tex-v2")
        self.assertTrue(convert_journal.sources_changed(
            convert_journal.load_journal(self.data)["sources"], self.source,
        ))


if __name__ == "__main__":
    unittest.main()
