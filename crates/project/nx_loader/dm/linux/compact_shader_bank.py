#!/usr/bin/env python3
"""Compact byte-identical programs in the reviewed D2R Switch SHAD v3 layout."""

import argparse
import hashlib
import json
from pathlib import Path
import struct


HEADER = struct.Struct('<4s4sIIIII')
WORD = struct.Struct('<I')
UNSET = 0xffffffff


def read_header(data, offset):
    if offset < 0 or offset + HEADER.size > len(data):
        raise ValueError('truncated shader bank header')
    header = HEADER.unpack_from(data, offset)
    if header[-1] < HEADER.size or offset + header[-1] > len(data):
        raise ValueError('shader bank section outside file')
    return header


def program_table(data):
    if read_header(data, 0) != (b'SHAD', b'SHAD', 3, UNSET, 28, 28, len(data)):
        raise ValueError('requires the reviewed SHAD v3 header')
    position = HEADER.size
    for tag in (b'TXT[', b'SYM['):
        section = read_header(data, position)
        if section[:2] != (tag, tag) or section[4] != HEADER.size:
            raise ValueError(f'unreviewed shader section at {position:#x}')
        position += section[-1]
    model = read_header(data, position)
    if model != (b'SHMD', b'/\0\0\0', 1, UNSET, 28, 28, len(data)-position):
        raise ValueError('requires one Switch shader model')
    variants = position+HEADER.size
    params = read_header(data, variants)
    count = params[2]
    if not count or params != (b'PRM[', b'PRM[', count, UNSET, 28, 28+4*count, len(data)-variants):
        raise ValueError('unreviewed variant offset table')
    table = variants+HEADER.size
    body = table+4*count
    if body >= len(data):
        raise ValueError('variant table has no program data')
    offsets = struct.unpack_from(f'<{count}I', data, table)
    return position, variants, table, body, offsets


def compact_shader_bank(data):
    model, variants, table, body, offsets = program_table(data)
    # Require the original, contiguous representation. Each BTC record has
    # its own length. The PRM entries address it relative to the payload base.
    # Preserve every variant index and every byte of its selected record.
    compact = bytearray(data[:body])
    locations = {}
    expected = body
    for index, offset in enumerate(offsets):
        start = body+offset
        if start != expected:
            raise ValueError(f'original shader variant {index} is not contiguous')
        tag, repeated, version, payload, head, entry, length = read_header(data, start)
        if (tag, repeated, version, head, entry) != (b'BTCD', b'BTCD', 1, 36, 36) or payload+head != length:
            raise ValueError(f'unreviewed Switch program record at {start:#x}')
        expected = start+length
        record = data[start:expected]
        target = locations.get(record)
        if target is None:
            target = len(compact)-body
            locations[record] = target
            compact.extend(record)
        WORD.pack_into(compact, table+index*4, target)
    if expected != len(data):
        raise ValueError('extra data after the last program record')
    for section in (0, model, variants):
        WORD.pack_into(compact, section+24, len(compact)-section)

    _, _, _, new_body, new_offsets = program_table(compact)
    for src, dst in zip(offsets, new_offsets):
        size = WORD.unpack_from(data, body+src+24)[0]
        if memoryview(data)[body+src:body+src+size] != memoryview(compact)[new_body+dst:new_body+dst+size]:
            raise ValueError('compacted variant changed its program')
    return bytes(compact), dict(variants=len(offsets), distinct_programs=len(locations),
                                input_bytes=len(data), output_bytes=len(compact),
                                input_sha256=hashlib.sha256(data).hexdigest(),
                                output_sha256=hashlib.sha256(compact).hexdigest())


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('input', type=Path)
    parser.add_argument('output', type=Path)
    args = parser.parse_args()
    if args.output.exists() or args.output.is_symlink():
        parser.error('output must be a new file')
    data, report = compact_shader_bank(args.input.read_bytes())
    with args.output.open('xb') as stream:
        stream.write(data)
    print(json.dumps(report, indent=2))


if __name__ == '__main__':
    main()
