#!/usr/bin/env python3
"""Prepare/run an independent same-ELF sync and frame-batch diagnostic."""
import argparse
import collections
import fcntl
import hashlib
import json
import math
import os
from pathlib import Path
import random
import statistics
import subprocess
import sys
import time

sys.dont_write_bytecode = True
HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
from verify import require, validate

SOURCE = HERE.parents[2]


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def save(path, value):
    path.write_text(json.dumps(value, indent=2, allow_nan=False) + '\n')


def parse_trace(path, raw):
    process, lanes, batches, files, footers = [], [], [], [], []
    for line in path.read_text().splitlines():
        if not line or line.startswith('#'):
            continue
        kind, *fields = line.split()
        values = list(map(int, fields))
        target = {'P': process, 'L': lanes, 'B': batches, 'F': files, 'Z': footers}.get(kind)
        require(target is not None, 'unknown trace row')
        target.append(values)
    require(len(process) == 2 and all(len(p) == 14 for p in process), 'exactly two process CPU snapshots required')
    require(len(footers) == 1 and footers[0] == [2, raw['config']['threads']], 'probe scope/worker count')
    before = [p for p in process if p[1] == raw['process_cpu_before_ns']]
    after = [p for p in process if p[1] == raw['process_cpu_after_ns']]
    require(len(before) == len(after) == 1, 'process CPU endpoint not found uniquely')
    before, after = before[0], after[0]
    require(before[0] == after[0] and before[2] < after[2], 'process identity/window')
    require(all(x == 0 for x in before[3:]), 'setup I/O leaked into worker-scoped counters')
    require(len(lanes) == raw['config']['threads'] and all(len(p) == 21 for p in lanes), 'lane schema/count')
    require(sorted(p[0] for p in lanes) == list(range(len(lanes))), 'duplicate/missing lane')
    require(all(before[2] <= p[2] < p[3] <= after[2] for p in lanes), 'worker I/O interval outside process snapshots')
    require(sum(p[5] - p[4] for p in lanes) == raw['worker_cpu_ns'], 'worker clock values differ from harness')
    totals = [sum(p[k] for p in lanes) for k in range(21)]
    delta = [a - b for a, b in zip(after[3:], before[3:])]
    # Process fields: data/sync counts, data/sync wall, two errors,
    # writes, bytes, frames, write errors, parser errors.
    require(delta == [totals[k] for k in (13, 14, 15, 16, 17, 18, 6, 7, 8, 10, 11)], 'process snapshot differs from worker sums')
    require(all(totals[k] == 0 for k in (10, 11, 17, 18)), 'I/O or frame parse error')
    histogram = collections.Counter()
    for lane, size, count in batches:
        require(0 <= lane < len(lanes) and 0 <= size <= 256 and count > 0, 'batch schema')
        histogram[size] += count
    syncs = totals[13] + totals[14]
    require(syncs > 0 and sum(histogram.values()) + totals[19] == syncs, 'batch/sync count differs')
    require(all(len(f) == 5 and 0 <= f[0] < len(lanes) and f[3] == f[4] == 0 for f in files), 'incomplete or unsynced frame at worker end')
    n = raw['operations']
    if raw['config']['engine'] != 'kevy':
        require(totals[8] == n and sum(f[2] for f in files) == n, 'Nazo frame count differs from actual writes')
        require(sum(size * count for size, count in histogram.items()) + totals[20] == n, 'batch frame sum differs')
        require(totals[6] == 2 * n and totals[12] == 0, 'Nazo write path changed: expected 20-byte header and one payload write')
    else:
        require(syncs == n and totals[8] == 0 and not files, 'Kevy Always control changed')
    syncwall = totals[15] + totals[16]
    window = raw['cpu_window_wall_ns']
    q = syncs / n
    mean_sync = syncwall / syncs
    overlap = syncwall / window
    tps = n * 1e9 / window
    require(math.isclose(overlap / (q * mean_sync / 1e9), tps, rel_tol=1e-12), 'same-window q/L/O identity')
    workerwall = sum(p[3] - p[2] for p in lanes)
    require(workerwall >= syncwall + totals[9], 'negative unclassified worker wall')
    return dict(sync_calls=syncs, fdatasync=totals[13], fsync=totals[14], sync_wall_ns=syncwall,
        q_syncs_per_operation=q, L_mean_sync_ns=mean_sync, O_mean_sync_in_flight=overlap,
        operations_per_sync=n / syncs, throughput_cpu_window_ops_s=tps,
        cpu_window_wall_ns=window, process_clock_wall_delta_ns=after[2] - before[2],
        write_calls=totals[6], written_bytes=totals[7], write_wall_ns=totals[9],
        write_wall_ns_per_op=totals[9] / n, frames=totals[8], batch_histogram=dict(sorted(histogram.items())),
        overflow_batches=totals[19], overflow_frames=totals[20], worker_wall_ns=workerwall,
        unclassified_worker_wall_ns_per_op=(workerwall - syncwall - totals[9]) / n,
        worker_records=lanes, frame_fd_records=files,
        scope='matched process CPU endpoints; only measured worker call intervals; real sync wall can overlap')


