# INPUT: Process-local wrapper and a stand-in for the stock driver checksum.
# OUTPUT: ICD selection and fall-through assertions without loading a driver.
# POS: Host regression for opt-in Vulkan BC handling on mixed firmware.
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest


STOCK = "/usr/share/vulkan/icd.d/rk_vk.json"
OTHER = "/other/vendor.json"
VERIFIED = "RUDROID_MALI_G24_BC_VERIFIED"
ROOT = Path(__file__).resolve().parents[1]
ICD = "rudroid_mali_g24_bc.json"


class LauncherTest(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve() / "game with spaces"
        self.root.mkdir()
        self.wrapper = self.root / "run-g24-bc.sh"
        shutil.copy2(ROOT / self.wrapper.name, self.wrapper)
        shutil.copy2(ROOT / ICD, self.root / ICD)
        self.library = self.root / "librudroid_mali_g24_bc.so"
        self.library.write_text("fixture")
        self.assertEqual(json.loads((self.root / ICD).read_text())["ICD"]["library_path"],
                         "./" + self.library.name)
        check = self.root / "sha256sum"
        check.write_text("""#!/bin/sh
[ "$1" = -c ] && [ "$2" = - ] || exit 2
IFS= read -r expected
[ "$expected" = "d8128b4b7bdc21c5293253a55fb7fc63eecd772a208d2598c5488e4dd523bcfc  /usr/lib/libmali.so.1.9.0" ] || exit 3
exit "$FIXTURE_SHA_RESULT"
""")
        check.chmod(0o755)

    def run_child(self, *, checksum=0, **variables):
        env = dict(variables, PATH=str(self.root) + os.pathsep + os.environ["PATH"],
                   VK_LAYER_PATH="private WSI", FIXTURE_SHA_RESULT=str(checksum))
        env[VERIFIED] = "stale"
        result = subprocess.run(
            ["/bin/sh", self.wrapper, sys.executable, "-c",
             "import json,os,sys; print(json.dumps([dict(os.environ),sys.argv[1:]])); sys.exit(17)",
             "中文 path", "literal $arg"], env=env, capture_output=True, text=True,
        )
        self.assertEqual(result.returncode, 17, result.stderr)
        actual, args = json.loads(result.stdout)
        self.assertEqual(args, ["中文 path", "literal $arg"])
        self.assertEqual(actual["VK_LAYER_PATH"], "private WSI")
        return {k: v for k, v in actual.items() if k == VERIFIED or k.startswith("VK_") and k != "VK_LAYER_PATH"}

    def test_exact_driver_defaults_and_explicit_stock(self):
        for env in ({}, {"VK_DRIVER_FILES": STOCK}, {"VK_ICD_FILENAMES": STOCK},
                    {"VK_DRIVER_FILES": STOCK, "VK_ICD_FILENAMES": STOCK}):
            with self.subTest(env=env):
                self.assertEqual(self.run_child(**env), {
                    VERIFIED: "1", "VK_DRIVER_FILES": str(self.root / ICD),
                    "VK_ICD_FILENAMES": str(self.root / ICD),
                })

    def test_explicit_other_driver_or_additive_list_is_preserved(self):
        for env in ({"VK_DRIVER_FILES": OTHER}, {"VK_ICD_FILENAMES": OTHER},
                    {"VK_DRIVER_FILES": STOCK, "VK_ICD_FILENAMES": OTHER},
                    {"VK_DRIVER_FILES": OTHER, "VK_ICD_FILENAMES": STOCK},
                    {"VK_DRIVER_FILES": STOCK + ":" + OTHER}, {"VK_ADD_DRIVER_FILES": OTHER},
                    {"VK_LOADER_DRIVERS_SELECT": "*other*"}, {"VK_LOADER_DRIVERS_DISABLE": "*rk*"}):
            with self.subTest(env=env):
                self.assertEqual(self.run_child(**env), env)

    def test_unverified_or_incomplete_bundle_never_inherits_stale_verification(self):
        self.assertEqual(self.run_child(checksum=1, VK_ICD_FILENAMES=STOCK), {"VK_ICD_FILENAMES": STOCK})
        for path in (self.library, self.root / ICD):
            with self.subTest(path=path):
                original = path.read_bytes()
                path.unlink()
                self.assertEqual(self.run_child(), {})
                path.write_bytes(b"")
                self.assertEqual(self.run_child(), {})
                path.write_bytes(original)


if __name__ == "__main__":
    unittest.main()
