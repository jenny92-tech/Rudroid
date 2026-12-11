#!/usr/bin/env python3
# INPUT: Extracted C197 94012 data/hd/texture_desc_cache.json.
# OUTPUT: Replacement JSON for the existing classic RomFS overlay preparer.
# POS: Optional desktop preparation for the classic-only RG VITA Pro preset.
"""Trim the C197 texture descriptor for a classic-only preparation."""
import argparse
import hashlib
import json
from pathlib import Path

from classic_resource_gate import PRESERVED_METADATA, PRESERVED_PREFIXES
from d2r.classic_resource_94012 import POLICY as RESOURCE_GATE

SOURCE_SHA256 = '323e2409fcc457be12c7984323c3f36d65532eddd32c4d7f10044245601c3005'
PREVIEW_PREFIXES = ('data/hd/character/', 'data/hd/env/texture/')
MAIN_BUILD_ID = 'db0507f36b84200ac05f75d76ed5026f'


def load_descriptor(raw):
    if hashlib.sha256(raw).hexdigest() != SOURCE_SHA256:
        raise ValueError('expected the original 94012 C197 texture descriptor')
    return json.loads(raw)


def strip_previews(raw):
    rows = load_descriptor(raw)
    count = 0
    for row in rows:
        if row['filename'].lower().startswith(PREVIEW_PREFIXES) and row['thumbnailBase64']:
            # This pair already represents absent thumbnails in the source.
            # The classic gate runs after JSON parsing, so omit the bytes on disk.
            row['thumbnailBase64'] = ''
            row['thumbnailMip'] = 0
            count += 1
    return json.dumps(rows, ensure_ascii=False, separators=(',', ':')).encode(), count


def prune_denied_descriptors(raw, native_receipt):
    """Keep exactly the rows that reach insertion under the fixed deny gate."""
    gate = native_receipt.get('resource_load_policy') or {}
    prefixes = tuple('data/hd/' + p for p in PRESERVED_PREFIXES)
    metadata = tuple('data/hd/' + p for p in PRESERVED_METADATA)
    if (native_receipt.get('game_build') != '94012' or
            native_receipt.get('build_id') != MAIN_BUILD_ID or
            gate.get('policy') != RESOURCE_GATE or gate.get('mode') != 3 or
            gate.get('frontend_policy') is not None or
            gate.get('descriptor_before_persistent_allocation') is not True or
            tuple(gate.get('preserved_prefixes', ())) != prefixes or
            tuple(gate.get('preserved_metadata', ())) != metadata):
        raise ValueError('descriptor pruning requires the fixed 94012 classic deny gate')

    rows = load_descriptor(raw)
    retained = []
    for row in rows:
        name = row['filename'].replace('\\', '/').lower()
        # The guest already advances past denied rows before inserting into
        # its descriptor map. Filter before the JSON parser allocates nodes.
        if not name.startswith('data/hd/') or name.startswith(prefixes) or name in metadata:
            retained.append(row)
    return (json.dumps(retained, ensure_ascii=False, separators=(',', ':')).encode(),
            len(rows) - len(retained))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('source', type=Path)
    parser.add_argument('output', type=Path, help='new descriptor path')
    parser.add_argument('--prune-denied-with', type=Path, metavar='CLASSIC-NATIVE.JSON',
                        help='omit whole rows using the fixed 94012 native resource gate receipt')
    args = parser.parse_args()
    source = args.source.read_bytes()
    if args.prune_denied_with:
        data, count = prune_denied_descriptors(source, json.loads(args.prune_denied_with.read_text()))
        removed = 'denied descriptors'
    else:
        data, count = strip_previews(source)
        removed = 'embedded previews'
    with args.output.open('xb') as stream:
        stream.write(data)
    print(f'{count} {removed} removed, {len(data)} output bytes')
