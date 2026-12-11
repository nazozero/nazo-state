#!/usr/bin/env python3
"""Validate an additive error/drop ledger without pooling the original cases."""
from __future__ import annotations
import argparse
import hashlib
import json
from pathlib import Path

FIELDS = ('alloc_calls', 'alloc_zeroed_calls', 'realloc_calls', 'dealloc_calls', 'alloc_requested_bytes', 'realloc_old_requested_bytes', 'realloc_new_requested_bytes', 'dealloc_requested_bytes', 'live_requested_bytes', 'peak_live_requested_bytes', 'failed_allocations')
MEANING = ('raw_input_bytes', 'legal', 'status', 'used', 'wire_bytes', 'argc', 'payload_bytes', 'wire_hash_fnv1a64', 'argument_hash_fnv1a64')
STAGES = ('after-normalize', 'ready-for-command', 'released')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--input', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    raw = args.input.read_bytes()
    header, *rows = [json.loads(line) for line in raw.splitlines() if line]
    assert header['schema'] == 'resp3-error-drop-byte-ledger-v1' and len(rows) == 36
    names = {'fixed-error-first', 'streamed-error-middle', 'fixed-error-last'}
    index = {}
    for row in rows:
        key = row['case'], row['prefix_step'], row['arm'], row['stage']
        assert key not in index
        index[key] = row
        assert row['case'] in names and row['prefix_step'] in (0, 37)
        assert row['arm'] in ('parent', 'candidate') and row['stage'] in STAGES
        assert row['status'] == 'expected bulk command argument' and row['legal'] is False
        assert row['failed_allocations'] == 0 and row['underflow'] is False
        assert all(type(row[field]) is int and row[field] >= 0 for field in FIELDS)
        assert row['alloc_requested_bytes'] + row['realloc_new_requested_bytes'] - row['realloc_old_requested_bytes'] - row['dealloc_requested_bytes'] == row['live_requested_bytes']
        assert row['peak_live_requested_bytes'] >= row['live_requested_bytes']
        if row['stage'] in ('ready-for-command', 'released'):
            assert row['live_requested_bytes'] == 0 and row['alloc_calls'] == row['dealloc_calls']
    pairs = []
    for name in sorted(names):
        for step in (0, 37):
            for arm in ('parent', 'candidate'):
                stages = [index[name, step, arm, stage] for stage in STAGES]
                for before, after in zip(stages, stages[1:]):
                    assert all(after[field] >= before[field] for field in FIELDS if field != 'live_requested_bytes')
                    assert all(after[field] == before[field] for field in MEANING)
            before, after = (index[name, step, arm, 'released'] for arm in ('parent', 'candidate'))
            assert all(before[field] == after[field] for field in MEANING)
            pairs.append({'case': name, 'prefix_step': step, 'peak_delta_bytes': after['peak_live_requested_bytes'] - before['peak_live_requested_bytes'], 'allocator_calls_delta': after['alloc_calls'] + after['realloc_calls'] - before['alloc_calls'] - before['realloc_calls'], 'ready_live_delta_bytes': index[name, step, 'candidate', 'ready-for-command']['live_requested_bytes'] - index[name, step, 'parent', 'ready-for-command']['live_requested_bytes'], 'all_owned_request_allocations_released': True})
    report = {'schema': 'resp3-error-drop-analysis-v1', 'verified': True, 'rows': 36, 'cases': 3, 'paired_paths': 6, 'input_sha256': hashlib.sha256(raw).hexdigest(), 'performance_claim': False, 'separate_from_original_22_cases': True, 'pairs': pairs}
    if args.output.exists():
        raise SystemExit('Refusing to overwrite analysis')
    args.output.write_text(json.dumps(report, indent=2) + '\n')
    print(json.dumps({key: value for key, value in report.items() if key != 'pairs'}))


if __name__ == '__main__':
    main()
