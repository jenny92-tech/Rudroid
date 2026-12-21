#!/usr/bin/env python3
"""Unit tests for tools/rudroid_sdk.py using synthetic IL2CPP v29 metadata (no private game inputs)."""

from __future__ import annotations

import json
import struct
import tempfile
import unittest
from pathlib import Path
import sys

TOOLS_DIR = Path(__file__).resolve().parent.parent
if str(TOOLS_DIR) not in sys.path:
    sys.path.insert(0, str(TOOLS_DIR))

import rudroid_sdk  # noqa: E402


def build_synthetic_metadata_v29() -> bytes:
    """Construct a minimal valid IL2CPP v29 global-metadata.dat with 2 assemblies, 2 classes, 2 methods, 1 field."""
    strings = bytearray(b"\x00")

    def add_str(s: str) -> int:
        idx = len(strings)
        strings.extend(s.encode("utf-8") + b"\x00")
        return idx

    asm0_name = add_str("Assembly-CSharp.dll")
    asm1_name = add_str("UnityEngine.CoreModule.dll")
    ns_fx = add_str("UnityStandardAssets.ImageEffects")
    cls_bloom = add_str("BloomOptimized")
    ns_ue = add_str("UnityEngine")
    cls_shader = add_str("Shader")
    m_render = add_str("OnRenderImage")
    m_find = add_str("Find")
    f_blur = add_str("blurIterations")

    # Header is 256 bytes.
    header_size = 256
    str_off = header_size
    str_bytes = bytes(strings)
    # Pad to 4-byte alignment.
    pad = (4 - (len(str_bytes) % 4)) % 4
    str_bytes += b"\x00" * pad

    # 1 field (12 bytes)
    fields_off = str_off + len(str_bytes)
    fields_bytes = struct.pack("<iii", f_blur, 1, 0x04000001)

    # 2 methods (32 bytes each)
    methods_off = fields_off + len(fields_bytes)
    # OnRenderImage: declaringType=0, argc=2, instance (flags=0x0006)
    m0 = struct.pack("<iiiiiiHHHH", m_render, 0, 0, 0, -1, 0x06000001, 0x0006, 0, 0, 2)
    # Find: declaringType=1, argc=1, static (flags=0x0016)
    m1 = struct.pack("<iiiiiiHHHH", m_find, 1, 0, 0, -1, 0x06000002, 0x0016, 0, 0, 1)
    methods_bytes = m0 + m1

    # 2 type definitions (88 bytes each; fieldStart @ +32, field_count @ +68)
    types_off = methods_off + len(methods_bytes)
    t0 = bytearray(88)
    struct.pack_into("<ii", t0, 0, cls_bloom, ns_fx)
    struct.pack_into("<i", t0, 32, 0)  # fieldStart = 0
    struct.pack_into("<H", t0, 68, 1)  # field_count = 1
    t1 = bytearray(88)
    struct.pack_into("<ii", t1, 0, cls_shader, ns_ue)
    struct.pack_into("<i", t1, 32, 1)  # fieldStart = 1
    struct.pack_into("<H", t1, 68, 0)  # field_count = 0
    types_bytes = bytes(t0) + bytes(t1)

    # 2 image definitions (40 bytes each; nameIndex @ +0, assemblyIndex @ +4, typeStart @ +8, typeCount @ +12)
    images_off = types_off + len(types_bytes)
    img0 = struct.pack("<iiii", asm0_name, 0, 0, 1) + b"\x00" * 24
    img1 = struct.pack("<iiii", asm1_name, 1, 1, 1) + b"\x00" * 24
    images_bytes = img0 + img1

    header = bytearray(header_size)
    struct.pack_into("<II", header, 0, rudroid_sdk.IL2CPP_METADATA_MAGIC, 29)
    struct.pack_into("<ii", header, 24, str_off, len(str_bytes))
    struct.pack_into("<ii", header, 48, methods_off, len(methods_bytes))
    struct.pack_into("<ii", header, 96, fields_off, len(fields_bytes))
    struct.pack_into("<ii", header, 160, types_off, len(types_bytes))
    struct.pack_into("<ii", header, 168, images_off, len(images_bytes))

    return bytes(header) + str_bytes + fields_bytes + methods_bytes + types_bytes + images_bytes


