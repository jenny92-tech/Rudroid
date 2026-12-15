import json
from pathlib import Path
import unittest
from adapt import translate, tomllib

ROOT = Path(__file__).parent


class LauncherSettings(unittest.TestCase):
    def test_template(self):
        self.assertEqual(translate(tomllib.loads((ROOT / "config.toml").read_text())),
                         json.loads((ROOT / "tests/runtime.json").read_text()))

    def test_launcher_edits(self):
        doc = tomllib.loads("""
[device]
displayWidth=960
displayHeight=720
[gpu]
renderWidth=0
renderHeight=0
renderScalePercent=75
renderScaleSharp=true
[unity]
target_fps=30
[input.remap]
a="BUTTON_B"
b="BUTTON_A"
x="BUTTON_Y"
y="BUTTON_X"
[legacy.bindings]
BUTTON_B="enter"
BUTTON_Y="p"
[package]
packageName="keep"
""")
        result = translate(doc)
        self.assertEqual(result["input"]["south"], "enter")
        self.assertEqual(result["input"]["west"], "p")
        self.assertEqual(result["unity"]["target_fps"], 30)
        self.assertEqual(result["display"], dict(render_width=720, render_height=540,
                                                filter="nearest", scale_mode="aspect"))

    def test_invalid(self):
        with self.assertRaises(ValueError):
            translate({"gpu": {"renderWidth": 640, "renderHeight": 0}})

    def test_rudroid_aliases_and_old_template(self):
        doc = tomllib.loads((ROOT / "config.toml").read_text())
        for key in ("BUTTON_R1", "DPAD_UP", "DPAD_DOWN", "DPAD_LEFT", "DPAD_RIGHT"):
            del doc["legacy"]["bindings"][key]
        self.assertEqual(translate(doc)["input"], json.loads(
            (ROOT / "tests/runtime.json").read_text())["input"])
        doc["input"]["dpad_remap"] = {"up": "DPAD_Left", "left": "dpdown"}
        doc["input"]["remap"].update(dpleft="KEYCODE_BUTTON_START",
                                     back="DPAD_RIGHT", select="BUTTON_X",
                                     leftshoulder="BUTTON_A", l1="BUTTON_Y")
        result = translate(doc)["input"]
        self.assertEqual(result["up"], "p")
        self.assertEqual(result["left"], "down")
        self.assertEqual(result["select"], "right")
        self.assertEqual(result["l1"], "space")
        del doc["gpu"]["renderScaleSharp"]
        self.assertEqual(translate(doc)["display"]["filter"], "nearest")

    def test_mouse_start(self):
        doc = tomllib.loads((ROOT / "config.toml").read_text())
        del doc["legacy"]["mouse_on_start"]
        self.assertEqual(translate(doc)["mouse_start"], 0)
        doc["legacy"]["mouse_on_start"] = "false"
        with self.assertRaises(ValueError):
            translate(doc)
