#!/usr/bin/env python3
# INPUT: A private full-code shader_index.bin from the Vulkan shader pack.
# OUTPUT: Compact lookup hints for the same immutable index.
# POS: Offline. Runtime still compares the live control and code bytes.
"""Precompute lookups so the full shader index can stay file-backed and cold."""
import argparse
import hashlib
import json
from pathlib import Path
import struct

INDEX_MAGIC = 0x494B5644
LOOKUP_MAGIC = b'DMVKHNT1'
CONTROL_LENGTHS = {14: 0x848, 15: 0x850, 16: 0x880}


def make_lookup(index):
    if not 12 <= len(index) <= 128 * 1024**2:
        raise ValueError('invalid shader index size')
    magic, version, count = struct.unpack_from('<3I', index)
    if (magic, version) != (INDEX_MAGIC, 2) or not 0 < count <= 1_000_000:
        raise ValueError('expected a full-code v2 shader index')
    # Store hints in source order to preserve first-match semantics.
    # The compact table can be validated without reading every archive page.
    lookup = bytearray(struct.pack('<8sII', LOOKUP_MAGIC, len(index), count))
    cursor = 12
    for _ in range(count):
        if cursor + 24 + 0x880 > len(index):
            raise ValueError('truncated shader record')
        stage, size = struct.unpack_from('<II', index, cursor + 16)
        control = index[cursor + 24:cursor + 24 + 0x880]
        code_at = cursor + 24 + 0x880
        end = code_at + size
        control_magic, major, minor = struct.unpack_from('<III', control)
        length = CONTROL_LENGTHS.get(minor)
        if (stage not in (0, 1, 5) or not 0 < size <= 16 * 1024**2 or end > len(index) or
                (control_magic, major) != (0x98761234, 1) or length is None or
                struct.unpack_from('<I', control, 0x20)[0] != length or any(control[length:]) or
                struct.unpack_from('<I', control, 0x704)[0] != size or
                struct.unpack_from('<I', control, 0x714)[0] != stage):
            raise ValueError('invalid shader identity record')
        code = index[code_at:end]
        if hashlib.sha256(control + code).hexdigest()[:16].encode() != index[cursor:cursor + 16]:
            raise ValueError('shader key differs from full control and code identity')
        value = 14695981039346656037 ^ stage
        for byte in control[:length] + code:
            value = ((value ^ byte) * 1099511628211) & ((1 << 64) - 1)
        lookup.extend(struct.pack('<QII', value, cursor, size))
        cursor = end
    if cursor != len(index):
        raise ValueError('trailing shader index bytes')
    return lookup


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('index', type=Path)
    parser.add_argument('output', type=Path)
    args = parser.parse_args()
    index = args.index.read_bytes()
    lookup = make_lookup(index)
    with args.output.open('xb') as stream:
        stream.write(lookup)
    print(json.dumps({'index_sha256': hashlib.sha256(index).hexdigest(),
                      'lookup_sha256': hashlib.sha256(lookup).hexdigest(),
                      'entries': (len(lookup) - 16) // 16, 'bytes': len(lookup)}))
