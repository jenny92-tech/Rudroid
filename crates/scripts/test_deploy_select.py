#!/usr/bin/env python3
# INPUT:  deploy-select.py, kit_markers.py, Python unittest, temporary build and deploy dirs
# OUTPUT:  Regression test results for deploy selection, kit manifests and test-build markers (ELF .dynsym / Mach-O)
# POS:    Verifies that duplicate/case-conflicting members, manifest path validation, partial-failure records and test-build rejection do not corrupt a deployment
import json
import os
from pathlib import Path
import re
import struct
import subprocess
import sys
import tempfile
import unittest

SCRIPTS = Path(__file__).resolve().parent
DEPLOY = SCRIPTS / "deploy-select.py"
MANIFEST = ".deploy-select-manifest.json"
KIT_ID = b"rust-kit-0123456789abcdef"

sys.path.insert(0, str(SCRIPTS))
from kit_markers import TEST_BUILD_MARKERS, test_build_marker  # noqa: E402

MARKER = TEST_BUILD_MARKERS[1]


def elf_bytes(symbols=(), rodata=b""):
    """Minimal little-endian ELF64: section headers [null, .dynstr, .dynsym,
    .rodata]; `symbols` are (name, defined) pairs in .dynsym."""
    symbols = tuple(symbols) + (("rudroid_release_build_marker", True),)
    dynstr = b"\0"
    entries = [struct.pack("<IBBHQQ", 0, 0, 0, 0, 0, 0)]
    for name, defined in symbols:
        entries.append(struct.pack("<IBBHQQ", len(dynstr), 0x12, 0, 3 if defined else 0, 0, 0))
        dynstr += name.encode() + b"\0"
    dynsym = b"".join(entries)
    body = dynstr + dynsym + rodata
    dynstr_off = 64
    dynsym_off = dynstr_off + len(dynstr)
    rodata_off = dynsym_off + len(dynsym)
    shoff = 64 + len(body)
    header = b"\x7fELF" + bytes([2, 1, 1]) + bytes(9)
    header += struct.pack("<HHIQQQIHHHHHH", 3, 183, 1, 0, 0, shoff, 0, 64, 0, 0, 64, 4, 0)
    sections = [
        struct.pack("<IIQQQQIIQQ", 0, 0, 0, 0, 0, 0, 0, 0, 0, 0),
        struct.pack("<IIQQQQIIQQ", 0, 3, 0, 0, dynstr_off, len(dynstr), 0, 0, 1, 0),
        struct.pack("<IIQQQQIIQQ", 0, 11, 0, 0, dynsym_off, len(dynsym), 1, 1, 8, 24),
        struct.pack("<IIQQQQIIQQ", 0, 1, 0, 0, rodata_off, len(rodata), 0, 0, 1, 0),
    ]
    return header + body + b"".join(sections)


