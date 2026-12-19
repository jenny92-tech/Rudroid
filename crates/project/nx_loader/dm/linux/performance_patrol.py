#!/usr/bin/env python3
# INPUT: Explicit private route plan or labelled scene measurement CSVs.
# OUTPUT: Per-run receipts or offline, configuration-matched comparisons.
# POS: Host-only batch entry for handheld performance investigations.
"""Collect private routes sequentially or compare their labelled observations."""
import argparse
import csv
import json
import math
import re
import statistics
import subprocess
import sys
import tempfile
from collections import defaultdict
from pathlib import Path

from weston_scene_intervals import summarize as display_intervals


def collect(plan_path, output):
    plan = json.loads(plan_path.read_text())
    jobs = []
    for case in plan:
        adapter = (plan_path.resolve().parent / case['adapter']).resolve(strict=True)
        if not isinstance(case['args'], list) or not all(isinstance(a, str) for a in case['args']):
            raise ValueError('adapter args must be a list of strings')
        jobs.append((case, adapter))
    if not jobs:
        raise ValueError('empty route plan')
    output.mkdir(parents=True, exist_ok=True)
    batch = Path(tempfile.mkdtemp(prefix='batch-', dir=output)).resolve()
    print(batch, flush=True)
    runs = []
    for index, (case, adapter) in enumerate(jobs):
        dest = batch / str(index)
        dest.mkdir()
        with (dest / 'adapter.log').open('w') as log:
            result = subprocess.run([sys.executable, str(adapter), str(dest), *case['args']],
                                    stdout=log, stderr=subprocess.STDOUT)
        runs.append(dict(case=case, directory=dest.name, returncode=result.returncode))
        receipt = batch / 'runs.pending'
        receipt.write_text(json.dumps(runs, indent=2) + '\n')
        receipt.replace(batch / 'runs.json')
        if result.returncode:
            return 1  # The failed adapter may still own the device.
    return 0


# An adapter records a measurement and its workload, even when the scene was
# unreachable or the provider was absent. Never turn a missing value into zero.
CONTEXT = ('device', 'title_build', 'backend', 'elf', 'quality', 'player_settings',
           'seed', 'diagnostics', 'route_revision', 'origin', 'scene')
KEYS = ('arm', 'pair', 'status', 'metric', 'unit', 'scope', 'value', 'source')


def compare(paths):
    groups = defaultdict(lambda: defaultdict(list))
    gaps = []
    for path in paths:
        with path.open(newline='') as f:
            reader = csv.DictReader(f)
            if not set(CONTEXT + KEYS).issubset(reader.fieldnames or []):
                raise ValueError(f'{path}: missing observation columns')
            for row in reader:
                if (row['status'] != 'verified' or
                        any(not (row[k] or '').strip() for k in CONTEXT + KEYS)):
                    gaps.append(row)
                    continue
                val = float(row['value'])
                if not math.isfinite(val):
                    raise ValueError(f'{path}:{reader.line_num}: non-finite measurement')
                key = tuple(row[k] for k in CONTEXT)
                metric = tuple(row[k] for k in ('metric','unit','scope','arm','pair'))
                groups[key][metric].append((val, row['source']))
    report = []
    coverage = defaultdict(lambda: defaultdict(dict))
    for key, metrics in sorted(groups.items()):
        measured = []
        deltas = []
        for (metric, unit, scope, arm, pair), values in sorted(metrics.items()):
            value = statistics.median(v for v, _ in values)
            measured.append(dict(metric=metric, unit=unit, scope=scope, arm=arm,
                                 pair=pair, median=value, n=len(values), sources=sorted({s for _, s in values})))
            other = metrics.get((metric, unit, scope, 'A', pair))
            if arm == 'B' and other:
                deltas.append(dict(metric=metric, unit=unit, scope=scope, pair=pair,
                                   B_minus_A=value-statistics.median(v for v, _ in other)))
        # Only comparable, disjoint CPU buckets rank within each arm and pair.
        ranks = defaultdict(list)
        for item in measured:
            if item['scope'] == 'exclusive_cpu' and item['unit'] == 'ms/frame':
                ranks[(item['arm'], item['pair'])].append(item)
                cohort = (key[:-1], item['arm'], item['pair'])
                coverage[cohort][item['metric']][key[-1]] = item['median']
        ranking = [dict(arm=arm, pair=pair, metrics=[i['metric'] for i in sorted(items,
                   key=lambda i: (-i['median'], i['metric']))]) for (arm, pair), items in ranks.items()]
        report.append(dict(context=dict(zip(CONTEXT, key)), measurements=measured,
                           paired_differences=deltas, cpu_order=ranking))
    # Compare sustained load only across identical sets of measured scenes.
    mechanisms = []
    for (context, arm, pair), costs in sorted(coverage.items()):
        matches = defaultdict(list)
        for metric, scenes in costs.items():
            matches[tuple(sorted(scenes))].append(dict(metric=metric, ms_per_frame=scenes,
                                                       minimum_ms_per_frame=min(scenes.values())))
        for scenes, items in sorted(matches.items()):
            items.sort(key=lambda i: (-i['minimum_ms_per_frame'], i['metric']))
            mechanisms.append(dict(context=dict(zip(CONTEXT[:-1], context)), arm=arm,
                                   pair=pair, scenes=scenes, exclusive_cpu=items))
    return dict(groups=report, mechanisms=mechanisms, unavailable=gaps)


