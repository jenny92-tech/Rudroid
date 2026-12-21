# INPUT: Independent scene observations from a synthetic A/B.
# OUTPUT: Regression checks for ranking, missing evidence and cohort isolation.
# POS: Host-only patrol reporting tests.
import csv
from pathlib import Path
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import performance_patrol as patrol
from weston_scene_intervals import summarize


class PatrolReport(unittest.TestCase):
    def test_binding_count_negative_control_and_unmatched_scenes(self):
        with tempfile.TemporaryDirectory() as directory:
            source = Path(directory) / 'metrics.csv'
            row = dict.fromkeys(patrol.CONTEXT + patrol.KEYS, 'fixture')
            row.update(scene='attributes', status='verified', pair='1')
            with source.open('w', newline='') as f:
                writer = csv.DictWriter(f, row)
                writer.writeheader()
                for arm, bindings in [('A', 400), ('B', 224)]:
                    writer.writerow(dict(row, arm=arm, metric='binds', unit='calls/frame',
                                         scope='count', value=bindings))
                    writer.writerow(dict(row, arm=arm, metric='replay', unit='ms/frame',
                                         scope='inclusive_cpu', value=20))
                writer.writerow(dict(row, arm='B', quality='16MiB', metric='lookup',
                                     unit='ms/frame', scope='exclusive_cpu', value=2))
                writer.writerow(dict(row, arm='A', metric='p99', value=''))
                writer.writerow(dict(row, arm='B', status='unverified', value=100))
            report = patrol.compare([source])
            self.assertEqual(len(report['groups']), 2)
            self.assertEqual(len(report['unavailable']), 2)
            full = next(g for g in report['groups'] if g['context']['quality'] == 'fixture')
            self.assertEqual(full['cpu_order'], [])
            self.assertEqual({d['metric']: d['B_minus_A'] for d in full['paired_differences']},
                             {'binds': -176, 'replay': 0})
            other = next(g for g in report['groups'] if g['context']['quality'] == '16MiB')
            self.assertEqual(other['paired_differences'], [])
            self.assertEqual(other['cpu_order'][0]['metrics'], ['lookup'])
            entry, = report['mechanisms']
            self.assertEqual(entry['scenes'], ('attributes',))
            self.assertEqual(entry['exclusive_cpu'][0]['minimum_ms_per_frame'], 2)

    def test_repaint_intervals_do_not_bridge_other_surfaces(self):
        events = [dict(type='weston_surface', id=1, desc='game'),
                  dict(type='weston_output', id=2, name='screen')]
        for ms, surface in [(10, 1), (60, 1), (100, 3), (190, 1), (291, 1)]:
            for name in ('core_repaint_begin', 'core_flush_damage', 'core_repaint_posted', 'core_repaint_finished'):
                events.append(dict(N=name, wo=2, ws=surface, vblank_monotonic=[0, ms*10**6]))
        report = summarize(events, 'game', 'screen', 0, 10**9)
        self.assertEqual((report['intervals'], report['max'], report['gt50'], report['gt100']), (2, 101, 1, 1))
        self.assertEqual(summarize(events, 'other', 'screen', 0, 10**9)['intervals'], 0)

    def test_complete_replay_window_and_missing_provider(self):
        log = b''.join(f'RENDER_PHASE_CPU_PROFILE frame={frame} frames=60 clock=thread_cpu replay_inclusive_ms={ms}\n'.encode()
                       for frame, ms in [(60, 500), (120, 240), (240, 900)])
        samples = [dict(ns=0, offset=0), dict(ns=20, offset=len(log), Pss=512)]
        report = patrol.scene_summary(samples, log, [], None, 'screen')
        self.assertEqual(report['cpu_frames'], 60)
        self.assertEqual(report['replay_ms_per_frame'], 4)
        self.assertEqual(report['Pss_peak_MiB'], .5)
        self.assertIsNone(report['Rss_peak_MiB'])
        self.assertEqual(report['display']['intervals'], 0)
        with self.assertRaises(ValueError):
            patrol.scene_summary(list(reversed(samples)), log, [], None, 'screen')
