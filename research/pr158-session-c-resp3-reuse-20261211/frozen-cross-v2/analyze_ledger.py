#!/usr/bin/env python3
"""Verify the frozen allocation byte ledger and summarize paired mechanism deltas."""
from __future__ import annotations
import argparse
import hashlib
import json
from pathlib import Path

COUNTERS = (
    'alloc_calls', 'alloc_zeroed_calls', 'realloc_calls', 'dealloc_calls',
    'alloc_requested_bytes', 'realloc_old_requested_bytes', 'realloc_new_requested_bytes',
    'dealloc_requested_bytes', 'live_requested_bytes', 'peak_live_requested_bytes', 'failed_allocations',
)
MONOTONE = tuple(value for value in COUNTERS if value != 'live_requested_bytes')
MEANING = ('raw_input_bytes', 'legal', 'status', 'used', 'wire_bytes', 'argc', 'payload_bytes', 'wire_hash_fnv1a64', 'argument_hash_fnv1a64')
STAGES = ('after-normalize', 'ready-for-command', 'released')
EXPECTED = {
    'ordinary-get-call-control': 2, 'attribute-get': 2, 'argument-attributes-get': 2,
    'streamed-get': 2, 'chunked-get': 2, 'mixed-get': 2,
    **{f'{kind}-n{width}': width for kind in ('attribute', 'streamed', 'chunked') for width in (65, 513, 4096)},
    'mixed-n4096': 4096,
    'attribute-n65-key65536': 65,
    'attribute-n513-key1048576': 513,
    'attribute-n4096-key1048576': 4096,
}


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--input', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    raw = args.input.read_bytes()
    lines = [json.loads(line) for line in raw.splitlines() if line.strip()]
    header, *rows = lines
    assert header['schema'] == 'resp3-projection-byte-ledger-v1'
    assert header['mechanism_only'] and header['input_and_print_allocations_excluded']
    assert header['rss_or_allocator_usable_bytes'] is False and header['realloc_internal_overlap_observable'] is False
    expected = dict(EXPECTED)
    expected.update({
        'streamed-exact-max-args': header['max_command_args'],
        'attribute-max-minus-one-args': header['max_command_args'] - 1,
        'attribute-max-args-item-limit': 0,
    })
    assert len(rows) == len(expected) * 2 * 2 * 3 == 264
    index = {}
    for row in rows:
        key = row['case'], row['prefix_step'], row['arm'], row['stage']
        assert key not in index, key
        index[key] = row
        assert row['case'] in expected
        assert row['arm'] in ('parent', 'candidate') and row['stage'] in STAGES
        for field in COUNTERS:
            assert type(row[field]) is int and row[field] >= 0, (key, field)
        assert row['underflow'] is False and row['failed_allocations'] == 0
        assert row['alloc_zeroed_calls'] <= row['alloc_calls']
        assert row['alloc_calls'] >= row['dealloc_calls']
        balance = row['alloc_requested_bytes'] + row['realloc_new_requested_bytes'] - row['realloc_old_requested_bytes'] - row['dealloc_requested_bytes']
        assert balance == row['live_requested_bytes'], (key, balance)
        assert row['peak_live_requested_bytes'] >= row['live_requested_bytes']
        if row['legal']:
            assert row['status'] == 'ok' and row['used'] == row['raw_input_bytes'] and row['argc'] == expected[row['case']]
        else:
            assert row['case'] == 'attribute-max-args-item-limit' and row['status'] == 'limit'
        if row['stage'] == 'released':
            assert row['live_requested_bytes'] == 0
            assert row['alloc_calls'] == row['dealloc_calls']
    deltas = []
    for case in expected:
        steps = sorted({key[1] for key in index if key[0] == case})
        assert len(steps) == 2 and steps[0] == 0
        sample = index[case, 0, 'parent', 'released']
        assert steps[1] == (1 if sample['raw_input_bytes'] <= 2048 else 16 * 1024)
        for step in steps:
            for arm in ('parent', 'candidate'):
                stages = [index[case, step, arm, stage] for stage in STAGES]
                for first, second in zip(stages, stages[1:]):
                    assert all(second[field] >= first[field] for field in MONOTONE)
                    assert all(first[field] == second[field] for field in MEANING)
            before = index[case, step, 'parent', 'released']
            after = index[case, step, 'candidate', 'released']
            assert all(before[field] == after[field] for field in MEANING)
            deltas.append({
                'case': case, 'prefix_step': step, 'status': before['status'],
                'parent_peak_live_requested_bytes': before['peak_live_requested_bytes'],
                'candidate_peak_live_requested_bytes': after['peak_live_requested_bytes'],
                'peak_delta_bytes': after['peak_live_requested_bytes'] - before['peak_live_requested_bytes'],
                'parent_allocator_calls': before['alloc_calls'] + before['realloc_calls'],
                'candidate_allocator_calls': after['alloc_calls'] + after['realloc_calls'],
                'allocator_calls_delta': after['alloc_calls'] + after['realloc_calls'] - before['alloc_calls'] - before['realloc_calls'],
                'parent_cumulative_requested_bytes': before['alloc_requested_bytes'] + before['realloc_new_requested_bytes'],
                'candidate_cumulative_requested_bytes': after['alloc_requested_bytes'] + after['realloc_new_requested_bytes'],
                'ready_live_delta_bytes': index[case, step, 'candidate', 'ready-for-command']['live_requested_bytes'] - index[case, step, 'parent', 'ready-for-command']['live_requested_bytes'],
            })
    report = {
        'source_file': str(args.input.resolve()), 'source_sha256': hashlib.sha256(raw).hexdigest(),
        'ledger_rows': len(rows), 'cases': len(expected), 'paired_paths': len(deltas),
        'verified': True, 'performance_claim': False, 'peak_measures_requested_layout_bytes_only': True,
        'peak_higher_pairs': sum(row['peak_delta_bytes'] > 0 for row in deltas),
        'peak_lower_pairs': sum(row['peak_delta_bytes'] < 0 for row in deltas),
        'peak_equal_pairs': sum(row['peak_delta_bytes'] == 0 for row in deltas),
        'deltas': deltas,
    }
    if args.output.exists():
        raise SystemExit('Refusing to overwrite a previous analysis.')
    args.output.write_text(json.dumps(report, ensure_ascii=False, indent=2) + '\n')
    print(json.dumps({key: value for key, value in report.items() if key != 'deltas'}, ensure_ascii=False))


if __name__ == '__main__':
    main()
