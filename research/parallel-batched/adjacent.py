#!/usr/bin/env python3
"""Prepare/run adjacent comparisons of explicitly bound ELF variants.

Example variant: --variant s3:nazo_parallel:/absolute/build/s3/build.json
Cases: --cases changing_write:4:4096,mixed20:2:64

Each case/repetition is one excluded block; passes are separate processes and
variant order rotates by repetition. Three rounds with four variants are NOT
a completely position-balanced Latin design. No engine runs without --execute.
"""
import argparse
import fcntl
import json
import math
import os
from pathlib import Path
import random
import re
import statistics
import subprocess
import sys
import time

sys.dont_write_bytecode = True
HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from run import readings, save, sha
from verify import PERIOD, ROLES, metric, require, validate

ENGINE_NAMES = ('nazo', 'nazo_parallel', 'kevy')
COMPARISONS = (('s3', 'base'), ('s4', 'base'), ('s4', 's3'),
               ('s3', 'kevy'), ('s4', 'kevy'), ('base', 'kevy'))
METRICS = ['ops_s', 'cpu_ns_op', 'worker_cpu_ns_op']
METRICS += [f'{where}.{name}' for where in ('sampled_peak', 'memory_before', 'memory_after')
            for name in ('rss_kib', 'pss_kib')]
METRICS += [f'roles.{role}.{boundary}.{q}' for role in ROLES
            for boundary in ('request', 'api') for q in ('p95_ns', 'p99_ns', 'p999_ns')]


def parse_variant(value):
    parts = value.split(':', 2)
    require(len(parts) == 3, 'variant must be LABEL:ENGINE:/absolute/build.json')
    label, engine, filename = parts
    require(re.fullmatch(r'[A-Za-z0-9_-]+', label) is not None, 'invalid variant label')
    require(engine in ENGINE_NAMES, 'unknown variant engine')
    path = Path(filename)
    require(path.is_absolute(), 'variant build receipt must be absolute')
    return dict(label=label, engine=engine, build_path=str(path.resolve()))


def parse_case(value):
    fields = value.split(':')
    require(len(fields) == 3, 'case must be WORK:CALLERS:PAYLOAD')
    work, threads, payload = fields[0], int(fields[1]), int(fields[2])
    require(work in PERIOD and threads in (1, 2, 4, 8) and payload in (64, 4096), 'invalid case')
    return dict(work=work, threads=threads, payload=payload)


def paired(rows, expected_repetitions):
    output = []
    cells = sorted({tuple(row[k] for k in ('work', 'threads', 'payload', 'pass')) for row in rows})
    for cell in cells:
        selected = [row for row in rows if tuple(row[k] for k in ('work', 'threads', 'payload', 'pass')) == cell]
        by = {(row['rep'], row['variant']): row for row in selected}
        require(len(by) == len(selected), 'duplicate case/repetition/variant')
        labels = {row['variant'] for row in selected}
        for numerator, denominator in COMPARISONS:
            if numerator not in labels or denominator not in labels:
                continue
            require(all((rep, label) in by for rep in range(expected_repetitions)
                        for label in (numerator, denominator)), 'missing paired repetition')
            values = {}
            for name in METRICS:
                ratios, valid, missing, absolute = [], [], [], []
                for rep in range(expected_repetitions):
                    left = metric(by[rep, numerator], name)
                    right = metric(by[rep, denominator], name)
                    absolute.append(dict(rep=rep, numerator=left, denominator=right))
                    if left is None or right is None or right <= 0:
                        missing.append(rep)
                    else:
                        require(math.isfinite(left) and math.isfinite(right), 'nonfinite metric')
                        ratios.append(left / right)
                        valid.append(rep)
                values[name] = dict(repetitions=valid, per_rep=ratios, absolute_per_rep=absolute,
                    missing_repetitions=missing, median=statistics.median(ratios) if ratios else None,
                    minimum=min(ratios) if ratios else None, maximum=max(ratios) if ratios else None,
                    favorable=sum(x > 1 if name == 'ops_s' else x < 1 for x in ratios))
            output.append(dict(zip(('work', 'threads', 'payload', 'pass'), cell)) |
                          dict(ratio=numerator + '/' + denominator, metrics=values))
    return output


