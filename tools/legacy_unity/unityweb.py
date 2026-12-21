# INPUT:  Raw .unity3d / UnityWeb bytes
# OUTPUT: Parsed package metadata and extracted member files
# POS:    Parameterized UnityWeb (LZMA) container reader for Web Player 3.x packages
# SPDX-License-Identifier: LicenseRef-Rudroid-NC-SourceShare-1.0
from __future__ import annotations

import lzma
import struct
from dataclasses import dataclass
from pathlib import Path
from typing import BinaryIO, Iterable, Mapping

UNITYWEB_MAGIC = b"UnityWeb\x00\x00\x00\x00"
LZMA_PROPS_PREFIX = b"\x5d\x00\x00"


@dataclass(frozen=True)
class UnityWebEntry:
    name: str
    offset: int
    size: int


@dataclass(frozen=True)
class UnityWebPackage:
    format_version: int
    web_version: str
    engine_version: str
    payload_offset: int
    entries: tuple[UnityWebEntry, ...]
    payload: bytes

    def member_names(self) -> list[str]:
        return [entry.name for entry in self.entries]

    def read_member(self, name: str) -> bytes:
        for entry in self.entries:
            if entry.name == name:
                end = entry.offset + entry.size
                if end > len(self.payload):
                    raise ValueError(f"Member extends past payload: {name}")
                return self.payload[entry.offset:end]
        raise KeyError(name)

    def extract_to(self, destination: Path, *, managed_subdir: str = "Managed") -> Mapping[str, Path]:
        destination.mkdir(parents=True, exist_ok=True)
        written: dict[str, Path] = {}
        for entry in self.entries:
            if Path(entry.name).name != entry.name:
                raise ValueError(f"Refusing member path with directories: {entry.name}")
            target_dir = destination / managed_subdir if entry.name.endswith(".dll") else destination
            target_dir.mkdir(parents=True, exist_ok=True)
            path = target_dir / entry.name
            path.write_bytes(self.read_member(entry.name))
            written[entry.name] = path
        return written


def _read_cstring(data: bytes, offset: int) -> tuple[str, int]:
    end = data.index(0, offset)
    return data[offset:end].decode("ascii"), end + 1


def read_unityweb_header(data: bytes) -> tuple[int, str, str] | None:
    """Parse the leading UnityWeb format byte and web/engine version strings without decompressing."""
    if not data.startswith(UNITYWEB_MAGIC) or len(data) <= len(UNITYWEB_MAGIC):
        return None
    try:
        format_version = data[len(UNITYWEB_MAGIC)]
        web_version, cursor = _read_cstring(data, len(UNITYWEB_MAGIC) + 1)
        engine_version, _ = _read_cstring(data, cursor)
    except (ValueError, UnicodeDecodeError):
        return None
    return format_version, web_version, engine_version


def detect_payload_offset(data: bytes, *, header_end: int) -> int:
    """Locate the LZMA payload that follows the UnityWeb text header."""
    search_from = max(header_end, 0)
    limit = min(len(data), search_from + 4096)
    cursor = search_from
    while cursor < limit:
        hit = data.find(LZMA_PROPS_PREFIX, cursor, limit)
        if hit < 0:
            break
        # Unity 3.x Web Player commonly uses dict size 0x800000 (props 5d 00 00 80 00).
        if hit + 5 <= len(data) and data[hit + 3:hit + 5] in (b"\x80\x00", b"\x00\x00"):
            return hit
        cursor = hit + 1
    raise ValueError("Unable to locate LZMA payload after UnityWeb header")


def parse_unityweb(data: bytes, *, payload_offset: int | None = None) -> UnityWebPackage:
    if not data.startswith(UNITYWEB_MAGIC):
        raise ValueError("Not a UnityWeb package")
    offset = len(UNITYWEB_MAGIC)
    format_version = data[offset]
    offset += 1
    web_version, offset = _read_cstring(data, offset)
    engine_version, offset = _read_cstring(data, offset)
    header_end = offset
    chosen = payload_offset if payload_offset is not None else detect_payload_offset(data, header_end=header_end)
    if chosen < header_end or chosen >= len(data):
        raise ValueError(f"Payload offset out of range: {chosen}")
    try:
        payload = lzma.decompress(data[chosen:])
    except lzma.LZMAError as exc:
        raise ValueError(f"LZMA decompress failed at offset {chosen}") from exc
    if len(payload) < 4:
        raise ValueError("Decompressed UnityWeb payload is truncated")
    count = int.from_bytes(payload[:4], "big")
    cursor = 4
    entries: list[UnityWebEntry] = []
    for _ in range(count):
        try:
            name_end = payload.index(0, cursor)
        except ValueError as exc:
            raise ValueError("Truncated UnityWeb member table") from exc
        name = payload[cursor:name_end].decode("ascii")
        if Path(name).name != name:
            raise ValueError(f"Refusing member path with directories: {name}")
        member_offset, size = struct.unpack_from(">II", payload, name_end + 1)
        if member_offset + size > len(payload):
            raise ValueError(f"Member bounds exceed payload: {name}")
        entries.append(UnityWebEntry(name=name, offset=member_offset, size=size))
        cursor = name_end + 9
    return UnityWebPackage(
        format_version=format_version,
        web_version=web_version,
        engine_version=engine_version,
        payload_offset=chosen,
        entries=tuple(entries),
        payload=payload,
    )


def open_unityweb(path: Path | str, *, payload_offset: int | None = None) -> UnityWebPackage:
    return parse_unityweb(Path(path).read_bytes(), payload_offset=payload_offset)


def write_synthetic_unityweb(
    members: Mapping[str, bytes],
    *,
    format_version: int = 3,
    web_version: str = "3.x.x",
    engine_version: str = "3.5.6f4",
    payload_pad: int = 0,
) -> bytes:
    """Build a minimal UnityWeb blob for tests. Not a full producer for real titles."""
    table = bytearray()
    table += len(members).to_bytes(4, "big")
    blob = bytearray()
    # Member payloads are stored after the table; offsets are relative to payload start.
    table_size = 4
    for name in members:
        table_size += len(name.encode("ascii")) + 1 + 8
    cursor = table_size
    for name, content in members.items():
        table += name.encode("ascii") + b"\x00"
        table += struct.pack(">II", cursor, len(content))
        blob += content
        cursor += len(content)
    payload = bytes(table) + bytes(blob)
    # Unity Web Player stores raw LZMA (FORMAT_ALONE), not XZ containers.
    compressed = lzma.compress(
        payload,
        format=lzma.FORMAT_ALONE,
        filters=[{"id": lzma.FILTER_LZMA1, "dict_size": 1 << 23}],
    )
    header = bytearray()
    header += UNITYWEB_MAGIC
    header += bytes([format_version])
    header += web_version.encode("ascii") + b"\x00"
    header += engine_version.encode("ascii") + b"\x00"
    header += b"\x00" * max(0, payload_pad)
    return bytes(header) + compressed
