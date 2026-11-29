#!/usr/bin/env python3
"""Harness-author cross-check; independent block oracle, no benchmark rerun."""
from collections import Counter, defaultdict
import gzip
import hashlib
import json
import math
from pathlib import Path
import statistics
import struct

ROOT = Path(__file__).resolve().parents[1]
DATA = ROOT / 'results/campaign'


def sha(data):
    return hashlib.sha256(data).hexdigest()


def stats(values):
    return {'median': statistics.median(values), 'min': min(values), 'max': max(values)}


def quantile(hist, count, numerator, denominator):
    if not count:
        return None
    rank = ((count - 1) * numerator) // denominator
    accumulated = 0
    for value, multiplicity in hist:
        accumulated += multiplicity
        if accumulated > rank:
            return value
    raise AssertionError('histogram rank missing')


def native_keys(n):
    mask = (1 << 64) - 1
    groups = [[] for _ in range(16)]
    candidate = 0
    remaining = n
    while remaining:
        value = (candidate + 0x9e3779b97f4a7c15) & mask
        value = ((value ^ (value >> 30)) * 0xbf58476d1ce4e5b9) & mask
        value = ((value ^ (value >> 27)) * 0x94d049bb133111eb) & mask
        value ^= value >> 31
        shard = (value >> 32) % 16
        if len(groups[shard]) < n // 16:
            groups[shard].append(candidate)
            remaining -= 1
        candidate += 1
    keys = [key for group in groups for key in group]
    assert len(keys) == len(set(keys)) == n
    return keys


