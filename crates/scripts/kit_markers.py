#!/usr/bin/env python3
# INPUT:  kit member file bytes (ELF lib*.so / Mach-O lib*.dylib)
# OUTPUT:  TEST_BUILD_MARKERS, test_build_marker() and production_build_issue(): positive Release identity and diagnostic/test/training rejection
# POS:    Test-build marker check in deploy-select.py, same table as the loader's TEST_BUILD_MARKERS
"""Non-production markers shared by deploy-select.py and the loader.

`cargo test` unifies dev-dependency features (`android_elf_load/test-fixtures`)
into a target's cdylibs without changing the kit id, so a deploy from that dir
would otherwise be accepted. Members exporting any of these symbols are refused.
Keep the list identical to `TEST_BUILD_MARKERS` in `host/src/lib.rs`
(test_deploy_select.py checks it).

Only real exports count: ELF files are checked through their `.dynsym`
defined symbols, so the same name in rodata (the loader binary carries the
list as strings) or as an undefined import never matches. Mach-O symbol
names carry a leading `_`; they are matched as whole `\\0_<name>\\0` strings.
"""

from __future__ import annotations

from pathlib import Path

from linux_abi import elf_dynsym_exports as _elf_exports

TEST_BUILD_MARKERS = (
    "rudroid_test_build_marker",
    "rudroid_elf_image_chain_reset",
    "rudroid_debug_build_marker",
    "rudroid_sdl_diag_probes_marker",
    "rudroid_unity_diag_probes_marker",
)

MACHO_MAGICS = (
    b"\xcf\xfa\xed\xfe",
    b"\xfe\xed\xfa\xcf",
    b"\xce\xfa\xed\xfe",
    b"\xfe\xed\xfa\xce",
    b"\xca\xfe\xba\xbe",
)


def test_build_marker(path: Path) -> str | None:
    """The first non-production symbol `path` exports, if any."""
    data = path.read_bytes()
    if data[:4] == b"\x7fELF" and len(data) > 5:
        exports = _elf_exports(data)
        return next((m for m in TEST_BUILD_MARKERS if m in exports), None)
    if data[:4] in MACHO_MAGICS:
        return next(
            (m for m in TEST_BUILD_MARKERS if b"\0_" + m.encode("ascii") + b"\0" in data),
            None,
        )
    return None


def production_build_issue(data: bytes) -> str | None:
    """Reject diagnostics and old kit images without positive Release evidence."""
    release = "rudroid_release_build_marker"
    if data[:4] == b"\x7fELF":
        if len(data) <= 5:
            return "missing " + release
        exports = _elf_exports(data)
        issue = next((m for m in TEST_BUILD_MARKERS if m in exports), None)
        if issue:
            return issue
        return None if release in exports else "missing " + release
    if data[:4] in MACHO_MAGICS:
        issue = next(
            (m for m in TEST_BUILD_MARKERS if b"\0_" + m.encode("ascii") + b"\0" in data),
            None,
        )
        if issue:
            return issue
        return None if b"\0_" + release.encode() + b"\0" in data else "missing " + release
    return "not an ELF/Mach-O production artifact"