class TestRudroidSdk(unittest.TestCase):
    def test_inspect_and_plugin_check_end_to_end(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            game = root / "gamedata"
            analysis = root / "analysis"
            plugins = root / "plugins"
            (game / "lib" / "arm64-v8a").mkdir(parents=True)
            (game / "assets" / "bin" / "Data" / "Managed" / "Metadata").mkdir(parents=True)
            plugins.mkdir()

            (game / "lib" / "arm64-v8a" / "libil2cpp.so").write_bytes(b"\x7fELF")
            (game / "lib" / "arm64-v8a" / "libfmod.so").write_bytes(b"\x7fELF")
            (game / "assets" / "bin" / "Data" / "globalgamemanagers").write_bytes(b"\x006000.0.61f1\x00")
            (game / "assets" / "bin" / "Data" / "Managed" / "Metadata" / "global-metadata.dat").write_bytes(
                build_synthetic_metadata_v29()
            )

            rc = rudroid_sdk.main(["inspect", str(game), "--output", str(analysis)])
            self.assertEqual(rc, 0)

            game_json = json.loads((analysis / "game.json").read_text(encoding="utf-8"))
            self.assertEqual(game_json["unity_version"], "6000.0.61f1")
            self.assertEqual(game_json["scripting_backend"], "il2cpp")
            self.assertEqual(game_json["metadata_status"], "ok")

            caps = json.loads((analysis / "capabilities.json").read_text(encoding="utf-8"))
            self.assertIn("fmod", caps["detected_sdks"])
            self.assertIn("unity_6", caps["recommended_runtime_capabilities"])

            # Valid Lua + TOML rules pass cross-check against analysis/,
            # including identifiers containing substrings like pos.x, audio.play, preload().
            good_lua = plugins / "good.lua"
            good_lua.write_text(
                """
                -- os.execute("comment ignored")
                local unity = require("rudroid.unity")
                local pos = { x = 1 }
                local audio = { play = function() end }
                local function preload() return "os.execute inside string" end
                local _ = pos.x
                audio.play()
                preload()
                unity.rule {
                    namespace = "UnityStandardAssets.ImageEffects",
                    class = "BloomOptimized",
                    method = "OnRenderImage",
                    argc = 2,
                    field = "blurIterations",
                    expected = 2,
                    value = 1,
                    restore_after_call = true,
                }
                unity.rule {
                    assembly = "UnityEngine.CoreModule",
                    namespace = "UnityEngine",
                    class = "Shader",
                    method = "Find",
                    argc = 1,
                    arg = 0,
                    match_string = "Hidden/Internal-Colored",
                    fallback_string = "Sprites/Default",
                }
                """,
                encoding="utf-8",
            )
            self.assertEqual(
                rudroid_sdk.main(["plugin", "check", str(good_lua), "--analysis", str(analysis)]),
                0,
            )

            # Bad Lua rule (wrong field + sandbox violation) fails with exit code 1.
            bad_lua = plugins / "bad.lua"
            bad_lua.write_text(
                """
                os.execute("id")
                unity.rule {
                    namespace = "UnityStandardAssets.ImageEffects",
                    class = "BloomOptimized",
                    method = "OnRenderImage",
                    argc = 2,
                    field = "nonExistentField",
                    value = 1,
                }
                """,
                encoding="utf-8",
            )
            self.assertEqual(
                rudroid_sdk.main(["plugin", "check", str(bad_lua), "--analysis", str(analysis)]),
                1,
            )

    def test_v31_36byte_method_stride_divisible_by_32(self) -> None:
        strings = bytearray(b"\x00")

        def add_str(s: str) -> int:
            idx = len(strings)
            strings.extend(s.encode("utf-8") + b"\x00")
            return idx

        asm0 = add_str("Assembly-CSharp.dll")
        cls0 = add_str("CameraRig")
        meth0 = add_str("Tick")
        field0 = add_str("zoomScale")

        header_size = 256
        str_off = header_size
        str_bytes = bytes(strings)
        str_bytes += b"\x00" * ((4 - (len(str_bytes) % 4)) % 4)
        fields_off = str_off + len(str_bytes)
        fields_bytes = struct.pack("<iii", field0, 1, 0x04000001)
        # 8 methods * 36 bytes = 288 bytes (divisible by both 32 and 36!)
        methods_off = fields_off + len(fields_bytes)
        one_m = bytearray(36)
        struct.pack_into("<ii", one_m, 0, meth0, 0)
        struct.pack_into("<HHHH", one_m, 28, 0x0016, 0, 0, 3)
        methods_bytes = bytes(one_m) * 8

        types_off = methods_off + len(methods_bytes)
        t0 = bytearray(88)
        struct.pack_into("<ii", t0, 0, cls0, 0)
        struct.pack_into("<i", t0, 32, 0)
        struct.pack_into("<H", t0, 68, 1)
        types_bytes = bytes(t0)

        images_off = types_off + len(types_bytes)
        images_bytes = struct.pack("<iiii", asm0, 0, 0, 1) + b"\x00" * 24

        header = bytearray(header_size)
        struct.pack_into("<II", header, 0, rudroid_sdk.IL2CPP_METADATA_MAGIC, 31)
        struct.pack_into("<ii", header, 24, str_off, len(str_bytes))
        struct.pack_into("<ii", header, 48, methods_off, len(methods_bytes))
        struct.pack_into("<ii", header, 96, fields_off, len(fields_bytes))
        struct.pack_into("<ii", header, 160, types_off, len(types_bytes))
        struct.pack_into("<ii", header, 168, images_off, len(images_bytes))

        with tempfile.TemporaryDirectory() as tmp:
            p = Path(tmp) / "global-metadata.dat"
            p.write_bytes(bytes(header) + str_bytes + fields_bytes + methods_bytes + types_bytes + images_bytes)
            res = rudroid_sdk.parse_il2cpp_metadata(p)
            self.assertEqual(res["status"], "ok")
            self.assertEqual(res["version"], 31)
            self.assertEqual(len(res["methods"]), 8)
            self.assertEqual(res["methods"][0]["argc"], 3)
            self.assertTrue(res["methods"][0]["static"])
            self.assertEqual(len(res["fields"]), 1)
            self.assertEqual(res["fields"][0]["name"], "zoomScale")

    def test_native_unity_tools_delegation_via_env_override(self) -> None:
        import os

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            stub = root / "fake-unity-tools"
            log = root / "args.txt"
            stub.write_text(
                f"#!/bin/sh\nprintf '%s\\n' \"$@\" > {str(log)!r}\nexit 0\n",
                encoding="utf-8",
            )
            stub.chmod(0o755)
            prev = os.environ.get("RUDROID_UNITY_TOOLS")
            os.environ["RUDROID_UNITY_TOOLS"] = str(stub)
            try:
                self.assertEqual(rudroid_sdk.main(["inspect", "/tmp/g", "--output", "/tmp/o"]), 0)
                self.assertEqual(log.read_text(encoding="utf-8").splitlines(), ["inspect", "/tmp/g", "--output", "/tmp/o"])

                self.assertEqual(rudroid_sdk.main(["plugin", "check", "/tmp/p", "--analysis", "/tmp/a"]), 0)
                self.assertEqual(
                    log.read_text(encoding="utf-8").splitlines(),
                    ["plugin-check", "/tmp/p", "--analysis", "/tmp/a"],
                )

                self.assertEqual(rudroid_sdk.main(["apk", "inspect", "/tmp/game.xapk"]), 0)
                self.assertEqual(log.read_text(encoding="utf-8").splitlines(), ["apk", "inspect", "/tmp/game.xapk"])
            finally:
                if prev is None:
                    os.environ.pop("RUDROID_UNITY_TOOLS", None)
                else:
                    os.environ["RUDROID_UNITY_TOOLS"] = prev


if __name__ == "__main__":
    unittest.main()
