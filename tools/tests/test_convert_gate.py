# INPUT:  Temporary recipe + data trees
# OUTPUT: convert_gate dry-run, resume refusal, and complete-marker regressions
# POS:    HOOK/CLI entry for recipe_hash + journal without requiring upstream binaries
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

TOOLS = Path(__file__).resolve().parents[1]
GATE = TOOLS / "convert_gate.py"


@unittest.skipUnless(sys.version_info >= (3, 11), "convert_gate requires Python 3.11+")
class ConvertGateTests(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory(prefix="convert-gate-")
        self.addCleanup(work.cleanup)
        self.work = Path(work.name)
        self.data = self.work / "data"
        self.source = self.work / "source"
        self.data.mkdir()
        self.source.mkdir()
        (self.source / "globalgamemanagers").write_bytes(b"ggm")
        (self.data / "globalgamemanagers").write_bytes(b"ggm")
        self.recipe = self.work / "convert.toml"
        self.recipe.write_text('steps = ["textures"]\n\n[textures]\nscale = 1.0\n', encoding="utf-8")

    def run_gate(self, *extra):
        return subprocess.run(
            [sys.executable, str(GATE), "--recipe", str(self.recipe), "--data", str(self.data),
             "--source-root", str(self.source), *extra],
            capture_output=True, text=True,
        )

    def test_dry_run_materializes_and_opens_journal(self):
        result = self.run_gate("--dry-run")
        self.assertEqual(result.returncode, 0, result.stderr)
        emitted = self.work / "convert.json"
        self.assertTrue(emitted.is_file())
        self.assertEqual(json.loads(emitted.read_text())["steps"], ["textures"])
        journal = json.loads((self.data / ".rudroid-convert.json").read_text())
        self.assertEqual(journal["status"], "in_progress")
        self.assertIn("recipe_hash=", result.stdout)

    def test_refuses_complete_without_upstream(self):
        result = self.run_gate()
        self.assertEqual(result.returncode, 2)
        self.assertIn("without --run-upstream", result.stderr)
        journal = json.loads((self.data / ".rudroid-convert.json").read_text())
        self.assertEqual(journal["status"], "in_progress")

    def test_recipe_change_rejects_resume(self):
        self.assertEqual(self.run_gate("--dry-run").returncode, 0)
        self.recipe.write_text('steps = ["textures"]\n\n[textures]\nscale = 0.5\n', encoding="utf-8")
        result = self.run_gate("--dry-run")
        self.assertEqual(result.returncode, 2)
        self.assertIn("recipe changed", result.stderr)


if __name__ == "__main__":
    unittest.main()
