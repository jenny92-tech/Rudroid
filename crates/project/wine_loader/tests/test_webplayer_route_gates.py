#!/usr/bin/env python3
# INPUT:  checked-in Je-Wine catalog / environment / bottle rules (no game or Player binaries)
# OUTPUT:  pass/fail gates for Unity Web Player route A on the current Wine stack
# POS:    keeps Free Running 2 Web Player research honest about wow64 / win32 readiness
"""Static gates for Route A (Unity Web Player on Je-Wine).

These tests never read private Player installers or .unity3d files. They only
assert what the checked-in wine_loader tree already claims to ship.
"""
from __future__ import annotations

import json
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
CATALOG = ROOT / "src/components/catalog.json"
ENV_BASE = ROOT / "src/environments/bases/linux-aarch64.json"
BOTTLE = ROOT / "src/wine_bottle.py"


class WebPlayerRouteGates(unittest.TestCase):
    def test_runtime_is_box64_plus_amd64_wow64_wine(self):
        env = json.loads(ENV_BASE.read_text(encoding="utf-8"))
        self.assertEqual(env["machine"], "aarch64")
        self.assertEqual(env["wine_root"], "wine-10.0-amd64-wow64")
        self.assertIn("box64", env["base_components"])
        self.assertIn("wine", env["base_components"])
        self.assertTrue(
            str(env["x86_library_path"]).startswith("x86-libs/"),
            msg="expected Box64 x86_64 helper libs under x86-libs/",
        )

    def test_catalog_lists_wow64_wine_and_i386_unix_bits(self):
        catalog = json.loads(CATALOG.read_text(encoding="utf-8"))
        wine = catalog["components"]["wine"]
        files = wine["files"]
        blob = "\n".join(files)
        self.assertTrue(wine["provides"])
        self.assertIn("win64", wine["provides"])
        self.assertIn("wine-10.0-amd64-wow64", blob)
        self.assertIn("i386-unix", blob)
        self.assertEqual(catalog["components"]["box64"]["files"][0], "bin/box64")

    def test_bottle_rules_allow_wine_wow64_runner_but_win64_prefix_only(self):
        text = BOTTLE.read_text(encoding="utf-8")
        self.assertIn('("default", "wine-wow64")', text)
        self.assertIn('WINEARCH", "win64"', text)
        self.assertIn("当前运行器仅提供 win64 Wine prefix", text)

    def test_route_a_expected_private_layout_is_documented_not_shipped(self):
        # Private Web Player trees stay outside git; only the expected shape is fixed here.
        expected = {
            "loader": ["npUnity3D32.dll"],
            "player": ["UnityPlayer.dll", "unity.exe", "player"],  # names vary by version
            "mono": ["mono.dll", "Mono"],
        }
        self.assertIn("npUnity3D32.dll", expected["loader"])
        for path in (
            ROOT / "player",
            ROOT / "loader",
            ROOT / "mono",
            ROOT / "WebPlayer",
        ):
            self.assertFalse(path.exists(), msg=f"do not commit Web Player trees: {path}")


if __name__ == "__main__":
    unittest.main()
