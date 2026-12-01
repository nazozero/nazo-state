#!/usr/bin/env python3
"""Prepare a paired plan; execute only with --execute, holding the project lock."""
import argparse
import fcntl
import hashlib
import json
import math
import os
from pathlib import Path
import random
import subprocess
import time

from verify import PERIOD, ROLES, require, summarize, validate

HERE = Path(__file__).resolve().parent
SOURCE = HERE.parents[1]
ENGINES = ('nazo', 'nazo_parallel', 'kevy')


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def save(path, data):
    path.write_text(json.dumps(data, indent=2, ensure_ascii=False, allow_nan=False) + '\n')


def readings():
    paths = ['/proc/pressure/cpu', '/proc/pressure/io', '/sys/fs/cgroup/cpu.stat',
             '/sys/fs/cgroup/cpu/cpu.stat', '/sys/fs/cgroup/cpu.max',
             '/sys/fs/cgroup/cpu/cpu.cfs_quota_us']
    result = {p: Path(p).read_text().strip() for p in paths if Path(p).is_file()}
    result['proc_stat_cpu'] = Path('/proc/stat').read_text().splitlines()[0]
    return result


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument('--out', type=Path, required=True)
    ap.add_argument('--build', type=Path, default=SOURCE / 'target/parallel-batched/build.json')
    ap.add_argument('--engines', default=','.join(ENGINES))
    ap.add_argument('--works', default='changing_write,mixed20,mixed_tx')
    ap.add_argument('--threads', default='1,4')
    ap.add_argument('--payloads', default='64,4096')
    ap.add_argument('--passes', default='throughput')
    ap.add_argument('--repetitions', type=int, default=3)
    ap.add_argument('--operations', type=int, default=1000,
                    help='minimum real operations per caller; common-stop may execute more')
    ap.add_argument('--minimum-samples', type=int, default=0,
                    help='latency-only: derive each caller quota so every active role has >= this many samples')
    ap.add_argument('--keys', type=int, default=128)
    ap.add_argument('--shards', type=int, default=256)
    ap.add_argument('--seed', type=int, default=490166)
    ap.add_argument('--cpus', help='worker guest CPU allowlist; defaults to first available CPUs')
    ap.add_argument('--housekeeping', type=int, help='optional extra guest CPU allowed for parent sampler')
    ap.add_argument('--timeout', type=int, default=2400)
    ap.add_argument('--lock', type=Path, default=Path('/tmp/nazo-state-round5-timing.lock'))
    ap.add_argument('--execute', action='store_true')
    args = ap.parse_args()
    works, engines = args.works.split(','), args.engines.split(',')
    threads, payloads = [int(x) for x in args.threads.split(',')], [int(x) for x in args.payloads.split(',')]
    passes = args.passes.split(',')
    require(all(x in PERIOD for x in works) and len(set(works)) == len(works), 'invalid/duplicate workload')
    require(all(x in ENGINES for x in engines) and len(set(engines)) == len(engines), 'invalid/duplicate engine')
    require(all(x in ('throughput', 'latency') for x in passes) and len(set(passes)) == len(passes), 'invalid passes')
    require(all(x in (1, 2, 4, 8) for x in threads) and all(x in (64, 4096) for x in payloads), 'invalid caller/payload')
    require(args.repetitions > 0 and args.operations > 0 and args.keys >= max(threads) * 2, 'invalid plan size')
    require(args.minimum_samples == 0 or (args.minimum_samples >= 100000 and passes == ['latency']), 'qualified tails require separate latency pass and >=100000 role samples')
    allowed = sorted(os.sched_getaffinity(0))
    cpus = [int(x) for x in args.cpus.split(',')] if args.cpus else allowed[:max(threads)]
    require(len(cpus) >= max(threads) and len(set(cpus)) == len(cpus) and set(cpus) <= set(allowed), 'unavailable worker CPUs')
    process_cpus = cpus + ([args.housekeeping] if args.housekeeping is not None else [])
    require(set(process_cpus) <= set(allowed), 'unavailable housekeeping CPU')
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=True)
    build_path = args.build.resolve()
    blocks = [dict(rep=r, work=w, threads=t, payload=s, **{'pass': p}, seed=args.seed+r)
              for r in range(args.repetitions) for w in works for t in threads for s in payloads for p in passes]
    random.Random(args.seed).shuffle(blocks)
    specs = []
    for block_id, block in enumerate(blocks):
        variants = [e for e in engines if not (e == 'kevy' and block['work'] == 'mixed_tx')]
        if not variants:
            continue
        offset = block['rep'] % len(variants)
        variants = variants[offset:] + variants[:offset]
        operations = args.operations
        if args.minimum_samples:
            period = PERIOD[block['work']]
            rarest = min(period.count(i) for i in set(period))
            needed = math.ceil(args.minimum_samples * len(period) / rarest / block['threads'])
            operations = math.ceil(needed / 20) * 20
        for order, engine in enumerate(variants):
            ident = f'{len(specs):04d}-r{block["rep"]}-{engine}-{block["work"]}-t{block["threads"]}-s{block["payload"]}-{block["pass"]}'
            specs.append(dict(**block, block=block_id, within_block=order, engine=engine,
                              operations_per_thread=operations, id=ident))
    options = dict(works=works, engines=engines, threads=threads, payloads=payloads, passes=passes,
                   repetitions=args.repetitions, operations=args.operations, keys=args.keys, shards=args.shards,
                   seed=args.seed, cpus=cpus, process_cpus=process_cpus, minimum_samples=args.minimum_samples,
                   stop_mode='keep-callers', timeout=args.timeout, build=str(build_path), lock=str(args.lock.resolve()))
    identity = {p: sha(HERE / p) for p in ('run.py', 'verify.py', 'main.rs', 'Cargo.toml', 'Cargo.lock')}
    plan = dict(schema='nazo-parallel-batched-plan-v1', options=options, source_sha256=identity, specs=specs,
                qualifications='one process/role/boundary at least 100000 observations for P99.9; no pooling')
    plan_path = out / 'plan.json'
    if plan_path.exists():
        require(json.loads(plan_path.read_text()) == plan, 'existing plan differs; choose a new output directory')
    else:
        save(plan_path, plan)
    print(json.dumps(dict(plan=str(plan_path), processes=len(specs), blocks=len({s['block'] for s in specs}), execute=args.execute)), flush=True)
    if not args.execute:
        return
    require(not (out / 'rows.jsonl').exists() and not list(out.glob('[0-9][0-9][0-9][0-9]-*.json')), 'prior attempt exists; no automatic retry or overwrite')
    build = json.loads(build_path.read_text())
    require(build['rustc'].startswith('rustc 1.100.0 ') and build['source_unchanged_during_build'], 'unqualified build')
    require(set(engines) <= set(build['engines']), 'planned engine not compiled; baseline requires --engines nazo,kevy')
    binary = Path(build['binary'])
    require(sha(binary) == build['binary_sha256'], 'executable differs from build receipt')
    for name in ('main.rs', 'Cargo.toml', 'Cargo.lock'):
        key = 'research/parallel-batched/' + name
        require(build['source_files'][key] == identity[name], 'build does not contain planned harness')
    fs = subprocess.check_output(['findmnt', '-n', '-T', str(out), '-o', 'FSTYPE,SOURCE'], text=True).strip()
    require(fs.split()[0] not in ('tmpfs', 'ramfs'), 'persistent benchmark requires a disk-backed filesystem')
    save(out / 'build.json', build)
    save(out / 'environment.json', dict(affinity=allowed, worker_cpus=cpus, process_cpus=process_cpus,
        filesystem=fs, uname=subprocess.check_output(['uname', '-a'], text=True).strip(), counters=readings(),
        physical_exclusivity='unknown', physical_core_topology='not asserted from guest CPU IDs',
        physical_power_loss='not tested', source_sha256=identity))
    (out / 'run-source.py').write_bytes(Path(__file__).read_bytes())
    data = out / 'data'
    data.mkdir(exist_ok=True)
    rows = []
    reviews = []
    block_ids = list(dict.fromkeys(s['block'] for s in specs))
    with args.lock.open('a') as lock:
        for block in block_ids:
            fcntl.flock(lock, fcntl.LOCK_EX)
            try:
                for spec in (s for s in specs if s['block'] == block):
                    cmd = [str(binary), '--engine', spec['engine'], '--work', spec['work'],
                           '--threads', str(spec['threads']), '--payload', str(spec['payload']),
                           '--pass', spec['pass'], '--operations', str(spec['operations_per_thread']),
                           '--keys', str(args.keys), '--shards', str(args.shards), '--seed', str(spec['seed']),
                           '--stop-mode', 'keep-callers', '--cpus', ','.join(map(str, cpus)),
                           '--directory', str(data / spec['id'])]
                    rec = dict(id=spec['id'], spec=spec, argv=cmd, binary_sha256=build['binary_sha256'],
                               before=readings(), start_utc_ns=time.time_ns(), status='running')
                    try:
                        require(sha(binary) == build['binary_sha256'], 'ELF changed before process')
                        p = subprocess.run(cmd, text=True, capture_output=True, timeout=args.timeout,
                                           preexec_fn=lambda: os.sched_setaffinity(0, process_cpus))
                        rec.update(returncode=p.returncode, stdout=p.stdout, stderr=p.stderr)
                        require(p.returncode == 0, f'{spec["id"]}: engine exited {p.returncode}')
                        measured = json.loads(p.stdout)
                        review = validate(measured)
                        require(measured['config']['engine'] == spec['engine'] and measured['config']['operations_per_thread'] == spec['operations_per_thread'], 'measured config mismatch')
                        if args.minimum_samples:
                            for role in ROLES:
                                if measured['roles'][role]['operations']:
                                    for boundary in ('api', 'request'):
                                        h = measured['roles'][role][boundary]
                                        require(h['samples'] >= args.minimum_samples and h['p999_ns'] is not None, 'unqualified active role')
                        row = {**spec, **measured}
                        rows.append(row)
                        reviews.append(dict(id=spec['id'], **review))
                        with (out / 'rows.jsonl').open('a') as stream:
                            stream.write(json.dumps(row, separators=(',', ':')) + '\n')
                        rec['status'] = 'ok'
                        print(f'{len(rows)}/{len(specs)} {spec["id"]} {row["ops_s"]:.1f} op/s, {row["cpu_ns_op"]:.1f} CPU ns/op', flush=True)
                    except BaseException as exc:
                        rec.update(status='failed', error=repr(exc))
                        if isinstance(exc, subprocess.TimeoutExpired):
                            def partial(v):
                                return v.decode(errors='replace') if isinstance(v, bytes) else v
                            rec.update(returncode=None, stdout=partial(exc.stdout), stderr=partial(exc.stderr))
                        raise
                    finally:
                        rec.update(end_utc_ns=time.time_ns(), after=readings())
                        save(out / (spec['id'] + '.json'), rec)
            finally:
                fcntl.flock(lock, fcntl.LOCK_UN)
    save(out / 'verification.json', reviews)
    save(out / 'pairs.json', summarize(rows))
    print(json.dumps(dict(complete=True, processes=len(rows), paired_file=str(out / 'pairs.json'))))


if __name__ == '__main__':
    main()
