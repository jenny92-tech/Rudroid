# INPUT:  Synthetic UnityWeb bytes
# OUTPUT: Parsed metadata, extraction paths, failure cases
# POS:    Guards parameterized UnityWeb header/payload detection
# SPDX-License-Identifier: LicenseRef-Rudroid-NC-SourceShare-1.0
import tempfile
import unittest
from pathlib import Path

from tools.legacy_unity.unityweb import (
    detect_payload_offset,
    open_unityweb,
    parse_unityweb,
    write_synthetic_unityweb,
)


class UnityWebTests(unittest.TestCase):
    def test_round_trip_detects_payload_and_lists_members(self):
        blob = write_synthetic_unityweb(
            {"mainData": b"main", "Assembly-CSharp.dll": b"mz"},
            payload_pad=8,
        )
        package = parse_unityweb(blob)
        self.assertEqual(package.engine_version, "3.5.6f4")
        self.assertEqual(package.member_names(), ["mainData", "Assembly-CSharp.dll"])
        self.assertEqual(package.read_member("mainData"), b"main")
        self.assertGreaterEqual(package.payload_offset, 20)

    def test_extract_routes_dlls_into_managed(self):
        blob = write_synthetic_unityweb({"level0": b"L0", "Helper.dll": b"DLL"})
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / "Data"
            package = parse_unityweb(blob)
            written = package.extract_to(root)
            self.assertEqual((root / "level0").read_bytes(), b"L0")
            self.assertEqual((root / "Managed" / "Helper.dll").read_bytes(), b"DLL")
            self.assertEqual(set(written), {"level0", "Helper.dll"})

    def test_corrupt_magic_and_bad_offset_fail_cleanly(self):
        with self.assertRaisesRegex(ValueError, "Not a UnityWeb"):
            parse_unityweb(b"nope")
        blob = write_synthetic_unityweb({"a": b"b"})
        with self.assertRaisesRegex(ValueError, "out of range"):
            parse_unityweb(blob, payload_offset=2)
        with self.assertRaisesRegex(ValueError, "Unable to locate LZMA"):
            detect_payload_offset(b"UnityWeb\x00\x00\x00\x00\x033.x.x\x003.5.6f4\x00" + b"\x00" * 32, header_end=27)

    def test_open_path_helper(self):
        blob = write_synthetic_unityweb({"only": b"1"})
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "sample.unity3d"
            path.write_bytes(blob)
            package = open_unityweb(path)
            self.assertEqual(package.read_member("only"), b"1")


if __name__ == "__main__":  # pragma: no cover
    unittest.main()