def bind_builds(variants, harness):
    builds, receipts = {}, {}
    for variant in variants:
        path = Path(variant['build_path'])
        record = json.loads(path.read_text())
        label, engine = variant['label'], variant['engine']
        require(record['rustc'].startswith('rustc 1.100.0 ') and record['source_unchanged_during_build'], f'{label}: unqualified build')
        require(engine in record['engines'], f'{label}: engine was not compiled')
        require(Path(record['binary']).is_absolute(), f'{label}: ELF path must be absolute')
        require(sha(Path(record['binary'])) == record['binary_sha256'], f'{label}: executable differs from build receipt')
        for name in ('main.rs', 'Cargo.toml', 'Cargo.lock'):
            require(record['source_files']['research/parallel-batched/' + name] == harness[name], f'{label}: harness differs: {name}')
        builds[label] = record
        receipts[label] = dict(path=str(path), sha256=sha(path))
    first = next(iter(builds.values()))
    for label, record in builds.items():
        require(record['rustc'] == first['rustc'], f'{label}: compiler differs')
        require(record['build_environment'] == first['build_environment'], f'{label}: build flags/environment differ')
    # The baseline may omit the harness parallel feature; source inputs remain
    # identical and the selected engine must be present in its actual receipt.
    return builds, receipts


def check_config(raw, spec, options, directory):
    config = raw['config']
    expected = dict(engine=spec['engine'], threads=spec['threads'], payload=spec['payload'],
        work=spec['work'], **{'pass': spec['pass']}, operations_per_thread=spec['operations_per_thread'],
        keys=options['keys'], seed=spec['seed'], shards=options['shards'], directory=str(directory),
        cpus=options['cpus'], stop_mode='keep-callers', fault_kind='none')
    require(all(config[k] == v for k, v in expected.items()), 'reported configuration differs from exact command')


