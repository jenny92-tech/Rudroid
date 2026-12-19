# INPUT:  Synthetic convert.toml / convert.json / port.toml [convert] fixtures
# OUTPUT: Normalization, stable recipe_hash, and materialize regressions
# POS:    Host-side conversion recipe contract without invoking upstream pmunity
import json
import sys
import tempfile
import unittest
from pathlib import Path

TOOLS = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(TOOLS))
import convert_recipe


@unittest.skipUnless(sys.version_info >= (3, 11), "tomllib requires Python 3.11+")
class ConvertRecipeTests(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory(prefix="convert-recipe-")
        self.addCleanup(work.cleanup)
        self.work = Path(work.name)

    def test_toml_and_json_share_stable_hash(self):
        toml = self.work / "convert.toml"
        toml.write_text(
            'steps = ["textures"]\n\n[textures]\nscale = 1.0\nblock = [6, 6]\n'
            'quality = "medium"\nmips = "keep"\n',
            encoding="utf-8",
        )
        payload = convert_recipe.load_recipe(toml)
        first = convert_recipe.recipe_hash(payload)
        json_path = self.work / "convert.json"
        json_path.write_text(json.dumps(payload, indent=2) + "\n", encoding="utf-8")
        second = convert_recipe.recipe_hash(convert_recipe.load_recipe(json_path))
        self.assertEqual(first, second)
        self.assertEqual(len(first), 64)

    def test_port_toml_convert_wrapper(self):
        path = self.work / "port.toml"
        path.write_text(
            '[port]\nname = "demo"\n\n[convert]\nsteps = ["shaders", "textures"]\n'
            '[convert.textures]\nscale = 0.5\n',
            encoding="utf-8",
        )
        payload = convert_recipe.load_recipe(path)
        self.assertEqual(payload["steps"], ["shaders", "textures"])
        self.assertEqual(payload["textures"]["scale"], 0.5)

    def test_recipe_change_changes_hash(self):
        base = {"steps": ["textures"], "textures": {"scale": 1.0, "block": [6, 6]}}
        other = {"steps": ["textures"], "textures": {"scale": 0.5, "block": [6, 6]}}
        self.assertNotEqual(
            convert_recipe.recipe_hash(convert_recipe.normalize_recipe(base)),
            convert_recipe.recipe_hash(convert_recipe.normalize_recipe(other)),
        )

    def test_materialize_writes_upstream_json(self):
        toml = self.work / "convert.toml"
        toml.write_text('steps = ["audio"]\n\n[audio]\npcm_budget_mb = 16\n', encoding="utf-8")
        result = convert_recipe.materialize(toml)
        written = json.loads(result["path"].read_text(encoding="utf-8"))
        self.assertEqual(written["steps"], ["audio"])
        self.assertEqual(written["audio"]["pcm_budget_mb"], 16)
        self.assertNotIn("version", written)
        self.assertEqual(result["recipe_hash"], convert_recipe.recipe_hash(written))

    def test_unknown_step_rejected(self):
        with self.assertRaisesRegex(ValueError, "unsupported convert steps"):
            convert_recipe.normalize_recipe({"steps": ["textures", "nope"]})

    def test_prepare_table_is_not_part_of_recipe_hash(self):
        base = convert_recipe.normalize_recipe({"steps": ["textures"], "textures": {"scale": 1.0}})
        with_prepare = convert_recipe.normalize_recipe({
            "steps": ["textures"],
            "textures": {"scale": 1.0},
            "prepare": {"outputs": [".setup_done"]},
        })
        self.assertEqual(base, with_prepare)
        self.assertNotIn("prepare", with_prepare)

    def test_undeclared_steps_keep_upstream_defaults(self):
        missing = convert_recipe.normalize_recipe({})
        defaults = convert_recipe.normalize_recipe({
            "steps": ["shaders", "textures", "settings", "audio"],
        })
        explicit_empty = convert_recipe.normalize_recipe({"steps": []})
        self.assertEqual(missing["steps"], ["shaders", "textures", "settings", "audio"])
        self.assertEqual(missing, defaults)
        self.assertEqual(explicit_empty["steps"], [])
        self.assertNotEqual(
            convert_recipe.recipe_hash(missing),
            convert_recipe.recipe_hash(explicit_empty),
        )

    def test_params_hash_changes_with_overrides(self):
        digest = convert_recipe.recipe_hash(
            convert_recipe.normalize_recipe({"steps": ["textures"]}),
        )
        first = convert_recipe.params_hash(digest, steps=None, overrides=[])
        second = convert_recipe.params_hash(digest, steps="textures", overrides=["textures.scale=0.5"])
        self.assertNotEqual(first, second)


if __name__ == "__main__":
    unittest.main()