def aggregate(rows):
    result = []
    for threads, payload in sorted({(r['threads'], r['payload']) for r in rows}):
        cell = [r for r in rows if (r['threads'], r['payload']) == (threads, payload)]
        for engine in sorted({r['engine'] for r in cell}):
            chosen = [r for r in cell if r['engine'] == engine]
            for mode in sorted({r['mode'] for r in chosen}):
                values = [r for r in chosen if r['mode'] == mode]
                fields = ['ops_s', 'cpu_ns_op', 'worker_cpu_ns_op', 'rss_kib', 'pss_kib']
                if mode == 'count':
                    fields += ['q_syncs_per_operation', 'L_mean_sync_ns', 'O_mean_sync_in_flight', 'throughput_cpu_window_ops_s', 'operations_per_sync', 'write_wall_ns_per_op']
                compact = {}
                for field in fields:
                    good = [r[field] for r in values if r[field] is not None]
                    compact[field] = dict(median=statistics.median(good) if good else None,
                        minimum=min(good) if good else None, maximum=max(good) if good else None,
                        valid_repetitions=len(good))
                result.append(dict(threads=threads, payload=payload, engine=engine, mode=mode, metrics=compact))
    calibration = []
    for threads, payload, engine in sorted({(r['threads'], r['payload'], r['engine']) for r in rows}):
        by = {(r['rep'], r['mode']): r for r in rows if (r['threads'], r['payload'], r['engine']) == (threads, payload, engine)}
        reps = sorted(rep for rep, mode in by if mode == 'count' and (rep, 'quiet') in by)
        if reps:
            calibration.append(dict(threads=threads, payload=payload, engine=engine, repetitions=reps,
                throughput_count_over_quiet=[by[rep, 'count']['ops_s'] / by[rep, 'quiet']['ops_s'] for rep in reps],
                cpu_count_over_quiet=[by[rep, 'count']['cpu_ns_op'] / by[rep, 'quiet']['cpu_ns_op'] for rep in reps]))
    return dict(diagnostics=result, optional_probe_calibration=calibration,
                warning='diagnostic processes do not participate in performance rankings')


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument('--out', type=Path, required=True)
    ap.add_argument('--build', type=Path, default=SOURCE / 'target/parallel-batched/build.json')
    ap.add_argument('--engines', default='nazo,nazo_parallel,kevy')
    ap.add_argument('--modes', default='count', help='count; optionally quiet,count for paired perturbation calibration')
    ap.add_argument('--repetitions', type=int, default=3)
    ap.add_argument('--operations', type=int, default=1024)
    ap.add_argument('--keys', type=int, default=128)
    ap.add_argument('--seed', type=int, default=490167)
    ap.add_argument('--cpus', help='four worker CPU IDs')
    ap.add_argument('--housekeeping', type=int)
    ap.add_argument('--timeout', type=int, default=240)
    ap.add_argument('--cc', default='cc')
    ap.add_argument('--lock', type=Path, default=Path('/tmp/nazo-state-round5-timing.lock'))
    ap.add_argument('--execute', action='store_true')
    args = ap.parse_args()
    engines, modes = args.engines.split(','), args.modes.split(',')
    require(set(engines) <= {'nazo', 'nazo_parallel', 'kevy'} and len(set(engines)) == len(engines), 'bad engines')
    require(set(modes) <= {'count', 'quiet'} and len(set(modes)) == len(modes), 'bad modes')
    require(args.repetitions > 0 and args.operations > 0 and args.keys >= 8, 'bad workload size')
    affinity = sorted(os.sched_getaffinity(0))
    cpus = list(map(int, args.cpus.split(','))) if args.cpus else affinity[:4]
    process_cpus = cpus + ([args.housekeeping] if args.housekeeping is not None else [])
    require(len(cpus) >= 4 and len(set(cpus)) == len(cpus) and set(process_cpus) <= set(affinity), 'bad CPU allowlist')
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=True)
    source = HERE / 'sync_probe.c'
    specs = []
    blocks = [(rep, threads, payload) for rep in range(args.repetitions) for threads, payload in ((4, 4096), (1, 64))]
    random.Random(args.seed).shuffle(blocks)
    for block, (rep, threads, payload) in enumerate(blocks):
        order = engines[rep % len(engines):] + engines[:rep % len(engines)]
        for engine in order:
            selected_modes = modes[rep % len(modes):] + modes[:rep % len(modes)]
            for mode in selected_modes:
                specs.append(dict(id=f'{len(specs):03d}-r{rep}-{engine}-{threads}-{payload}-{mode}',
                    block=block, rep=rep, engine=engine, mode=mode, threads=threads, payload=payload, seed=args.seed+rep))
    options = dict(build=str(args.build.resolve()), engines=engines, modes=modes,
        repetitions=args.repetitions, operations=args.operations, keys=args.keys, seed=args.seed,
        cpus=cpus, process_cpus=process_cpus, timeout=args.timeout, cc=args.cc, lock=str(args.lock.resolve()))
    identity = dict(source=sha(source), runner=sha(Path(__file__)), verifier=sha(HERE.parent / 'verify.py'))
    plan = dict(schema='parallel-batched-sync-diagnostic-v1', options=options, hashes=identity, specs=specs,
                performance_ranking=False, workload='changing_write', pass_name='throughput')
    if (out / 'plan.json').exists():
        require(json.loads((out / 'plan.json').read_text()) == plan, 'existing plan differs')
    else:
        save(out / 'plan.json', plan)
    print(json.dumps(dict(plan=str(out / 'plan.json'), processes=len(specs), execute=args.execute)), flush=True)
    if not args.execute:
        return
    require(not (out / 'rows.jsonl').exists() and not list(out.glob('[0-9][0-9][0-9]-*.json')), 'prior attempt; no retry/overwrite')
    require(not os.environ.get('LD_PRELOAD'), 'unexpected ambient LD_PRELOAD')
    build = json.loads(args.build.resolve().read_text())
    require(set(engines) <= set(build['engines']) and build['rustc'].startswith('rustc 1.100.0 '), 'wrong build')
    binary = Path(build['binary'])
    require(sha(binary) == build['binary_sha256'], 'ELF differs')
    mount = subprocess.check_output(['findmnt', '-n', '-T', str(out), '-o', 'FSTYPE,SOURCE'], text=True).strip()
    require(mount.split()[0] not in ('tmpfs', 'ramfs'), 'WAL cannot be on tmpfs/ramfs')
    save(out / 'build.json', build)
    save(out / 'environment.json', dict(affinity=affinity, process_cpus=process_cpus, filesystem=mount,
        uname=subprocess.check_output(['uname', '-a'], text=True).strip(), physical_device_exclusivity='unknown'))
    library = out / 'sync_probe.so'
    command = [args.cc, '-shared', '-fPIC', '-std=c11', '-O2', '-g', '-Wall', '-Wextra', '-Werror', str(source), '-ldl', '-o', str(library)]
    with args.lock.open('a') as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        compiled = subprocess.run(command, text=True, capture_output=True)
        (out / 'probe-build.log').write_text(compiled.stdout + compiled.stderr)
        require(compiled.returncode == 0, 'probe build failed; log retained')
        require(sha(source) == identity['source'], 'probe source changed during build')
        save(out / 'probe-build.json', dict(argv=command, source_sha256=identity['source'], library_sha256=sha(library),
            compiler=subprocess.check_output([args.cc, '--version'], text=True)))
    data = out / 'data'
    data.mkdir(exist_ok=True)
    rows = []
    with args.lock.open('a') as lock:
        for block in range(len(blocks)):
            fcntl.flock(lock, fcntl.LOCK_EX)
            try:
                for spec in (s for s in specs if s['block'] == block):
                    trace = out / (spec['id'] + '.trace')
                    command = [str(binary), '--engine', spec['engine'], '--threads', str(spec['threads']),
                        '--payload', str(spec['payload']), '--work', 'changing_write', '--pass', 'throughput',
                        '--operations', str(args.operations), '--keys', str(args.keys), '--shards', '256',
                        '--seed', str(spec['seed']), '--stop-mode', 'keep-callers', '--cpus', ','.join(map(str, cpus)),
                        '--directory', str(data / spec['id'])]
                    env = os.environ.copy()
                    if spec['mode'] == 'count':
                        env.update(LD_PRELOAD=str(library), NAZO_PROBE_OUTPUT=str(trace),
                                   NAZO_PROBE_FRAMES='0' if spec['engine'] == 'kevy' else '1')
                    receipt = dict(spec=spec, argv=command, start_utc_ns=time.time_ns(),
                        binary_sha256=build['binary_sha256'], status='running', performance_ranking=False)
                    try:
                        require(sha(binary) == build['binary_sha256'], 'ELF changed')
                        p = subprocess.run(command, env=env, text=True, capture_output=True, timeout=args.timeout,
                                           preexec_fn=lambda: os.sched_setaffinity(0, process_cpus))
                        receipt.update(returncode=p.returncode, stdout=p.stdout, stderr=p.stderr)
                        require(p.returncode == 0, f'{spec["id"]} engine/probe failure')
                        raw = json.loads(p.stdout)
                        validate(raw)
                        row = dict(**spec, operations=raw['operations'], ops_s=raw['ops_s'], cpu_ns_op=raw['cpu_ns_op'],
                            worker_cpu_ns_op=raw['worker_cpu_ns_op'], rss_kib=raw['sampled_peak']['rss_kib'],
                            pss_kib=raw['sampled_peak']['pss_kib'], memory_before=raw['memory_before'], memory_after=raw['memory_after'],
                            cpu_window_wall_ns=raw['cpu_window_wall_ns'], worker_service_wall_ns=raw['worker_service_wall_ns'])
                        if spec['mode'] == 'count':
                            row.update(parse_trace(trace, raw))
                        rows.append(row)
                        with (out / 'rows.jsonl').open('a') as f:
                            f.write(json.dumps(row, separators=(',', ':')) + '\n')
                        receipt['status'] = 'ok'
                        print(json.dumps(dict(id=spec['id'], ops=raw['operations'], q=row.get('q_syncs_per_operation'),
                            L_ns=row.get('L_mean_sync_ns'), O=row.get('O_mean_sync_in_flight'))), flush=True)
                    except BaseException as e:
                        receipt.update(status='failed', error=repr(e))
                        if isinstance(e, subprocess.TimeoutExpired):
                            def partial(v):
                                return v.decode(errors='replace') if isinstance(v, bytes) else v
                            receipt.update(returncode=None, stdout=partial(e.stdout), stderr=partial(e.stderr))
                        raise
                    finally:
                        receipt['end_utc_ns'] = time.time_ns()
                        save(out / (spec['id'] + '.json'), receipt)
            finally:
                fcntl.flock(lock, fcntl.LOCK_UN)
    save(out / 'summary.json', aggregate(rows))
    print(json.dumps(dict(complete=True, processes=len(rows), performance_ranking=False)))


if __name__ == '__main__':
    main()
