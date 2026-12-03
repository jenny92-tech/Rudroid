"""Host CLI and real local POSIX dispatcher tests with private providers."""
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import game_io
from game_transport import LocalTransport


class GameTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.transport = LocalTransport()
        self.transport.probe_environment = {"LAB_HELPERS": str(self.root)}

    def helper(self, name, contents):
        helper = self.root / name
        helper.write_text("#!/bin/sh\n" + contents + "\n")
        helper.chmod(0o755)
        return helper

    def test_capture_returns_png(self):
        helper = self.helper("screenshot", """printf 'P6\\n1 1\\n255\\nabc' >"$1" """)
        with patch.dict(os.environ, {"HANDHELD_DEVTOOLS_CAPTURE_HELPER": str(helper)}):
            dest = self.root / "capture.png"
            result = game_io.capture_to(self.transport, dest)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(dest.read_bytes()[:8], b"\x89PNG\r\n\x1a\n")

    def test_probe_and_unsupported_actions(self):
        result = self.transport.agent(["capabilities"])
        names = {c["name"] for c in game_io.parse_capabilities(result.text_stdout())}
        self.assertTrue({"input", "record", "capture", "touch"} <= names)
        self.assertNotIn("exec", names)
        for command in (["exec", "--", "true"], ["clip", "/etc/test", "2"],
                        ["clip", "/tmp/handheld-devtools-a.clip", "999"]):
            self.assertEqual(self.transport.agent(command).returncode, 64)

    def test_target_encoded_clip_and_missing_frames(self):
        recorder = self.helper("record_screen.sh", """
case $1 in
start) mkdir "$REC_DIR/rec_1" ;;
stop) printf 'fixture' >"$REC_DIR/rec_1.mp4" ;;
esac""")
        output = self.root / "clip.mp4"
        result = game_io.clip_to(self.transport, output, 1, "none")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(output.read_bytes(), b"fixture")
        recorder.write_text("#!/bin/sh\nexit 0\n")
        result = game_io.clip_to(self.transport, output, 1, "none")
        self.assertEqual(result.returncode, 70)
        self.assertEqual(output.read_bytes(), b"fixture")

    def test_path_rejection(self):
        cli = Path(game_io.__file__).with_name("devtools")
        result = subprocess.run([cli, "--helper-dir", "relative", "probe"], capture_output=True)
        self.assertEqual(result.returncode, 2)
        self.assertIn(b"absolute", result.stderr)
