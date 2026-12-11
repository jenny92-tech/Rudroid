#!/usr/bin/env python3
# INPUT: Four extracted C196 94012 homepage layouts with 2D class portraits.
# OUTPUT: Repositioned layouts and a replacement map for casc_overlay.py.
# POS: The 16:9 classic homepage leaves space for its controls and character card.
"""Space the existing 94012 classic homepage portraits."""
import argparse
import hashlib
from pathlib import Path
import re


LAYOUT_ROOT = 'data/global/ui/layouts/'
SOURCE_LAYOUTS = {
    'mainmenupanelhd.json': '71f0782a701a4b3d33f5ed4c43f8cc80b37b222bada1669057e001c7d5cb50ec',
    'controller/mainmenupanelhd.json': 'a9b0c154fa857356e6c50d0aa4ed9f86967ce652a184ae5ede379f9e37e98c3c',
    'controller/console/mainmenupanelhd.json': '3f7583c29848e683667476315ed2d0ff6d82fd796303043fa4960f976531a7d6',
    'controller/pc/handheld/mainmenupanelhd.json': '7a11da24415c91cfeb9be1a0e87cf5901b90f76c4da1855fe0d58e9d87e95697',
}
FRAME_SIZES = {
    'amazon': (123, 234),
    'sorceress': (109, 209),
    'necromancer': (131, 233),
    'paladin': (132, 173),
    'barbarian': (97, 203),
    'druid': (112, 241),
    'assassin': (86, 187),
    'warlock': (131, 233),
}
COLUMN_CENTERS = (1080, 1500, 1920, 2340)
ROW_BASELINES = (1040, 1840)
# The menu displays these low-end sprite frames at twice their source size
# before applying the 1.5 authored widget scale. Space full frame bounds.
DISPLAY_SCALE = 3
PORTRAIT = re.compile(
    rb'("rect"\s*:\s*\{\s*"x"\s*:\s*)[0-9.]+'
    rb'(,\s*"y"\s*:\s*)[0-9.]+'
    rb'(,\s*"scale"\s*:\s*1\.5\s*\}\s*,\s*"filename"\s*:\s*"zclassic/classic([a-z]+)")'
)


def space_portraits(raw):
    """Preserve the original layout text outside the two coordinates."""
    classes = tuple(FRAME_SIZES)
    seen = set()

    def place(match):
        name = match[4].decode('ascii')
        if name not in FRAME_SIZES or name in seen:
            raise ValueError(f'unexpected classic homepage portrait: {name}')
        seen.add(name)
        row, column = divmod(classes.index(name), len(COLUMN_CENTERS))
        width, height = FRAME_SIZES[name]
        x = COLUMN_CENTERS[column] - width * DISPLAY_SCALE / 2
        y = ROW_BASELINES[row] - height * DISPLAY_SCALE
        return match[1] + f'{x:g}'.encode() + match[2] + str(y).encode() + match[3]

    result = PORTRAIT.sub(place, raw)
    if seen != FRAME_SIZES.keys():
        raise ValueError('expected all eight 94012 classic homepage portraits')
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('source', type=Path, help='root of the extracted layout files')
    parser.add_argument('output', type=Path, help='new directory for the replacement map and its relative files')
    args = parser.parse_args()
    payloads = {}
    for filename, expected in SOURCE_LAYOUTS.items():
        logical = LAYOUT_ROOT + filename
        raw = (args.source / logical).read_bytes()
        if hashlib.sha256(raw).hexdigest() != expected:
            parser.error(f'expected the original C196 classic homepage layout: {logical}')
        payloads[logical] = space_portraits(raw)

    args.output.mkdir()
    with (args.output / 'replacements.tsv').open('w', encoding='utf-8') as manifest:
        for logical, raw in payloads.items():
            path = args.output / logical
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(raw)
            manifest.write(f'{logical}\t{logical}\n')


if __name__ == '__main__':
    main()
