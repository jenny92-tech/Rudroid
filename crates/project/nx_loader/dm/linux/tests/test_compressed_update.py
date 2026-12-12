# INPUT: Local host C compiler and synthetic compressed mip fixtures.
# OUTPUT: Portable BC decoder and sparse update regression results.
# POS: Part of ordinary NX test discovery. No GPU, game or encoder needed.
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest


LINUX = Path(__file__).resolve().parents[1]


@unittest.skipUnless(shutil.which("cc"), "host C compiler required for BC tests")
class CompressedUpdateTests(unittest.TestCase):
    def test_decoder_and_sparse_uploads_on_both_char_defaults(self):
        with tempfile.TemporaryDirectory() as tmp:
            for signedness in ("signed", "unsigned"):
                with self.subTest(char=signedness):
                    binary = Path(tmp) / signedness
                    subprocess.run([
                        "cc", "-std=gnu11", "-O1", f"-f{signedness}-char",
                        "-fsanitize=undefined", "-fno-sanitize-recover=all",
                        "tests/compressed_update.c", "../gfx/tex/nvn_bcdec.c",
                        "-lm", "-o", binary,
                    ], cwd=LINUX, check=True, timeout=60)
                    result = subprocess.run([binary], capture_output=True, text=True, timeout=60)
                    self.assertEqual(result.returncode, 0, result.stderr)
                    self.assertIn("COMPRESSED_UPDATE_OK", result.stdout)
                    self.assertIn("formats=16", result.stdout)


if __name__ == "__main__":
    unittest.main()