def audit_output(directory):
    """Read-only arithmetic/identity reconstruction; never invokes a binary."""
    plan = json.loads((directory / 'plan.json').read_text())
    builds = json.loads((directory / 'builds.json').read_text())
    build_receipts = json.loads((directory / 'build-receipt-hashes.json').read_text())
    require(set(builds) == set(build_receipts) == {v['label'] for v in plan['variants']}, 'archived build variant set')
    for label, build in builds.items():
        require(build['rustc'].startswith('rustc 1.100.0 ') and build['source_unchanged_during_build'], 'unqualified archived build')
        require(all(build['source_files']['research/parallel-batched/' + name] == plan['source_sha256'][name]
                    for name in ('main.rs', 'Cargo.toml', 'Cargo.lock')), 'archived build/harness mismatch')
    for name in ('adjacent.py', 'run.py', 'verify.py'):
        require(sha(directory / ('source-' + name)) == plan['source_sha256'][name], 'archived controller source differs')
    rows = [json.loads(line) for line in (directory / 'rows.jsonl').read_text().splitlines()]
    require(len(rows) == len(plan['specs']), 'incomplete recorded plan')
    reviews = []
    for row, spec in zip(rows, plan['specs']):
        require(all(row[k] == v for k, v in spec.items()), 'row differs from planned identity')
        receipt = json.loads((directory / (row['id'] + '.json')).read_text())
        require(receipt['spec'] == spec and receipt['status'] == 'ok' and receipt['returncode'] == 0, 'failed/mismatched receipt')
        require(receipt['binary_sha256'] == builds[spec['variant']]['binary_sha256'], 'receipt ELF identity differs')
        require(receipt['variant_build_receipt'] == build_receipts[spec['variant']], 'receipt build identity differs')
        raw = json.loads(receipt['stdout'])
        require(all(row[k] == v for k, v in raw.items()), 'row differs from raw stdout')
        check_config(raw, spec, plan['options'], directory / 'data' / spec['id'])
        review = validate(raw)
        if plan['options']['minimum_samples']:
            require(all(h['samples'] >= plan['options']['minimum_samples'] and h['p999_ns'] is not None
                        for role in ROLES if raw['roles'][role]['operations']
                        for h in (raw['roles'][role]['request'], raw['roles'][role]['api'])), 'unqualified requested tail')
        reviews.append(dict(id=spec['id'], variant=spec['variant'], **review))
    require(reviews == json.loads((directory / 'verification.json').read_text()), 'stored validation differs')
    comparisons = paired(rows, plan['options']['repetitions'])
    require(comparisons == json.loads((directory / 'pairs.json').read_text()), 'stored paired arithmetic differs')
    report = dict(passed=True, processes=len(rows), actual_operations=sum(r['operations'] for r in reviews),
        qualified_populations=sum(r['qualified_populations'] for r in reviews),
        memory_samples=sum(r['memory_samples'] for r in reviews), paired_cells=len(comparisons),
        comparison='adjacent variant rotation; not a complete Latin balance with three rounds and four variants')
    print(json.dumps(report))
    return report


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument('--variant', action='append', help='repeat LABEL:ENGINE:/absolute/build.json; standard ratio labels: base,s3,s4,kevy')
    ap.add_argument('--cases', help='comma separated WORK:CALLERS:PAYLOAD')
    ap.add_argument('--out', type=Path)
    ap.add_argument('--passes', default='throughput')
    ap.add_argument('--repetitions', type=int, default=3)
    ap.add_argument('--operations', type=int, default=2000)
    ap.add_argument('--minimum-samples', type=int, default=0, help='latency only; use 100000 or more to derive per-role quotas')
    ap.add_argument('--keys', type=int, default=1024)
    ap.add_argument('--shards', type=int, default=256)
    ap.add_argument('--seed', type=int, default=490168)
    ap.add_argument('--cpus')
    ap.add_argument('--housekeeping', type=int)
    ap.add_argument('--timeout', type=int, default=2400)
    ap.add_argument('--lock', type=Path, default=Path('/tmp/nazo-state-round5-timing.lock'))
    ap.add_argument('--execute', action='store_true')
    ap.add_argument('--audit', type=Path, help='read-only verify an already completed output directory')
    args = ap.parse_args()
    if args.audit:
        require(not args.execute, '--audit never executes engines')
        with args.lock.open('a') as lock:
            fcntl.flock(lock, fcntl.LOCK_EX)
            audit_output(args.audit.resolve())
        return
    require(args.variant and args.cases and args.out, '--variant, --cases and --out are required for a plan')
    variants = [parse_variant(x) for x in args.variant]
    labels = [v['label'] for v in variants]
    require(len(labels) == len(set(labels)), 'duplicate variant label')
    cases = [parse_case(value) for value in args.cases.split(',')]
    require(len(cases) == len({tuple(c.values()) for c in cases}), 'duplicate case')
    passes = args.passes.split(',')
    require(set(passes) <= {'throughput', 'latency'} and len(set(passes)) == len(passes), 'invalid/duplicate pass')
    require(args.repetitions > 0 and args.operations > 0 and args.timeout > 0, 'nonpositive run size')
    require(args.minimum_samples == 0 or (args.minimum_samples >= 100000 and passes == ['latency']), 'P99.9 qualification needs a separate latency pass with at least 100000 samples per role')
    max_threads = max(c['threads'] for c in cases)
    require(args.keys >= max_threads * 2 and args.shards > 0 and args.shards & (args.shards - 1) == 0, 'invalid key/shard count')
    affinity = sorted(os.sched_getaffinity(0))
    cpus = list(map(int, args.cpus.split(','))) if args.cpus else affinity[:max_threads]
    process_cpus = cpus + ([args.housekeeping] if args.housekeeping is not None else [])
    require(len(cpus) >= max_threads and len(set(cpus)) == len(cpus) and set(process_cpus) <= set(affinity), 'unavailable/duplicate worker CPUs')
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=True)
    options = dict(passes=passes, repetitions=args.repetitions, operations=args.operations,
        minimum_samples=args.minimum_samples, keys=args.keys, shards=args.shards, seed=args.seed,
        cpus=cpus, process_cpus=process_cpus, timeout=args.timeout, lock=str(args.lock.resolve()), stop_mode='keep-callers')
    inputs = {name: sha(HERE / name) for name in ('adjacent.py', 'run.py', 'verify.py', 'main.rs', 'Cargo.toml', 'Cargo.lock')}
    blocks = [dict(**case, rep=rep, seed=args.seed+rep) for rep in range(args.repetitions) for case in cases]
    random.Random(args.seed).shuffle(blocks)
    specs, omitted = [], []
    for block_id, block in enumerate(blocks):
        available = [v for v in variants if not (v['engine'] == 'kevy' and block['work'] == 'mixed_tx')]
        for v in variants:
            if v not in available:
                omitted.append(dict(block=block_id, **block, variant=v['label'], reason='Kevy cross-shard crash atomicity is not asserted equivalent'))
        if not available:
            continue
        rotate = block['rep'] % len(available)
        available = available[rotate:] + available[:rotate]
        operations = args.operations
        if args.minimum_samples:
            period = PERIOD[block['work']]
            rarest = min(period.count(i) for i in set(period))
            needed = math.ceil(args.minimum_samples * len(period) / (rarest * block['threads']))
            operations = math.ceil(needed / 20) * 20
        order = 0
        for pass_name in passes:
            for v in available:
                ident = f'{len(specs):04d}-r{block["rep"]}-{v["label"]}-{block["work"]}-t{block["threads"]}-s{block["payload"]}-{pass_name}'
                specs.append(dict(**block, **{'pass': pass_name}, variant=v['label'], engine=v['engine'],
                    operations_per_thread=operations, block=block_id, within_block=order, id=ident))
                order += 1
    require(specs, 'plan has no comparable processes')
    plan = dict(schema='parallel-batched-adjacent-v1', variants=variants, cases=cases, options=options,
        source_sha256=inputs, specs=specs, omitted=omitted, standard_comparisons=[list(x) for x in COMPARISONS],
        order_design='one case/repetition block; adjacent variants rotate by repetition; three rounds with four variants are not a completely position-balanced Latin design',
        population='minimum per-caller common prefix, then all real requests through common stop and final drain; unequal caller weights retained')
    if (out / 'plan.json').exists():
        require(json.loads((out / 'plan.json').read_text()) == plan, 'existing plan differs; choose another output directory')
    else:
        save(out / 'plan.json', plan)
    print(json.dumps(dict(plan=str(out / 'plan.json'), processes=len(specs), blocks=len({s['block'] for s in specs}),
                         variant_order='adjacent rotation, not complete Latin balance', execute=args.execute)), flush=True)
    if not args.execute:
        return
    require(all(path.name == 'plan.json' for path in out.iterdir()), 'output contains a previous attempt or other files; no retry or overwrite')
    require(not os.environ.get('LD_PRELOAD'), 'ranking runner refuses unrecorded LD_PRELOAD instrumentation')
    with args.lock.open('a') as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        with (out / 'execution-start.json').open('x') as stream:
            json.dump(dict(start_utc_ns=time.time_ns(), plan_sha256=sha(out / 'plan.json')),
                      stream, indent=2, allow_nan=False)
            stream.write('\n')
        builds, receipt_hashes = bind_builds(variants, inputs)
        mount = subprocess.check_output(['findmnt', '-n', '-T', str(out), '-o', 'FSTYPE,SOURCE'], text=True).strip()
        require(mount.split()[0] not in ('tmpfs', 'ramfs'), 'WAL/output requires a persistent filesystem')
        save(out / 'builds.json', builds)
        save(out / 'build-receipt-hashes.json', receipt_hashes)
        save(out / 'environment.json', dict(affinity=affinity, worker_cpus=cpus, process_cpus=process_cpus,
            filesystem=mount, uname=subprocess.check_output(['uname', '-a'], text=True).strip(),
            before_all=readings(), physical_exclusivity='unknown', physical_core_topology='not asserted from guest CPU IDs',
            physical_power_loss='not tested', source_sha256=inputs, order_design=plan['order_design']))
        for name in ('adjacent.py', 'run.py', 'verify.py'):
            (out / ('source-' + name)).write_bytes((HERE / name).read_bytes())
    data = out / 'data'
    data.mkdir(exist_ok=True)
    rows, reviews = [], []
    with args.lock.open('a') as lock:
        for block_id in dict.fromkeys(s['block'] for s in specs):
            fcntl.flock(lock, fcntl.LOCK_EX)
            try:
                for spec in (s for s in specs if s['block'] == block_id):
                    build = builds[spec['variant']]
                    binary = Path(build['binary'])
                    directory = data / spec['id']
                    command = [str(binary), '--engine', spec['engine'], '--work', spec['work'],
                        '--threads', str(spec['threads']), '--payload', str(spec['payload']), '--pass', spec['pass'],
                        '--operations', str(spec['operations_per_thread']), '--keys', str(args.keys),
                        '--shards', str(args.shards), '--seed', str(spec['seed']), '--stop-mode', 'keep-callers',
                        '--cpus', ','.join(map(str, cpus)), '--directory', str(directory)]
                    receipt = dict(id=spec['id'], spec=spec, argv=command, binary_sha256=build['binary_sha256'],
                        variant_build_receipt=receipt_hashes[spec['variant']], before=readings(), start_utc_ns=time.time_ns(), status='running')
                    try:
                        require(sha(binary) == build['binary_sha256'], 'ELF changed before process')
                        require(all(sha(HERE / name) == digest for name, digest in inputs.items()), 'harness/controller inputs changed after plan')
                        result = subprocess.run(command, text=True, capture_output=True, timeout=args.timeout,
                            preexec_fn=lambda: os.sched_setaffinity(0, process_cpus))
                        receipt.update(returncode=result.returncode, stdout=result.stdout, stderr=result.stderr)
                        require(result.returncode == 0, f'{spec["id"]}: engine exited {result.returncode}')
                        raw = json.loads(result.stdout)
                        check_config(raw, spec, options, directory)
                        review = validate(raw)
                        if args.minimum_samples:
                            for role in ROLES:
                                if raw['roles'][role]['operations']:
                                    for boundary in ('request', 'api'):
                                        h = raw['roles'][role][boundary]
                                        require(h['samples'] >= args.minimum_samples and h['p999_ns'] is not None, 'active role lacks its own qualified tail samples')
                        row = {**spec, **raw}
                        rows.append(row)
                        reviews.append(dict(id=spec['id'], variant=spec['variant'], **review))
                        with (out / 'rows.jsonl').open('a') as stream:
                            stream.write(json.dumps(row, separators=(',', ':')) + '\n')
                        receipt['status'] = 'ok'
                        print(f'{len(rows)}/{len(specs)} {spec["id"]} {raw["ops_s"]:.1f} op/s, {raw["cpu_ns_op"]:.1f} CPU ns/op', flush=True)
                    except BaseException as exc:
                        receipt.update(status='failed', error=repr(exc))
                        if isinstance(exc, subprocess.TimeoutExpired):
                            def partial(value):
                                return value.decode(errors='replace') if isinstance(value, bytes) else value
                            receipt.update(returncode=None, stdout=partial(exc.stdout), stderr=partial(exc.stderr))
                        raise
                    finally:
                        receipt.update(end_utc_ns=time.time_ns(), after=readings())
                        save(out / (spec['id'] + '.json'), receipt)
            finally:
                fcntl.flock(lock, fcntl.LOCK_UN)
    with args.lock.open('a') as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        comparisons = paired(rows, args.repetitions)
        save(out / 'verification.json', reviews)
        save(out / 'pairs.json', comparisons)
    print(json.dumps(dict(complete=True, processes=len(rows), paired_cells=len(comparisons), output=str(out))))


if __name__ == '__main__':
    main()
