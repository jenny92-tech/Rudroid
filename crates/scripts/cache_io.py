#!/usr/bin/env python3
# INPUT:  Cache paths, byte payloads and Debian ar archives (.deb)
# OUTPUT: Shared SHA-256, symlink-ancestor guard, atomic write and .deb data.tar reader
# POS:    Common I/O primitives shared by crates/scripts/*-input.py and wine_loader build-runtime.py
"""Verified cache I/O helpers shared across build input scripts."""
from __future__ import annotations

import hashlib
import os
from pathlib import Path
import tempfile


def sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def digest(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as source:
        for block in iter(lambda: source.read(1024 * 1024), b""):
            h.update(block)
    return h.hexdigest()


def no_link_ancestors(path: Path) -> None:
    for item in (path.absolute(), *path.absolute().parents):
        if item.is_symlink():
            raise ValueError("cache path contains a symlink: " + str(item))


def atomic_write_bytes(path: Path, data: bytes) -> None:
    no_link_ancestors(path)
    path.parent.mkdir(parents=True, exist_ok=True)
    fd, temp = tempfile.mkstemp(prefix=".tmp-", dir=path.parent)
    try:
        with os.fdopen(fd, "wb") as stream:
            stream.write(data)
            stream.flush()
            os.fsync(stream.fileno())
        os.replace(temp, path)
    except BaseException:
        Path(temp).unlink(missing_ok=True)
        raise


def atomic_write_text(path: Path, text: str) -> None:
    atomic_write_bytes(path, text.encode("utf-8"))


def deb_data_tar(data: bytes) -> bytes:
    """Return the raw data.tar* member from a Debian .deb ar container without executing scripts."""
    if not data.startswith(b"!<arch>\n"):
        raise ValueError("invalid Debian archive header")
    offset = 8
    while offset + 60 <= len(data):
        header = data[offset:offset + 60]
        try:
            size = int(header[48:58].decode("ascii").strip())
        except ValueError as error:
            raise ValueError("invalid Debian archive member") from error
        if size < 0 or offset + 60 + size > len(data) or header[58:60] != b"`\n":
            raise ValueError("invalid Debian archive member")
        body = data[offset + 60:offset + 60 + size]
        offset += 60 + size + size % 2
        name = header[:16].decode("ascii", "replace").strip().rstrip("/")
        if name.startswith("data.tar"):
            return body
    raise ValueError("Debian archive missing data archive")
