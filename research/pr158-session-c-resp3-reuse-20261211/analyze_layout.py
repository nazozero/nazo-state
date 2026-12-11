#!/usr/bin/env python3
"""Cross-check separate observed Vec capacities against the untouched byte ledger."""
from __future__ import annotations
import argparse
import hashlib
import json
from pathlib import Path

MEANING = ['raw_input_bytes', 'legal', 'status', 'used', 'wire_bytes', 'argc', 'payload_bytes', 'wire_hash_fnv1a64', 'argument_hash_fnv1a64']


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--layout', type=Path, required=True)
    parser.add_argument('--ledger', type=Path, required=True)
    parser.add_argument('--variant', choices=['unshrunk', 'shrunk'], required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    raw_layout, raw_ledger = args.layout.read_bytes(), args.ledger.read_bytes()
    header, *rows = [json.loads(line) for line in raw_layout.splitlines() if line]
    _, *ledger = [json.loads(line) for line in raw_ledger.splitlines() if line]
    assert header['schema'] == 'resp3-consuming-layout-v1' and header['instrumented_diagnostic']
    assert header['allocation_probe_modified'] is False
    assert len(rows) == 44 and len(ledger) == 264
    records = {(row['case'], row['prefix_step'], row['arm'], row['stage']): row for row in ledger}
    seen, details = set(), []
    for row in rows:
        key = row['case'], row['prefix_step']
        assert key not in seen
        seen.add(key)
        before = records[*key, 'parent', 'ready-for-command']
        after = records[*key, 'candidate', 'ready-for-command']
        assert all(row[field] == before[field] == after[field] for field in MEANING)
        for field in ('frame_size', 'frame_align', 'span_size', 'span_align'):
            assert type(row[field]) is int and row[field] > 0
        if row['legal']:
            assert row['input_len'] == row['collected_len'] == row['final_len'] == row['argc']
            assert row['input_capacity'] >= row['input_len']
            assert row['collected_capacity'] >= row['collected_len']
            assert row['final_capacity'] >= row['final_len']
            if args.variant == 'unshrunk':
                assert row['collected_capacity'] == row['final_capacity']
            else:
                assert row['final_capacity'] <= row['collected_capacity']
        parent_live = row['parent_wire_capacity'] + row['parent_span_capacity'] * row['span_size']
        candidate_live = row['candidate_wire_capacity'] + row['final_capacity'] * row['span_size']
        assert parent_live == before['live_requested_bytes']
        assert candidate_live == after['live_requested_bytes']
        details.append({**row, 'input_requested_layout_bytes': row['input_capacity'] * row['frame_size'], 'collected_requested_layout_bytes': row['collected_capacity'] * row['span_size'], 'final_span_requested_layout_bytes': row['final_capacity'] * row['span_size'], 'parent_ready_live_bytes': parent_live, 'candidate_ready_live_bytes': candidate_live, 'ready_delta_bytes': candidate_live - parent_live, 'stdlib_size_alignment_eligible': row['frame_align'] == row['span_align'] and row['frame_size'] >= row['span_size'], 'observed_capacity_floor': row['input_capacity'] * row['frame_size'] // row['span_size']})
    assert seen == {(row['case'], row['prefix_step']) for row in ledger}
    result = {'schema': 'resp3-layout-analysis-v1', 'variant': args.variant, 'verified': True, 'rows': len(rows), 'performance_claim': False, 'layout_sha256': hashlib.sha256(raw_layout).hexdigest(), 'ledger_sha256': hashlib.sha256(raw_ledger).hexdigest(), 'instrumented_layout_matches_uninstrumented_ready_live': True, 'same_address_does_not_prove_internal_realloc_overlap_absent': True, 'details': details}
    if args.output.exists():
        raise SystemExit('Refusing to overwrite layout analysis')
    args.output.write_text(json.dumps(result, indent=2) + '\n')
    print(json.dumps({key: value for key, value in result.items() if key != 'details'}))


if __name__ == '__main__':
    main()
