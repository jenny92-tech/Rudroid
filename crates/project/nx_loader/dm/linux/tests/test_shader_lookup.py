"""Shader lookup hints keep original offsets and can't outlive malformed inputs."""
import hashlib
from pathlib import Path
import struct
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from prepare_shader_lookup import make_lookup


def record(stage, minor, length, code):
    control = bytearray(0x880)
    struct.pack_into('<III', control, 0, 0x98761234, 1, minor)
    struct.pack_into('<I', control, 0x20, length)
    struct.pack_into('<I', control, 0x704, len(code))
    struct.pack_into('<I', control, 0x714, stage)
    payload = control + code
    return hashlib.sha256(payload).hexdigest()[:16].encode() + struct.pack('<II', stage, len(code)) + payload


class ShaderLookupTests(unittest.TestCase):
    def test_full_code_identity_and_source_order(self):
        first = record(1, 14, 0x848, b'one shader')
        second = record(1, 14, 0x848, b'two shader')
        source = struct.pack('<III', 0x494B5644, 2, 3) + first + second + first
        result = make_lookup(source)
        self.assertEqual(struct.unpack_from('<8sII', result), (b'DMVKHNT1', len(source), 3))
        hints = list(struct.iter_unpack('<QII', result[16:]))
        self.assertEqual([e[1] for e in hints], [12, 12 + len(first), 12 + len(first) + len(second)])
        self.assertEqual([e[2] for e in hints], [10, 10, 10])
        self.assertEqual(hints[0][0], hints[-1][0])
        self.assertNotEqual(hints[0][0], hints[1][0])

    def test_rejects_stale_identity_and_invalid_layout(self):
        source = struct.pack('<III', 0x494B5644, 2, 1) + record(5, 16, 0x880, b'code')
        for broken in (source[:-1], source + b'X', source[:-1] + b'X',
                       source[:4] + struct.pack('<I', 1) + source[8:]):
            with self.subTest(size=len(broken)):
                with self.assertRaises(ValueError):
                    make_lookup(broken)


if __name__ == '__main__':
    unittest.main()
