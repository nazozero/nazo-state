#!/usr/bin/env python3
"""Independent arithmetic audit; does not import or execute source candidates."""
import argparse
import base64
from collections import defaultdict
import hashlib
import json
import math
from pathlib import Path
import random
import statistics
import zlib

MASK = (1 << 64) - 1
MUL = 0x9E3779B97F4A7C15


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def rol(x, n):
    n %= 64
    return ((x << n) | (x >> ((64 - n) % 64))) & MASK


def digest(h, x, i):
    return (h * MUL + rol(x, i % 64)) & MASK


def decode_samples(record):
    assert record['codec'] == 'delta-index-ns-uvarint-zlib-base64-v1'
    data = zlib.decompress(base64.b64decode(record['payload'], validate=True))
    assert hashlib.sha256(data).hexdigest() == record['uncompressed_sha256']
    integers, offset = [], 0
    while offset < len(data):
        number = 0
        for shift in range(0, 70, 7):
            assert offset < len(data), 'unfinished varint'
            byte = data[offset]
            offset += 1
            number += (byte % 128) * (1 << shift)
            if byte < 128:
                assert number <= MASK and (shift == 0 or byte != 0)
                integers.append(number)
                break
        else:
            raise AssertionError('oversized varint')
    assert len(integers) == 2 * record['count']
    samples, index = [], 0
    for i in range(0, len(integers), 2):
        index += integers[i]
        samples.append((index, integers[i + 1]))
    assert all(a[0] < b[0] for a, b in zip(samples, samples[1:]))
    return samples


