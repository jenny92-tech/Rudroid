# INPUT:  Synthetic ARM64 ELF and layer descriptor with varied source modes.
# OUTPUT:  Reproducible Je-Wine component and fail-closed input selection checks.
# POS:    Covers the Pack archive to Wine catalog boundary without a driver or game.
import hashlib
import json
from pathlib import Path
import runpy
import tempfile
import unittest

PROJECT = Path(__file__).resolve().parents[1]
builder = runpy.run_path(str(PROJECT / "src/scripts/build-runtime.py"))


from test_linux_abi import elf_bytes


class ComponentTests(unittest.TestCase):
    def test_checked_pair_has_stable_install_modes(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            library = root / "libVkLayer_window_system_integration.so"
            manifest = root / "VkLayer_window_system_integration.json"
            library.write_bytes(elf_bytes(version="GLIBC_2.30"))
            manifest.write_text(json.dumps({"layer": {"library_path": "./" + library.name}}))
            sources = json.loads((PROJECT / "runtime-sources.json").read_text())
            record = next(item for item in sources["components"] if item["name"] == "vulkan-wsi-layer")
            record["baseline_binary_sha256"] = hashlib.sha256(library.read_bytes()).hexdigest()
            sources["wsi_manifest_sha256"] = hashlib.sha256(manifest.read_bytes()).hexdigest()
            files = builder["verified_wsi"](root, sources)
            original = builder["build_wsi"](files, root / "a")
            library.chmod(0o755)
            manifest.chmod(0o755)
            self.assertEqual(original, builder["build_wsi"](files, root / "b"))
            manifest.write_text(manifest.read_text() + " ")
            with self.assertRaises(ValueError):
                builder["verified_wsi"](root, sources)
            manifest.write_text(manifest.read_text().rstrip())
            for bad in (elf_bytes(version="GLIBC_2.31"), library.read_bytes()[:20]):
                library.write_bytes(bad)
                record["baseline_binary_sha256"] = hashlib.sha256(bad).hexdigest()
                with self.assertRaises(ValueError):
                    builder["verified_wsi"](root, sources)