def scene_summary(samples, log, timeline, surface, output):
    """Align device clock and cumulative stderr offsets from a private adapter."""
    if not samples:
        return dict(reason='no samples')
    first, last = samples[0], samples[-1]
    if not 0 <= first['offset'] <= len(log):
        raise ValueError('invalid initial log offset')
    for a, b in zip(samples, samples[1:]):
        if a['ns'] >= b['ns'] or not a['offset'] <= b['offset'] <= len(log):
            raise ValueError('non-monotonic sample or truncated log')
    segment = log[first['offset']:last['offset']]
    records = re.findall(rb'RENDER_PHASE_CPU_PROFILE frame=(\d+) frames=60 clock=thread_cpu '
                         rb'[^\n]*?replay_inclusive_ms=([\d.]+)', segment)
    # The first aggregate might begin before the opening sample. A gap also
    # invalidates the following aggregate because its beginning is unobserved.
    times = [float(ms) for (prev, _), (frame, ms) in zip(records, records[1:])
             if int(frame) - int(prev) == 60]
    result = dict(cpu_frames=len(times)*60,
                  replay_ms_per_frame=sum(times)/(len(times)*60) if times else None)
    for key in ('Pss', 'Rss'):
        available = [s[key] for s in samples if s.get(key) is not None]
        result[key + '_peak_MiB'] = max(available)/1024 if available else None
    result['display'] = display_intervals(timeline, surface, output, first['ns'], last['ns'])
    hz = first.get('ticks_per_second')
    if hz and last.get('ticks_per_second') == hz and 'process_ticks' in first and 'process_ticks' in last:
        ticks = last['process_ticks'] - first['process_ticks']
        if ticks >= 0:
            result['process_cpu_ms'] = 1000 * ticks / hz
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    actions = parser.add_subparsers(dest='action', required=True)
    collect_args = actions.add_parser('collect', help='run trusted Python route adapters')
    collect_args.add_argument('plan', type=Path)
    collect_args.add_argument('--output', required=True, type=Path)
    report = actions.add_parser('report', help='compare labelled CSVs entirely offline')
    report.add_argument('csv', nargs='+', type=Path)
    scenes = actions.add_parser('summarize', help='reduce raw per-scene offsets and memory samples')
    scenes.add_argument('directory', type=Path, help='scenes.json, stdout.log, optional timeline.jsonl')
    scenes.add_argument('--surface', help='exact application surface description')
    scenes.add_argument('--output-name', default='DSI-1')
    args = parser.parse_args()
    if args.action == 'collect':
        return collect(args.plan, args.output)
    if args.action == 'summarize':
        path = args.directory
        log = (path / 'stdout.log').read_bytes()
        trace = path / 'timeline.jsonl'
        timeline = list(map(json.loads, trace.read_text().splitlines())) if trace.exists() else []
        for row in json.loads((path / 'scenes.json').read_text()):
            summary = scene_summary(row['samples'], log, timeline, args.surface, args.output_name)
            print(json.dumps(dict(requested_scene=row['scene'], **summary), allow_nan=False))
        return 0
    print(json.dumps(compare(args.csv), indent=2, allow_nan=False))
    return 0


if __name__ == '__main__':
    sys.exit(main())
