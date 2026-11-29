"""Exact external oracle for both rootless Rust refinements.

The bitset poset/ideal generator is shared with the accepted independent
check_prototype.py, not with any candidate implementation. No graph oracle is
passed to Rust: input contains only actual maximal predecessor handles.
"""
import argparse
import hashlib
import json
import subprocess
from pathlib import Path
from check_prototype import ideals, predecessors


def main():
    p = argparse.ArgumentParser()
    p.add_argument('--frozen', required=True)
    p.add_argument('--pair', required=True)
    p.add_argument('--max-n', type=int, default=8)
    p.add_argument('--out', required=True)
    a = p.parse_args()
    assert 1 <= a.max_n <= 8
    commands = {'dense': [a.frozen, 'dense'], 'runs': [a.frozen, 'runs'], 'pair': [a.pair]}
    processes = {k: subprocess.Popen(v, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                     text=True, bufsize=1) for k, v in commands.items()}
    counts = [0] * (a.max_n + 1)
    relation_answers = algebra_cases = retained_ideal_checks = 0
    max_dense_burst = max_run_burst = max_run_reads = max_dense_reads = 0
    sizes = {}

    def run(name, parents):
        process = processes[name]
        process.stdin.write(' '.join(map(str, parents)) + '\n')
        process.stdin.flush()
        line = process.stdout.readline()
        assert line, (name, 'unexpected exit')
        return json.loads(line)

    def visit(rows, parents):
        nonlocal relation_answers, algebra_cases, retained_ideal_checks
        nonlocal max_dense_burst, max_run_burst, max_run_reads, max_dense_reads, sizes
        if rows:
            n = len(rows)
            counts[n] += 1
            outputs = {name: run(name, parents) for name in processes}
            expected = [mask | (1 << i) for i, mask in enumerate(rows)]
            expected_joins = [x | y for x in expected for y in expected]
            expected_meets = [x & y for x in expected for y in expected]
            for name, out in outputs.items():
                assert 'error' not in out, (name, rows, out)
                assert out['closures'] == expected, (name, rows, out)
                assert out['joins'] == expected_joins, (name, rows, out)
                assert out['meets'] == expected_meets, (name, rows, out)
                relation_answers += n * n
                algebra_cases += 2 * n * n
            dense, runs, pair = outputs['dense'], outputs['runs'], outputs['pair']
            for field in ('colors', 'recourse', 'closures', 'snapshots', 'joins', 'meets', 'finalized'):
                assert dense[field] == runs[field], (field, rows)
            assert max(runs['new_records']) <= 2
            assert sum(dense['finalized']) <= n
            assert dense['records'] == dense['frozen']
            assert runs['records'] <= runs['frozen']
            assert sum(runs['new_records']) == runs['records']
            max_dense_burst = max(max_dense_burst, *dense['new_records'])
            max_run_burst = max(max_run_burst, *runs['new_records'])
            max_run_reads = max(max_run_reads, *(c[1] for c in runs['costs']))
            max_dense_reads = max(max_dense_reads, *(c[1] for c in dense['costs']))
            stamps = pair['stamps']
            assert all(max(stamp) == i + 1 for i, stamp in enumerate(stamps))
            for k, ((left, right), frontier) in enumerate(zip(dense['snapshots'], pair['frontiers']), 1):
                assert left & right == 0 and left | right == (1 << k) - 1
                for chain in (left, right):
                    members = [i for i in range(k) if chain >> i & 1]
                    assert all(rows[v] >> u & 1 for j, u in enumerate(members) for v in members[j+1:])
                frozen = max(frontier)
                assert frozen <= k
                if frozen:
                    assert min(frontier) > 0
                    x, y = sorted(v - 1 for v in frontier)
                    assert x != y and not(rows[y] >> x & 1)
                # Reinterpret ALL old ideals against every later event stamp.
                for ideal in ideals(rows[:k]):
                    cert = [max((stamps[i][c] for i in range(k) if ideal >> i & 1), default=0)
                            for c in (0, 1)]
                    assert max(cert) <= frozen or cert[0] == cert[1]
                    decoded = sum(1 << i for i, stamp in enumerate(stamps)
                                  if stamp[0] <= cert[0] and stamp[1] <= cert[1])
                    assert decoded == ideal, (rows, k, ideal, cert, stamps)
                    retained_ideal_checks += 1
            sizes = {'dense_row_bytes': dense['row_bytes'], 'run_bytes': runs['run_bytes'],
                     'tagged_certificate_bytes': dense['certificate_bytes'],
                     'pair_stamp_bytes': pair['stamp_bytes']}
        if len(rows) < a.max_n:
            for pred, maximal in predecessors(rows):
                visit(rows + [pred], parents + [maximal])

    try:
        visit([], [])
        negative = [0, 0, 3, 4, 4, 4]
        for name in processes:
            assert run(name, negative).get('error') == 'width exceeds two'
            assert run(name, [0, 0, 3, 1, 12])['closures'] == run(name, [0, 0, 3, 1, 15])['closures']
    finally:
        for process in processes.values():
            process.stdin.close()
            assert process.wait(timeout=5) == 0
    root = Path(__file__).resolve().parent
    result = {
        'status': 'all assertions passed', 'max_n': a.max_n, 'posets_by_size': counts,
        'traces_per_backend': sum(counts), 'backends': list(commands),
        'principal_membership_answers_across_backends': relation_answers,
        'cross_version_union_intersection_cases_across_backends': algebra_cases,
        'pair_all_historical_ideal_decodes': retained_ideal_checks,
        'maximum_dense_records_per_insert': max_dense_burst,
        'maximum_run_records_per_insert': max_run_burst,
        'maximum_dense_index_reads_per_insert': max_dense_reads,
        'maximum_run_index_reads_per_insert': max_run_reads,
        'layout': sizes,
        'source_sha256': {name: hashlib.sha256((root / name).read_bytes()).hexdigest()
                          for name in ('frozen_cuts.rs', 'pair_clock.rs', 'check_refinements.py', 'check_prototype.py')},
        'binary_sha256': {name: hashlib.sha256(Path(path).read_bytes()).hexdigest()
                          for name, path in [('frozen', a.frozen), ('pair', a.pair)]},
        'evidence': 'finite exact comparison, not timing or a proof-kernel formalization',
    }
    Path(a.out).write_text(json.dumps(result, indent=2) + '\n')
    print(json.dumps(result, indent=2))


if __name__ == '__main__':
    main()
