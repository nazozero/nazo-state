#!/usr/bin/env python3
"""Independently recheck retained ordinary Store runs; launch no benchmark."""
import argparse
import hashlib
import importlib.util
import json
import math
from pathlib import Path
import statistics

ROOT = Path(__file__).resolve().parents[2]


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def require(condition, message):
    if not condition:
        raise ValueError(message)


def save(path, value):
    with path.open('x') as stream:
        json.dump(value, stream, indent=2, ensure_ascii=False, allow_nan=False)
        stream.write('\n')


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument('--results', type=Path, required=True)
    args = ap.parse_args()
    folder = args.results.resolve()
    plan = json.loads((folder / 'plan.json').read_text())
    marker = json.loads((folder / 'execution-start.json').read_text())
    require(marker['plan_sha256'] == digest(folder / 'plan.json'), 'attempt/plan mismatch')
    for path, expected in plan['source_sha256'].items():
        require(digest(ROOT / path) == expected, 'plan source changed: ' + path)
    cpus = plan['cpus']
    require(len(cpus) == len(set(cpus)) >= 4, 'CPU identity/count mismatch')
    specs = plan['specs']
    require(len(specs) == 60 and len({s['id'] for s in specs}) == 60, 'expected 60 unique runs')
    rows = [json.loads(line) for line in (folder / 'rows.jsonl').read_text().splitlines()]
    require(len(rows) == 60 and len({r['id'] for r in rows}) == 60, 'row coverage mismatch')
    by_id = {r['id']: r for r in rows}
    require(set(by_id) == {s['id'] for s in specs}, 'rows differ from plan')
    receipts = {label: json.loads((folder / (label + '-build.json')).read_text())
                for label in ('base', 's3')}
    require(receipts['base']['rustc'] == receipts['s3']['rustc'], 'compiler mismatch')
    require(receipts['base']['rustc'].startswith('rustc 1.100.0 '), 'wrong compiler')
    require(receipts['base']['actual_rustc'] == receipts['s3']['actual_rustc'], 'actual compiler mismatch')
    require(receipts['base']['environment'] == receipts['s3']['environment'], 'build environment mismatch')
    selected = lambda r: {k: v for k, v in r['source_files'].items()
                          if k == 'src/store.rs' or k.startswith('acceptance/')}
    require(selected(receipts['base']) == selected(receipts['s3']), 'ordinary source/client mismatch')
    for receipt in receipts.values():
        require(digest(Path(receipt['binary'])) == receipt['binary_sha256'], 'binary changed')
        for relative, expected in receipt['source_files'].items():
            require(digest(Path(receipt['source']) / relative) == expected, 'build source changed: ' + relative)
    loader = importlib.util.spec_from_file_location('original_f_verify', ROOT / 'acceptance/verify.py')
    verifier = importlib.util.module_from_spec(loader)
    loader.loader.exec_module(verifier)
    checks, populations = [], []
    for spec in specs:
        row = by_id[spec['id']]
        require(all(row[k] == v for k, v in spec.items()), 'row/spec mismatch')
        rec = json.loads((folder / (spec['id'] + '.json')).read_text())
        require(rec['status'] == 'ok' and rec['returncode'] == 0, 'unsuccessful receipt')
        require(rec['spec'] == spec, 'receipt/spec mismatch')
        require(rec['binary_sha256'] == receipts[spec['variant']]['binary_sha256'], 'receipt/binary mismatch')
        raw = json.loads(rec['stdout'])
        require(raw == row['raw'], 'receipt stdout and retained raw row differ')
        review = verifier.check_output(spec, [raw], len(cpus))
        require(not review['errors'], spec['id'] + ': ' + repr(review['errors']))
        require(all(row[k] == review[k] for k in ('errors', 'blockers', 'metrics')), 'stored review differs')
        m = raw['result']['measurement']
        for role, name in [('all', 'latency'), ('read', 'read_latency'), ('write', 'write_latency')]:
            h = m[name]
            n = h['samples']
            qualified = spec['pass_name'] == 'latency' and n >= 100000
            require((h['p999_ns'] is not None) == qualified, 'independent P99.9 population check failed')
            populations.append(dict(id=spec['id'], phase=spec['pass_name'], role=role,
                                    samples=n, qualified_p999=qualified))
        checks.append(dict(id=spec['id'], errors=review['errors'], blockers=review['blockers']))
    pairs = json.loads((folder / 'pairs.json').read_text())
    require(len(pairs) == 10, 'expected five cells and two passes')
    for pair in pairs:
        picked = [r for r in rows if (r['work'], r['workers'], r['payload'], r['pass_name']) ==
                  (pair['work'], pair['threads'], pair['payload'], pair['pass_name'])]
        require(len(picked) == 6, 'pair cell lacks six processes')
        lookup = {(r['rep'], r['variant']): r['metrics'] for r in picked}
        for name, record in pair['metrics'].items():
            valid = [rep for rep in range(3) if lookup[rep, 's3'][name] is not None
                     and lookup[rep, 'base'][name] not in (None, 0)]
            values = [lookup[rep, 's3'][name] / lookup[rep, 'base'][name] for rep in valid]
            require(record['repetitions'] == valid and record['missing_repetitions'] ==
                    [rep for rep in range(3) if rep not in valid], 'pair qualification identity mismatch')
            require(record['per_rep'] == values, 'pair ratios differ from raw metrics')
            for field, value in [('median', statistics.median(values) if values else None),
                                 ('minimum', min(values) if values else None),
                                 ('maximum', max(values) if values else None)]:
                actual = record[field]
                require(actual == value or (actual is not None and value is not None
                        and math.isclose(actual, value, rel_tol=1e-12)), 'pair summary differs')
    active = [p for p in populations if p['phase'] == 'latency' and p['role'] != 'all' and p['samples']]
    changing = next(p for p in pairs if p['work'] == 'changing_write' and p['pass_name'] == 'throughput')
    warning = (all(x < 1 for x in changing['metrics']['throughput']['per_rep'])
               and all(x > 1 for x in changing['metrics']['cpu_ns_per_op']['per_rep']))
    result = dict(schema='ordinary-store-independent-audit-v1', data_valid=True,
        run_count=60, throughput_runs=sum(r['pass_name'] == 'throughput' for r in rows),
        latency_runs=sum(r['pass_name'] == 'latency' for r in rows), verifier_error_count=0,
        original_f_verifier_sha256=digest(ROOT / 'acceptance/verify.py'),
        auditor_sha256=digest(Path(__file__)), plan_sha256=digest(folder / 'plan.json'),
        rows_sha256=digest(folder / 'rows.jsonl'), pairs_sha256=digest(folder / 'pairs.json'),
        builds={k:dict(git_head=v['git_head'],binary_sha256=v['binary_sha256'],rustc=v['rustc']) for k,v in receipts.items()},
        core_client_identical_files=len(selected(receipts['base'])),
        active_role_latency_populations=len(active),
        qualified_active_role_populations=sum(p['qualified_p999'] for p in active),
        minimum_active_role_samples=min(p['samples'] for p in active),
        every_process_populations=populations, every_process_verification=checks,
        changing_write_4k_throughput_lower_and_cpu_higher_in_all_repetitions=warning,
        performance_clearance=False,
        interpretation='Data validation is not a no-regression verdict; retain all paired variability.',
        tx2_semantics='F scalar two-key +1/-1; payload=64 is a configuration field, not two 64-byte values.',
        measurement_scope='Original F time-based ordinary Store guard; separate throughput and latency processes; no automatic reruns.')
    save(folder / 'independent-audit.json', result)
    print(json.dumps({k: v for k, v in result.items() if k not in
                      ('every_process_populations', 'every_process_verification', 'builds')}, indent=2))


if __name__ == '__main__':
    main()
