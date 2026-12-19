"""Build-time only. Keep the host renderer in sync via export.py."""
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parent
LABELS = ('web', 'nx', 'wine')
SIDE = 480


def render(loader, assets, mascot=None):
    spec = json.loads((assets / 'design.json').read_text())
    raw = (mascot or assets / 'mascot.rgba').read_bytes()
    size = spec['side']
    if len(raw) != size * size * 4:
        raise ValueError('invalid Rudroid mascot')
    bg = spec['background']
    frame = bytearray(bg + [255]) * (SIDE * SIDE)
    fraction, bottom = spec['mascot']
    side = round(SIDE * fraction)
    left = (SIDE - side) // 2
    top = round(SIDE * (.5 + bottom)) - side
    for y in range(side):
        for x in range(side):
            src = ((y * size // side) * size + x * size // side) * 4
            dst = ((top + y) * SIDE + left + x) * 4
            alpha = raw[src + 3]
            for i in range(3):
                frame[dst+i] = (raw[src+i] * alpha + bg[i] * (255-alpha) + 127) // 255
    for text, layout, color in ((spec['title'], 'heading', (235, 230, 250, 255)),
                                (spec['labels'][loader], 'subtitle', (143, 153, 173, 255))):
        offset, grid = spec[layout]
        step = SIDE / grid
        left = (SIDE - (len(text) * 6 - 1) * step) / 2
        top = (.5 + offset) * SIDE
        for index, letter in enumerate(text):
            if letter == ' ':
                continue
            for row, bits in enumerate(spec['glyphs'][letter]):
                for col in range(5):
                    if bits & (16 >> col):
                        x = left + (index * 6 + col) * step
                        for y in range(round(top + row * step), round(top + (row+1) * step)):
                            a, b = round(x), round(x+step)
                            start = (y * SIDE + a) * 4
                            frame[start:start+(b-a)*4] = bytes(color) * (b-a)
    return bytes(frame)


if __name__ == '__main__':
    import sys
    Path(sys.argv[1]).write_bytes(render('web', ROOT, ROOT / 'assets/mascot.rgba'))
