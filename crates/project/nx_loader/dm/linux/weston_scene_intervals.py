#!/usr/bin/env python3
# INPUT: Weston timeline JSONL, exact output/surface descriptions and monotonic bounds.
# OUTPUT: Intervals between completed repaints carrying the selected surface.
# POS: Offline display evidence for scene adapters using an existing Weston session.
import argparse
import json
import math


def summarize(events, surface, output, start_ns, end_ns):
    """Use only adjacent completed output repaints with a proven surface flush."""
    if not surface or not output:
        return {'reason': 'no selected surface/output', 'intervals': 0}
    surfaces, outputs = set(), set()
    dirty = posted = False
    previous = None
    intervals = []
    for event in events:
        if event.get('type') == 'weston_surface' and event.get('desc') == surface:
            surfaces.add(event['id'])
        if event.get('type') == 'weston_output' and event.get('name') == output:
            outputs.add(event['id'])
        if event.get('wo') not in outputs:
            continue
        name = event.get('N')
        if name == 'core_repaint_begin':
            if posted:
                previous = None  # Incomplete cycle.
            dirty = posted = False
        elif name == 'core_flush_damage' and event.get('ws') in surfaces:
            dirty = True
        elif name == 'core_repaint_posted':
            posted = True
        elif name == 'core_repaint_finished' and posted:
            stamp = event.get('vblank_monotonic')
            current = stamp[0] * 10**9 + stamp[1] if stamp and dirty else None
            if current is not None and previous is not None and start_ns <= previous < current <= end_ns:
                intervals.append(current - previous)
            previous = current
            posted = dirty = False
    # Identically named surfaces or outputs cannot establish one stream.
    if len(surfaces) != 1 or len(outputs) != 1:
        return {'reason': 'missing or ambiguous surface/output identity', 'intervals': 0}
    if not intervals:
        return {'reason': 'no adjacent selected repaints in window', 'intervals': 0}
    intervals.sort()
    return dict(intervals=len(intervals), covered_ns=sum(intervals),
                p95=intervals[math.ceil(.95*len(intervals))-1]/1e6,
                p99=intervals[math.ceil(.99*len(intervals))-1]/1e6, max=intervals[-1]/1e6,
                gt50=sum(v > 50_000_000 for v in intervals), gt100=sum(v > 100_000_000 for v in intervals))


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('timeline')
    p.add_argument('--surface', required=True)
    p.add_argument('--output', required=True)
    p.add_argument('--start-ns', required=True, type=int)
    p.add_argument('--end-ns', required=True, type=int)
    args = p.parse_args()
    with open(args.timeline) as f:
        result = summarize(map(json.loads, f), args.surface, args.output, args.start_ns, args.end_ns)
    print(json.dumps(result))


if __name__ == '__main__':
    main()