class DeploySelectionTests(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory(prefix="rudroid-deploy-test-")
        self.root = Path(self._tmp.name)
        self.build = self.root / "build"
        self.dest = self.root / "kit"
        self.build.mkdir()
        self.dest.mkdir()
        for cap in ("android_base", "platform_log_stderr", "sdk_xlua"):
            (self.build / f"lib{cap}.so").write_bytes(elf_bytes(rodata=cap.encode() + KIT_ID))
        (self.dest / "config.toml").write_text("user data")

    def tearDown(self):
        self._tmp.cleanup()

    def deploy(self, *args):
        command = [sys.executable, str(DEPLOY), "--build", str(self.build), "--dest", str(self.dest)]
        return subprocess.run(command + list(args), capture_output=True, text=True)

    def manifest(self):
        return json.loads((self.dest / MANIFEST).read_text())

    def members(self):
        return sorted(p.name for p in self.dest.iterdir() if p.suffix == ".so")

    def test_duplicate_cli_and_profile_members_preserve_managed_selection(self):
        profile = self.root / "selection.txt"
        profile.write_text("android_base\nplatform_log_stderr\nandroid_base\n")
        result = self.deploy("android_base", "--from-profile", str(profile))
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.manifest()["ids"], ["android_base", "platform_log_stderr"])
        self.assertEqual(self.manifest()["managed"], ["libandroid_base.so", "libplatform_log_stderr.so"])
        result = self.deploy("android_base", "android_base")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertFalse((self.dest / "libplatform_log_stderr.so").exists())
        self.assertEqual((self.dest / "libandroid_base.so").read_bytes(), elf_bytes(rodata=b"android_base" + KIT_ID))
        self.assertEqual((self.dest / "config.toml").read_text(), "user data")
        self.assertEqual(self.manifest()["ids"], ["android_base"])
        self.assertEqual([p.name for p in self.dest.iterdir() if p.name.endswith(".tmp")], [])

    def test_case_variant_ids_are_refused_before_touching_dest(self):
        result = self.deploy("android_base", "Android_base")
        self.assertEqual(result.returncode, 2, result.stderr)
        self.assertIn("differ only in case", result.stderr)
        self.assertEqual(self.members(), [])
        self.assertFalse((self.dest / MANIFEST).exists())

    def test_ids_resolve_case_exactly(self):
        # A case-insensitive build dir must not resolve `Android_base` to
        # `libandroid_base.so` (it would deploy `libAndroid_base.so`).
        result = self.deploy("Android_base")
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn("Android_base", result.stderr)
        self.assertEqual(self.members(), [])

    def test_ids_with_path_components_are_refused(self):
        result = self.deploy("../escape")
        self.assertEqual(result.returncode, 2, result.stderr)
        self.assertEqual(self.members(), [])

    def test_manifest_entries_outside_dest_are_never_deleted(self):
        victim = self.root / "outside" / "victim.txt"
        victim.parent.mkdir()
        victim.write_text("keep me")
        (self.dest / MANIFEST).write_text(
            json.dumps({"format": 1, "managed": ["../outside/victim.txt"], "ids": [], "loader": None})
        )
        result = self.deploy("android_base")
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn("outside the deploy dir", result.stderr)
        self.assertEqual(victim.read_text(), "keep me")
        self.assertEqual(self.members(), [])

    def test_corrupt_manifest_is_refused_not_treated_as_legacy(self):
        self.assertEqual(self.deploy("android_base", "sdk_xlua").returncode, 0)
        (self.dest / MANIFEST).write_text('{"format": 1, "managed": [')
        result = self.deploy("android_base")
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn("cannot read deploy manifest", result.stderr)
        self.assertEqual(self.members(), ["libandroid_base.so", "libsdk_xlua.so"])

    def test_failed_move_records_what_is_on_disk(self):
        self.assertEqual(self.deploy("sdk_xlua").returncode, 0)
        # A non-empty directory where the second member goes: its rename
        # fails after the first member is already in place.
        blocker = self.dest / "libplatform_log_stderr.so"
        blocker.mkdir()
        (blocker / "occupied").write_text("x")
        result = self.deploy("android_base", "platform_log_stderr")
        self.assertEqual(result.returncode, 1, result.stderr)
        managed = self.manifest()["managed"]
        self.assertIn("libandroid_base.so", managed, "placed member must stay tracked")
        self.assertIn("libsdk_xlua.so", managed, "unremoved stale member must stay tracked")
        self.assertNotIn("libplatform_log_stderr.so", managed, "never placed, never claimed")
        # The next deploy cleans both up.
        (blocker / "occupied").unlink()
        blocker.rmdir()
        result = self.deploy("platform_log_stderr")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.members(), ["libplatform_log_stderr.so"])
        self.assertEqual(self.manifest()["managed"], ["libplatform_log_stderr.so"])

    def test_unremovable_stale_member_stays_managed(self):
        self.assertEqual(self.deploy("android_base").returncode, 0)
        manifest = self.manifest()
        manifest["managed"].append("libold.so")
        (self.dest / MANIFEST).write_text(json.dumps(manifest))
        stale = self.dest / "libold.so"
        stale.mkdir()
        (stale / "occupied").write_text("x")
        result = self.deploy("android_base")
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertEqual(self.manifest()["managed"], ["libandroid_base.so", "libold.so"])

    def test_test_feature_artifacts_are_refused(self):
        (self.build / "libandroid_elf_load.so").write_bytes(
            elf_bytes([("rudroid_elf_exec_load", True), (MARKER, True)], KIT_ID)
        )
        result = self.deploy("android_base", "android_elf_load")
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn("production Release identity", result.stderr)
        self.assertEqual(self.members(), [])

    def test_marker_detection_only_counts_real_exports(self):
        path = self.root / "probe.so"
        macho = b"\xcf\xfa\xed\xfe" + bytes(28)
        cases = [
            (elf_bytes([(MARKER, True)]), MARKER),
            # The loader binary carries the names as rodata strings.
            (elf_bytes([("main", True)], b"\0" + MARKER.encode() + b"\0"), None),
            # An undefined import of the name is not an export.
            (elf_bytes([(MARKER, False)]), None),
            (elf_bytes([(MARKER + "_x", True)]), None),
            # Mach-O names carry a leading underscore.
            (macho + b"\0_" + MARKER.encode() + b"\0", MARKER),
            (macho + b"\0_" + MARKER.encode() + b"_x\0", None),
            (b"not a binary \0" + MARKER.encode() + b"\0", None),
        ]
        for data, expected in cases:
            path.write_bytes(data)
            self.assertEqual(test_build_marker(path), expected, data[:8])
        (self.build / "libandroid_elf_load.dylib").write_bytes(cases[4][0])
        result = self.deploy("android_elf_load")
        self.assertEqual(result.returncode, 1, "a Mach-O test build is refused too")

    def test_deploy_records_kit_id_sha256_and_abi_and_refuses_mixed_kit(self):
        for cap in ("android_base", "android_elf_load"):
            (self.build / f"lib{cap}.so").write_bytes(elf_bytes([("x", True)], KIT_ID))
        abi_report = self.root / "linux-abi.json"
        result = self.deploy("android_base", "android_elf_load", "--abi-report", str(abi_report))
        self.assertEqual(result.returncode, 0, result.stderr)
        manifest = self.manifest()
        self.assertEqual(manifest["kit_id"], KIT_ID.decode())
        self.assertEqual(sorted(manifest["sha256"]), ["libandroid_base.so", "libandroid_elf_load.so"])
        self.assertEqual(manifest["linux_abi"]["glibc_ceiling"], "2.28")
        self.assertTrue(abi_report.is_file())
        # Mixed kit id is rejected before touching destination.
        (self.build / "libandroid_elf_load.so").write_bytes(
            elf_bytes([("x", True)], b"rust-kit-fedcba9876543210")
        )
        mixed = self.deploy("android_base", "android_elf_load")
        self.assertEqual(mixed.returncode, 1, mixed.stderr)
        self.assertIn("mixed-kit", mixed.stderr)

    def test_only_jeloader_is_a_release_entry(self):
        old = ("rudroid", "rudroid-loader", "unityloader", "rudroid-unity-loader",
               "rod", "rrd", "ldr", "rld")
        for name in old:
            (self.build / name).write_bytes(elf_bytes(rodata=KIT_ID))
        result = self.deploy("android_base", "--include-loader")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("jeloader", result.stderr)
        self.assertFalse((self.dest / MANIFEST).exists())
        (self.build / "jeloader").write_bytes(elf_bytes(rodata=KIT_ID))
        result = self.deploy("android_base", "--include-loader")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.manifest()["loader"], "jeloader")
        self.assertFalse(set(old).intersection(p.name for p in self.dest.iterdir()))

    def test_all_missing_partial_and_multiple_ids_never_replace_the_last_kit(self):
        base = self.build / "libandroid_base.so"
        loader = self.build / "jeloader"
        loader.write_bytes(elf_bytes(rodata=KIT_ID))
        self.assertEqual(self.deploy("android_base", "--include-loader").returncode, 0)
        before = {p.name: p.read_bytes() for p in self.dest.iterdir()}
        for cap_id, loader_id in ((b"", b""), (b"", KIT_ID), (KIT_ID, b""),
                                  (KIT_ID + b"\0rust-kit-1111111111111111", KIT_ID)):
            with self.subTest(cap=cap_id, loader=loader_id):
                base.write_bytes(elf_bytes(rodata=cap_id))
                loader.write_bytes(elf_bytes(rodata=loader_id))
                failed = self.deploy("android_base", "--include-loader")
                self.assertEqual(failed.returncode, 1, failed.stderr)
                self.assertIn("kit", failed.stderr)
                self.assertEqual(before, {p.name: p.read_bytes() for p in self.dest.iterdir()})

    def test_single_member_needs_an_id_but_repeated_copies_of_one_id_are_valid(self):
        loader = self.build / "jeloader"
        loader.write_bytes(elf_bytes())
        self.assertEqual(self.deploy("--include-loader").returncode, 1)
        self.assertFalse((self.dest / MANIFEST).exists())
        ci = KIT_ID + b"-ci-build.17"
        loader.write_bytes(elf_bytes(rodata=ci + b"\0" + ci))
        self.assertEqual(self.deploy("--include-loader").returncode, 0)
        self.assertEqual(self.manifest()["kit_id"], ci.decode())
        self.assertEqual(self.deploy("--include-loader", "android_base").returncode, 1)

    def test_source_links_and_mislabeled_platforms_cannot_be_published(self):
        cap = self.build / "libandroid_base.so"
        saved = self.root / "source"
        cap.rename(saved)
        cap.symlink_to(saved)
        self.assertEqual(self.deploy("android_base").returncode, 1)
        cap.unlink()
        cap.write_bytes(b"\xcf\xfa\xed\xfe" + bytes(28) + b"\0_rudroid_release_build_marker\0")
        self.assertEqual(self.deploy("android_base").returncode, 1)
        self.assertFalse((self.dest / MANIFEST).exists())

    def test_macho_only_keeps_its_own_contract_and_cannot_mix_with_linux(self):
        data = b"\xcf\xfa\xed\xfe" + bytes(28) + b"\0_rudroid_release_build_marker\0"
        (self.build / "libnative.dylib").write_bytes(data)
        self.assertEqual(self.deploy("native").returncode, 0)
        (self.build / "libnative.dylib").write_bytes(data + KIT_ID)
        self.assertEqual(self.deploy("native", "android_base").returncode, 1)

    def test_reselect_audits_canonical_names_and_bytes_again(self):
        source = self.build / "librudroid_android_reply_catalog.so"
        source.write_bytes(elf_bytes(rodata=KIT_ID))
        self.assertEqual(self.deploy("android_base", "reply_catalog").returncode, 0)
        selected = self.dest
        self.build, self.dest = selected, self.root / "next"
        result = self.deploy("reply_catalog")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.members(), ["libreply_catalog.so"])
        before = self.manifest()
        canonical = selected / "libreply_catalog.so"
        original = canonical.read_bytes()
        canonical.write_bytes(original + b"drift")
        failed = self.deploy("reply_catalog")
        self.assertEqual(failed.returncode, 1)
        self.assertIn("sha256", failed.stderr)
        self.assertEqual(self.manifest(), before)
        canonical.write_bytes(original)
        (selected / MANIFEST).write_text("{}")
        self.assertEqual(self.deploy("reply_catalog").returncode, 1)

    def test_abi_ceiling_cannot_be_relaxed_for_kit(self):
        self.assertNotEqual(self.deploy("android_base", "--max-glibc", "2.30").returncode, 0)
        self.assertFalse((self.dest / MANIFEST).exists())

    def test_markers_match_the_loader_list(self):
        source = (SCRIPTS.parent / "host/src/lib.rs").read_text()
        block = re.search(r"TEST_BUILD_MARKERS: \[&str; \d+\] =\s*\[(.*?)\];", source, re.S)
        self.assertIsNotNone(block)
        self.assertEqual(tuple(re.findall(r'"([^"]+)"', block.group(1))), TEST_BUILD_MARKERS)

    def test_debug_builds_are_refused_even_if_renamed_into_a_release_directory(self):
        marker = "rudroid_debug_build_marker"
        (self.build / "libandroid_base.so").write_bytes(elf_bytes([(marker, True)], KIT_ID))
        result = self.deploy("android_base")
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn(marker, result.stderr)
        self.assertEqual(self.members(), [])

    def test_old_kit_without_positive_release_evidence_is_refused(self):
        data = elf_bytes((), KIT_ID)
        marker = b"rudroid_release_build_marker"
        data = data.replace(marker, b"old_profile".ljust(len(marker), b"_"))
        (self.build / "libandroid_base.so").write_bytes(data)
        result = self.deploy("android_base")
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn("missing rudroid_release_build_marker", result.stderr)
        self.assertEqual(self.members(), [])

    def test_unconfigured_and_unrecognized_artifacts_also_fail_closed(self):
        marker = b"rudroid_release_build_marker"
        old = elf_bytes((), b"unconfigured-rust-kit").replace(marker, b"old_profile".ljust(len(marker), b"_"))
        for data in (old, b"not a native artifact", b"\x7fELF"):
            (self.build / "libandroid_base.so").write_bytes(data)
            result = self.deploy("android_base")
            self.assertEqual(result.returncode, 1, result.stderr)
            self.assertEqual(self.members(), [])

    def test_docker_profile_defaults_release_and_debug_requires_explicit_choice(self):
        binary = self.root / "bin"
        binary.mkdir()
        docker = binary / "docker"
        docker.write_text('''#!/bin/sh
case "$1" in
  image) printf '%s\\n' linux/arm64 ;;
  ps) : ;;
  run) printf '%s\\n' "$@" > "$RUDROID_TEST_DOCKER_CAPTURE" ;;
  *) exit 99 ;;
esac
''')
        docker.chmod(0o755)
        record = self.root / "docker-arguments"
        environment = dict(os.environ, PATH=str(binary) + os.pathsep + os.environ['PATH'],
                           RUDROID_TEST_DOCKER_CAPTURE=str(record))
        for options, release in (([], True), (["--release"], True), (["--debug"], False)):
            result = subprocess.run(['bash', str(SCRIPTS/'docker-rust.sh'), 'check', *options,
                                     '--', '-p', 'rudroid-common'], env=environment,
                                    capture_output=True, text=True)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual('--release' in record.read_text().splitlines(), release)
        for options in (("--debug", "--release"), ("--release", "--debug")):
            result = subprocess.run(['bash', str(SCRIPTS/'docker-rust.sh'), 'check', *options],
                                    env=environment, capture_output=True, text=True)
            self.assertEqual(result.returncode, 2, result.stderr)


if __name__ == "__main__":
    unittest.main()