def quantiles(values):
    s = sorted(values)
    answer = {'count': len(s)}
    for name, numerator, denominator in [('p50_ns', 1, 2), ('p95_ns', 95, 100),
                                         ('p99_ns', 99, 100), ('p999_ns', 999, 1000)]:
        answer[name] = s[(len(s) * numerator - 1) // denominator] if s else None
    answer['max_ns'] = s[-1] if s else None
    return answer


def reference(n, count, read_pct, seed):
    words = [((i + 1) * 0xD6E8FEB86659FD93) & MASK for i in range(n)]
    sample_state = seed ^ 0xA0761D6478BD642F
    selected = []
    for start in range(0, count, 32):
        sample_state = (sample_state + MUL) & MASK
        z = sample_state
        z = ((z ^ (z >> 30)) * 0xBF58476D1CE4E5B9) & MASK
        z = ((z ^ (z >> 27)) * 0x94D049BB133111EB) & MASK
        z ^= z >> 31
        selected.append(start + z % min(32, count - start))
    sample_set = set(selected)
    state, h, writes = seed, 0, 0
    kinds = bytearray(count)
    pending = {8: 0, 64: 0}
    scans = {8: 0, 64: 0}
    flushes = {8: 0, 64: 0}
    sampled_flushes = {8: 0, 64: 0}
    for i in range(count):
        state = (state ^ (state << 13)) & MASK
        state ^= state >> 7
        state = (state ^ (state << 17)) & MASK
        slot = (state >> 8) % n
        write = state % 100 >= read_pct
        kinds[i] = write
        if write:
            writes += 1
            words[slot] ^= rol(state, 21)
            for limit in pending:
                if pending[limit] == limit:
                    flushes[limit] += 1
                    sampled_flushes[limit] += i in sample_set
                    pending[limit] = 0
                pending[limit] += 1
        else:
            h = digest(h, words[slot], slot)
            for limit in pending:
                scans[limit] += pending[limit]
    final = 0
    for i, value in enumerate(words):
        final = digest(final, value, i)
    return {'indices': selected, 'kinds': kinds, 'writes': writes,
            'read_digest': f'{h:016x}', 'final_digest': f'{final:016x}',
            'scans': scans, 'flushes': flushes, 'sampled_flushes': sampled_flushes,
            'final_pending': pending}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('frozen_repository', type=Path)
    parser.add_argument('output', type=Path)
    args = parser.parse_args()
    repo = args.frozen_repository
    path = repo / 'research/round2-complexity'
    evidence = path / 'evidence'
    build = json.loads((evidence / 'build-screen.json').read_text())
    manifest = json.loads((evidence / 'screen.manifest.json').read_text())
    rows = [json.loads(s) for s in (evidence / 'screen.jsonl').read_text().splitlines()]
    packed = [json.loads(s) for s in (evidence / 'screen.samples.jsonl').read_text().splitlines()]
    assert len(rows) == len(packed) == manifest['complete_rows'] == 228
    assert manifest['status'] == 'complete' and build['status'] == 'built'
    assert build['source_commit'] == manifest['source_commit'] == '3f6ebc0462f7226d4aa4c60ae2fca5e7c7d98e3b'
    assert build['binary_sha256'] == manifest['binary_sha256']
    assert sha(evidence / 'build-screen.json') == manifest['build_manifest_sha256']
    assert 'release: 1.100.0\n' in build['rustc']
    fingerprints = {}
    for file, expected in build['source_sha256'].items():
        observed = sha(repo / file)
        assert observed == expected, file
        fingerprints[file] = observed
    jobs = []
    for rep in range(3):
        for k, d in [(2, 1), (3, 1), (4, 2)]:
            for read_pct in [100, 95, 50, 0]:
                variants = ['direct', 'eager', 'pair', 'lazy8', 'lazy64', 'nazo']
                if k == 3:
                    variants.append('group')
                jobs.extend([[rep, k, d, read_pct, v] for v in variants])
    random.Random(20261129).shuffle(jobs)
    assert jobs == manifest['jobs']
    cached, groups, audit_rows = {}, defaultdict(list), []
    total_samples = 0
    for position, (row, record, job) in enumerate(zip(rows, packed, jobs)):
        assert row['position'] == record['position'] == position
        rep, k, d, read_pct, variant = job
        assert [row['repetition'], row['k'], row['d'], row['read_pct'], row['variant']] == job
        seed = 0x26C01129 + rep * 4099 + k * 131 + d * 17 + read_pct
        count, n = row['operations'], math.comb(2 * k, k)
        assert count == manifest['operations'] == 131072
        assert row['seed'] == seed and row['slots'] == n
        assert row['exit_code'] == 0 and 'failure' not in row
        assert row['formal_hardware_admission'] is False
        assert all(row[x] is None for x in ['pmu_cycles', 'pmu_instructions', 'pmu_cache_misses'])
        assert row['raw_samples_position'] == position and row['all_final_slots_checked'] is True
        assert row['command'][4:] == [variant, str(k), str(d), str(read_pct), str(count), str(seed), 'exploratory']
        key = (rep, k, d, read_pct)
        if key not in cached:
            cached[key] = reference(n, count, read_pct, seed)
        oracle = cached[key]
        assert row['writes'] == oracle['writes'] and row['reads'] == count - oracle['writes']
        assert row['read_digest'] == oracle['read_digest'] and row['final_digest'] == oracle['final_digest']
        samples = decode_samples(record)
        assert [i for i, _ in samples] == oracle['indices']
        assert len(samples) == 4096
        assert row['sampling_seed'] == f'{seed ^ 0xA0761D6478BD642F:016x}'
        assert row['sampling_rule'] == 'one_splitmix_offset_per_32'
        for write, field in [(False, 'read_latency'), (True, 'write_latency')]:
            assert row[field] == quantiles([ns for i, ns in samples if bool(oracle['kinds'][i]) == write])
        total_samples += len(samples)
        f = sum(math.comb(k, i) for i in range(d + 1))
        h = sum(math.comb(2 * k, i) for i in range(d + 1))
        far = sum(math.comb(k, j) ** 2 for j in range(d + 1, k + 1) if math.comb(j - 1, d) % 2)
        rir = variant in ['eager', 'lazy8', 'lazy64']
        updates = oracle['writes'] * (f if rir else int(variant in ['pair', 'group']))
        assert row['hint_updates_including_drain_model_count'] == (None if variant == 'nazo' else updates)
        limit = int(variant[4:]) if variant.startswith('lazy') else None
        for field, source in [('pending_entries_examined_model_count', 'scans'),
                              ('active_flushes_model_count', 'flushes'),
                              ('sampled_flushes_model_count', 'sampled_flushes')]:
            assert row[field] == (oracle[source][limit] if limit else 0)
        capacity = {'direct': 24 + 8 * n, 'pair': 48 + 12 * n,
                    'eager': 56 + 8 * (n + h), 'lazy8': 88 + 8 * (n + h) + 16 * 8,
                    'lazy64': 88 + 8 * (n + h) + 16 * 64, 'group': 768, 'nazo': None}[variant]
        assert row['store_capacity_bytes'] == capacity
        shape_min = 128 + 4 * (n + h) + 72 * n + 8 * n * (2 * f + far)
        assert row['shape_capacity_bytes'] >= shape_min if rir else row['shape_capacity_bytes'] == 0
        assert row['trace_capacity_bytes'] == 24 * count and row['sampling_plan_capacity_bytes'] == count
        inclusive = row['active_ns'] + row['drain_ns']
        assert row['active_and_drain_ns'] == inclusive
        assert sum(ns for _, ns in samples) <= row['active_ns']
        required = inclusive + row['constructor_ns'] + (row['harness_shape_ns'] if rir else 0)
        assert inclusive + row['constructor_ns'] + row['harness_shape_ns'] <= row['child_wall_ns']
        item = {'position': position, 'active_drain_ns': inclusive,
                'recorded_required_setup_active_drain_ns': required,
                'whole_child_wall_ns': row['child_wall_ns'],
                'F': f if rir else None, 'Q': f + far if rir else None,
                'final_pending': oracle['final_pending'][limit] if limit else 0}
        groups[(k, d, read_pct, variant)].append(item)
        audit_rows.append(item)
    summaries = []
    for key, group in sorted(groups.items()):
        k, d, read_pct, variant = key
        summary = {'k': k, 'd': d, 'read_pct': read_pct, 'variant': variant, 'repetitions': len(group)}
        assert len(group) == 3
        for field in ['active_drain_ns', 'recorded_required_setup_active_drain_ns', 'whole_child_wall_ns']:
            values = [row[field] for row in group]
            base = [row[field] for row in groups[(k, d, read_pct, 'direct')]]
            summary[field] = {'min': min(values), 'median': statistics.median(values), 'max': max(values),
                              'median_ratio_to_direct': statistics.median(values) / statistics.median(base)}
        summaries.append(summary)
    result = {'status': 'passed', 'scope': 'independent arithmetic audit of frozen unfinished #19 evidence',
              'source_checkpoint': '1b5bcdfc0eb781f31b51ea8292c8fd1b339af120',
              'original_benchmark_reexecuted': False, 'original_binary_replayed': False,
              'rows': len(rows), 'reference_traces': len(cached), 'samples': total_samples,
              'quantile_objects': len(rows) * 2, 'source_fingerprints': fingerprints,
              'input_sha256': {file: sha(evidence / file) for file in
                               ['build-screen.json', 'screen.manifest.json', 'screen.jsonl', 'screen.samples.jsonl']},
              'checker_sha256': sha(Path(__file__)), 'descriptive_groups': summaries,
              'not_measured_separately': ['store/support deallocation', 'allocator bookkeeping',
                                         'Nazo owned allocation bytes', 'PMU events', 'exclusive physical resources'],
              'timing_interpretation': 'required setup + active + drain is not a complete isolated lifecycle; child wall includes all harness work'}
    assert total_samples == 933888
    args.output.write_text(json.dumps(result, indent=2) + '\n')
    print(json.dumps({k: result[k] for k in ['status', 'rows', 'reference_traces', 'samples', 'quantile_objects']}))


if __name__ == '__main__':
    main()