def block_oracle(case, operations, keys):
    n, threads, percentage = case['keys'], case['threads'], case['read_percent']
    per = n // 16
    pairs = [(left * per + offset, (left + 1) * per + offset)
             for left in range(0, 16, 2) for offset in range(per)]
    assert len(pairs) == n // 2
    assert len({i for pair in pairs for i in pair}) == n
    assert all(a // per != b // per for a, b in pairs)
    count = n // 2 if case['operation'] == 'pair' else n
    assert math.gcd(10472901, count) == 1
    assert len({block * 10472901 % count for block in range(count)}) == count
    expected = [0] * n
    expected_direct = [0] * n
    reads = writes = 0
    for thread in range(threads):
        read_phases = {phase for phase in range(100)
                       if (37 * phase + 17 * thread) % 100 < percentage}
        assert len(read_phases) == percentage
        reads += operations // 100 * len(read_phases)
        for phase in set(range(100)) - read_phases:
            for block in range(operations // 100):
                if case['operation'] == 'churn':
                    positions = [thread * per]
                else:
                    slot = 0 if case['pattern'] == 'hot' else (
                        10472901 * block + 104729 * phase + 17 * thread) % count
                    positions = pairs[slot] if case['operation'] == 'pair' else [slot]
                for position in positions:
                    expected[position] += 1
                writes += 1
        # Separate direct trace translation, checked against the block decomposition.
        for op in range(operations):
            if (op * 37 + thread * 17) % 100 < percentage:
                continue
            if case['operation'] == 'churn':
                a = b = thread * per
            else:
                index = 0 if case['pattern'] == 'hot' else (
                    op * 104729 + op // 100 + thread * 17) & (count - 1)
                if case['operation'] == 'pair':
                    a = 2 * (index // per) * per + index % per
                    b = a + per
                else:
                    a = b = index
            expected_direct[a] += 1
            if case['operation'] == 'pair':
                expected_direct[b] += 1
    assert expected == expected_direct
    assert reads + writes == operations * threads
    assert sum(expected) == writes * (2 if case['operation'] == 'pair' else 1)
    return {'reads': reads, 'writes': writes, 'total_version_increments': sum(expected),
            'write_footprint_keys': sum(value > 0 for value in expected),
            'minimum_key_writes': min(expected), 'maximum_key_writes': max(expected),
            'expected_count_vector_sha256': sha(struct.pack('<' + 'Q' * n, *expected)),
            'expected_native_key_count_pairs_sha256': sha(b''.join(struct.pack('<QQ', key, value)
                                                                  for key, value in zip(keys, expected))),
            'block_and_direct_oracles_agree': True, 'full_block_cycle_is_permutation': True}


def main():
    receipt = json.loads((DATA / 'receipt.json').read_text())
    plan = receipt['plan']
    cases = {case['name']: case for case in plan['conditions']}
    records = [json.loads(line) for line in (DATA / 'runs.jsonl').read_text().splitlines()]
    schedule = json.loads((DATA / 'schedule.json').read_text())
    expected = Counter((r, c['name'], b, p) for r in range(plan['repeats'])
                       for c in plan['conditions'] for b in c['backends']
                       for p in ['throughput', 'latency'])
    actual = Counter((r['repeat'], r['condition'], r['backend'], r['pass']) for r in records)
    assert actual == expected and all(count == 1 for count in actual.values())
    assert len(records) == len(schedule) == 390
    key_tables = {n: native_keys(n) for n in {c['keys'] for c in plan['conditions']}}
    oracles = {f"{case['name']}/{which}": block_oracle(case, case[which + '_operations'], key_tables[case['keys']])
               for case in plan['conditions'] for which in ['throughput', 'latency']}
    groups = defaultdict(list)
    minimum_phase = minimum_positive_samples = None
    maximum_phase = None
    quantile_checks = 0
    completed_total = 0
    for number, (record, scheduled) in enumerate(zip(records, schedule)):
        assert record['number'] == number and record['status'] == 'ok' and record['returncode'] == 0
        assert all(record[field] == scheduled[field] for field in ['repeat', 'condition', 'backend', 'pass'])
        raw = gzip.decompress((DATA / record['stdout']).read_bytes())
        assert sha(raw) == record['stdout_sha256']
        row = json.loads(raw)
        case, which = cases[record['condition']], record['pass']
        command = [record['backend'], case['operation'], case['pattern'], str(case['threads']),
                   str(case[which + '_operations']), str(case['read_percent']), str(case['bytes']),
                   which, str(case['keys'])]
        assert record['command'] == command
        identity = dict(backend=record['backend'], operation=case['operation'], pattern=case['pattern'],
                        threads=case['threads'], operations_per_thread=case[which + '_operations'],
                        read_percent=case['read_percent'], payload_bytes=case['bytes'], keys=case['keys'],
                        shards=16, **{'pass': which})
        assert all(row[k] == v for k, v in identity.items())
        oracle = oracles[f"{record['condition']}/{which}"]
        assert row['completed_reads'] == oracle['reads'] and row['completed_writes'] == oracle['writes']
        assert row['correct'] and row['coordinator_pin_ok']
        assert sorted(w['thread'] for w in row['workers']) == list(range(case['threads']))
        assert all(w['pin_ok'] and w['operations'] == case[which + '_operations']
                   and 0 <= w['start_lag_ns'] <= w['finish_ns'] <= row['phase_ns'] for w in row['workers'])
        assert row['full_lifecycle_ns'] >= row['lifecycle_ns'] >= row['phase_ns'] > 0
        assert row['full_lifecycle_cpu_ns'] >= row['lifecycle_cpu_ns'] >= row['phase_cpu_ns'] > 0
        completed = oracle['reads'] + oracle['writes']
        completed_total += completed
        assert math.isclose(row['ops_per_s'], completed * 1e9 / row['phase_ns'], abs_tol=1e-6)
        phase = [row['phase_ns'], record['condition'], record['backend'], which, record['repeat']]
        minimum_phase = min(minimum_phase, phase) if minimum_phase else phase
        maximum_phase = max(maximum_phase, phase) if maximum_phase else phase
        for role in ['read', 'write']:
            distribution = row[role + '_latency']
            count = oracle[role + 's'] if which == 'latency' else 0
            hist = distribution['histogram']
            assert distribution['samples'] == sum(n for _, n in hist) == count
            assert all(n > 0 for _, n in hist)
            assert all(hist[i][0] < hist[i + 1][0] for i in range(len(hist) - 1))
            for field, numerator, denominator in [('p50_ns', 1, 2), ('p95_ns', 95, 100),
                                                 ('p99_ns', 99, 100), ('p999_ns', 999, 1000), ('max_ns', 1, 1)]:
                assert distribution[field] == quantile(hist, count, numerator, denominator)
                quantile_checks += 1
            if count:
                observation = [count, record['condition'], record['backend'], role, record['repeat']]
                minimum_positive_samples = min(minimum_positive_samples, observation) if minimum_positive_samples else observation
        selected = record['condition'].startswith('pair') and record['backend'] in ['baseline', 'stack']
        selected |= record['condition'].startswith(('hot', 'uniform90')) and record['backend'] in ['baseline', 'inline', 'parked']
        if selected:
            values = {'repeat': record['repeat'], 'throughput_ops_per_s': completed * 1e9 / row['phase_ns'],
                      'phase_cpu_ns_per_op': row['phase_cpu_ns'] / completed,
                      'full_cpu_ns_per_op': row['full_lifecycle_cpu_ns'] / completed,
                      'phase_ns': row['phase_ns'], 'full_lifecycle_ns': row['full_lifecycle_ns']}
            for role in ['read', 'write']:
                for field in ['samples', 'p95_ns', 'p99_ns', 'p999_ns']:
                    values[f'{role}_{field}'] = row[role + '_latency'][field]
            groups[(record['condition'], record['backend'], which)].append(values)
    selected_results = []
    published = {(r['condition'], r['backend'], r['pass']): r
                 for r in json.loads((DATA / 'summary.json').read_text())}
    summary_checks = 0
    for (condition, backend, which), repeats in sorted(groups.items()):
        assert len(repeats) == 3
        summary = {}
        for field in repeats[0]:
            if field != 'repeat':
                values = [row[field] for row in repeats]
                summary[field] = None if all(v is None for v in values) else stats(values)
        original = published[(condition, backend, which)]
        assert original['repeats'] == 3
        for field, value in summary.items():
            other = original['ops_per_s' if field == 'throughput_ops_per_s' else field]
            if value is None:
                assert other is None
                summary_checks += 1
            else:
                for statistic, number in value.items():
                    assert math.isclose(number, other[statistic], rel_tol=1e-12, abs_tol=1e-6)
                    summary_checks += 1
        selected_results.append({'condition': condition, 'backend': backend, 'pass': which,
                                 'runs': sorted(repeats, key=lambda r: r['repeat']), 'summary': summary})
    result = {'role': 'harness author cross-check; not an independent harness audit',
              'source_commit': receipt['source_commit'], 'processes': len(records),
              'unique_expected_schedule_tuples': len(expected), 'completed_timed_operations': completed_total,
              'quantile_or_null_checks': quantile_checks, 'trace_cases': oracles,
              'selected_summary_values_or_nulls_checked': summary_checks,
              'native_key_table_sha256': {n: sha(struct.pack('<' + 'Q' * n, *keys)) for n, keys in key_tables.items()},
              'minimum_phase': minimum_phase, 'maximum_phase': maximum_phase,
              'minimum_positive_latency_samples': minimum_positive_samples,
              'actual_per_key_final_vectors_archived': False,
              'note': 'Per-key runtime correctness is the harness assertion; this oracle checks the prescribed trace independently.',
              'selected_results': selected_results, 'passed': True}
    (ROOT / 'review/TRACE_AND_RESULTS_REVIEW.json').write_text(json.dumps(result, sort_keys=True, separators=(',', ':')) + '\n')
    print(json.dumps({k: result[k] for k in ['processes', 'quantile_or_null_checks', 'minimum_phase', 'maximum_phase', 'minimum_positive_latency_samples', 'passed']}))


if __name__ == '__main__':
    main()
