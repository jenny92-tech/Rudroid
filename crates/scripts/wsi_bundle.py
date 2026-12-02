# INPUT:  Explicit directory containing a private Wayland WSI library and descriptor.
# OUTPUT:  Validated paths to the relocatable manifest and little-endian ARM64 ELF.
# POS:    Shared structural check before NX and Je-Wine apply their own provenance rules.
# SPDX-License-Identifier: MIT
# Adapted from nx_loader/dm/linux/package_runtime.py. See ../project/nx_loader/LICENSE.
import json
from pathlib import Path

MANIFEST = "VkLayer_window_system_integration.json"
LIBRARY = "libVkLayer_window_system_integration.so"


def wsi_files(directory):
    directory = Path(directory)
    manifest, library = directory / MANIFEST, directory / LIBRARY
    for path in (manifest, library):
        if path.is_symlink() or not path.is_file():
            raise ValueError("missing regular WSI input: " + str(path))
    if json.loads(manifest.read_text())["layer"]["library_path"] != "./" + LIBRARY:
        raise ValueError("WSI manifest must use the bundled relative library")
    with library.open("rb") as stream:
        header = stream.read(20)
    if len(header) != 20 or header[:6] != bytes.fromhex("7f454c460201") or int.from_bytes(header[18:20], "little") != 183:
        raise ValueError("requires an ARM64 Linux WSI library")
    return manifest, library
