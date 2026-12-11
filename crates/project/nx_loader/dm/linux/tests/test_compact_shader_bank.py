import struct
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from compact_shader_bank import HEADER, UNSET, compact_shader_bank, program_table


def shader_record(payload):
    return HEADER.pack(b'BTCD', b'BTCD', 1, len(payload), 36, 36, 36+len(payload))+bytes(8)+payload


def fake_bank(records):
    packed = b''.join(records)
    index = struct.pack(f'<{len(records)}I', *(sum(map(len, records[:i])) for i in range(len(records))))
    params = HEADER.pack(b'PRM[', b'PRM[', len(records), UNSET, 28, 28+len(index), 28+len(index)+len(packed))
    model = HEADER.pack(b'SHMD', b'/\0\0\0', 1, UNSET, 28, 28, 28+len(params)+len(index)+len(packed))
    text = HEADER.pack(b'TXT[', b'TXT[', 0, 0, 28, 28, 28)
    symbols = HEADER.pack(b'SYM[', b'SYM[', 0, UNSET, 28, 28, 28)
    body = text+symbols+model+params+index+packed
    return HEADER.pack(b'SHAD', b'SHAD', 3, UNSET, 28, 28, 28+len(body))+body


class ShaderBankCompactionTests(unittest.TestCase):
    def test_variant_order_and_full_bytes_survive_aliasing(self):
        a, b = shader_record(b'first variant'), shader_record(b'next')
        original = fake_bank([a, b, a, a, b])
        compact, report = compact_shader_bank(original)
        _, _, _, body, offsets = program_table(compact)
        self.assertEqual(offsets, (0, len(a), 0, 0, len(a)))
        self.assertEqual(compact[body:], a+b)
        self.assertEqual(report['variants'], 5)
        self.assertEqual(report['distinct_programs'], 2)
        self.assertEqual(len(original)-len(compact), 2*len(a)+len(b))

    def test_rejects_unknown_source_layout(self):
        a = shader_record(b'data')
        original = fake_bank([a, a])
        _, _, table, body, _ = program_table(original)
        for offset in (0, 24, table+4, body+24):
            changed = bytearray(original)
            changed[offset] ^= 1
            with self.assertRaises(ValueError):
                compact_shader_bank(bytes(changed))

    def test_unique_input_round_trips(self):
        original = fake_bank([shader_record(b'a'), shader_record(b'b')])
        self.assertEqual(compact_shader_bank(original)[0], original)
