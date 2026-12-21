"""Run the host-only display fixtures during ordinary test discovery."""
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest


TESTS = Path(__file__).resolve().parent
NVN = TESTS.parents[2] / "gfx/nvn/include"


@unittest.skipUnless(shutil.which("cc"), "host C compiler required")
class DisplayPolicyTests(unittest.TestCase):
    def run_fixture(self, fixture):
        with tempfile.TemporaryDirectory() as folder:
            program = Path(folder) / fixture
            subprocess.run([
                "cc", "-std=gnu11", "-Wall", "-Wextra", "-Werror",
                "-DDM_LINUX_HOST", "-I", NVN, TESTS / (fixture + ".c"), "-o", program,
            ], check=True)
            subprocess.run([program], check=True)

    def test_resolution_policy(self):
        self.run_fixture("resolution_policy")

    def test_handheld_targets(self):
        self.run_fixture("handheld_targets")
