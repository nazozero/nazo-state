#!/usr/bin/env python3
"""Build/run the unchanged acceptance client as an ordinary Store guard."""
import argparse
import fcntl
import importlib.util
import json
import os
from pathlib import Path
import random
import statistics
import subprocess
import time

from run import readings, save, sha
from verify import require

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
LOCK = Path('/tmp/nazo-state-round5-timing.lock')
CASES = [('read', 1, 64), ('read', 4, 64), ('changing_write', 4, 4096),
         ('mixed20', 4, 64), ('tx2', 4, 64)]


def source_hashes(source):
    files = [source / p for p in ('Cargo.toml', 'Cargo.lock', 'rust-toolchain.toml',
                                  'acceptance/Cargo.toml', 'acceptance/Cargo.lock')]
    files += sorted((source / 'src').rglob('*.rs'))
    files += sorted((source / 'acceptance/closed').rglob('*.rs'))
    return {str(p.relative_to(source)): sha(p) for p in files}


def build(args):
    source, target = args.source.resolve(), args.target.resolve()
    target.mkdir(parents=True, exist_ok=True)
    with LOCK.open('a') as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        compiler = subprocess.check_output(['rustc', '+1.100.0', '-Vv'], text=True)
        require(compiler.startswith('rustc 1.100.0 '), 'exact Rust 1.100.0 required')
        actual_rustc = subprocess.check_output(
            ['rustup', 'which', '--toolchain', '1.100.0', 'rustc'], text=True).strip()
        require(subprocess.check_output([actual_rustc, '-Vv'], text=True) == compiler,
                'resolved compiler differs')
        build_environment = os.environ.copy()
        build_environment['RUSTC'] = actual_rustc
        builder_hash = sha(Path(__file__))
        before = source_hashes(source)
        command = ['cargo', '+1.100.0', 'build', '--release', '--locked', '--offline',
                   '-j4', '--bin', 'acceptance-closed', '--manifest-path',
                   str(source / 'acceptance/Cargo.toml'), '--target-dir', str(target)]
        started = time.time_ns()
        p = subprocess.run(command, text=True, capture_output=True, env=build_environment)
        (target / 'memory-build.log').write_text(p.stdout + p.stderr)
        require(p.returncode == 0, 'build failed; log retained')
        require(source_hashes(source) == before, 'source changed during build')
        require(sha(Path(__file__)) == builder_hash, 'builder changed during build')
        binary = target / 'release/acceptance-closed'
        receipt = dict(schema='parallel-ordinary-store-build-v1', source=str(source),
            source_files=before, binary=str(binary), binary_sha256=sha(binary),
            rustc=compiler, argv=command, start_utc_ns=started, end_utc_ns=time.time_ns(),
            git_head=subprocess.check_output(['git', '-C', str(source), 'rev-parse', 'HEAD'], text=True).strip(),
            source_unchanged_during_build=True, builder_sha256=builder_hash,
            actual_rustc=dict(path=actual_rustc, sha256=sha(Path(actual_rustc))),
            environment={k: os.environ.get(k) for k in ('RUSTFLAGS', 'RUSTC_WRAPPER',
                'CARGO_ENCODED_RUSTFLAGS', 'CARGO_PROFILE_RELEASE_LTO',
                'CARGO_PROFILE_RELEASE_CODEGEN_UNITS', 'CARGO_PROFILE_RELEASE_OPT_LEVEL')})
        save(target / 'memory-build.json', receipt)
    print(json.dumps(dict(build=str(target / 'memory-build.json'), binary_sha256=receipt['binary_sha256'])))


def execute(args):
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=True)
    paths = {'base': args.baseline.resolve(), 's3': args.candidate.resolve()}
    specs = []
    blocks = [(rep, work, threads, payload, phase) for rep in range(args.repetitions)
              for work, threads, payload in CASES for phase in ('throughput', 'latency')]
    random.Random(args.seed).shuffle(blocks)
    for block, (rep, work, threads, payload, phase) in enumerate(blocks):
        order = ['base', 's3'] if rep % 2 == 0 else ['s3', 'base']
        for variant in order:
            specs.append(dict(id=f'{len(specs):03d}-r{rep}-{variant}-{work}-t{threads}-s{payload}-{phase}',
                block=block, rep=rep, variant=variant, work=work, workers=threads,
                payload=payload, pass_name=phase, engine='nazo', durability='memory',
                keys=args.keys, shards=256, seed=args.seed+rep, seconds=args.seconds,
                warmup=args.warmup, pipeline=1, io_threads=1, suite='ordinary-store-guard'))
    cpus = list(map(int, args.cpus.split(',')))
    require(len(cpus) >= 4 and len(set(cpus)) == len(cpus)
            and set(cpus) <= os.sched_getaffinity(0), 'unavailable/duplicate CPUs')
    identity = {str(p.relative_to(ROOT)): sha(p) for p in
                [Path(__file__), ROOT/'acceptance/verify.py']}
    plan = dict(schema='parallel-ordinary-store-guard-v1', builds={k: str(v) for k,v in paths.items()},
                specs=specs, cpus=cpus, source_sha256=identity,
                boundary='unchanged F acceptance-closed; ordinary Store only; time-based common duration',
                topology='process CPU allowlist; no per-worker pin or physical exclusivity asserted')
    if (out/'plan.json').exists():
        require(json.loads((out/'plan.json').read_text()) == plan, 'plan differs')
    else:
        save(out/'plan.json', plan)
    print(json.dumps(dict(plan=str(out/'plan.json'), processes=len(specs), execute=args.execute)), flush=True)
    if not args.execute:
        return
    require(not (out/'rows.jsonl').exists() and not (out/'execution-start.json').exists()
            and not list(out.glob('[0-9][0-9][0-9]-*.json')),
            'prior attempt exists; no overwrite/retry')
    require(not os.environ.get('LD_PRELOAD'), 'unexpected LD_PRELOAD')
    receipts = {k: json.loads(v.read_text()) for k,v in paths.items()}
    for label, receipt in receipts.items():
        require(receipt['rustc'].startswith('rustc 1.100.0 '), 'wrong compiler')
        require(sha(Path(receipt['binary'])) == receipt['binary_sha256'], 'changed executable')
        save(out/(label+'-build.json'), receipt)
    # The core ordinary store and the complete F client must match byte-for-byte.
    reference = receipts['base']['source_files']
    for name, digest in reference.items():
        if name == 'src/store.rs' or name.startswith('acceptance/'):
            require(receipts['s3']['source_files'][name] == digest, 'ordinary store or harness changed')
    loader = importlib.util.spec_from_file_location('acceptance_verify', ROOT/'acceptance/verify.py')
    verifier = importlib.util.module_from_spec(loader)
    loader.loader.exec_module(verifier)
    save(out/'environment.json', dict(cpus=cpus, available_cpus=sorted(os.sched_getaffinity(0)),
        counters=readings(), physical_exclusivity='unknown'))
    with (out/'execution-start.json').open('x') as marker:
        json.dump(dict(start_utc_ns=time.time_ns(), plan_sha256=sha(out/'plan.json')), marker)
    rows = []
    with LOCK.open('a') as lock:
        for block in range(len(blocks)):
            fcntl.flock(lock, fcntl.LOCK_EX)
            try:
                for spec in (s for s in specs if s['block'] == block):
                    receipt = receipts[spec['variant']]
                    binary = Path(receipt['binary'])
                    command = [str(binary), '--engine', 'nazo', '--mode', 'memory',
                        '--workload', spec['work'], '--threads', str(spec['workers']),
                        '--payload', str(spec['payload']), '--pass', spec['pass_name'],
                        '--seconds', str(args.seconds), '--warmup', str(args.warmup),
                        '--keys', str(args.keys), '--shards', '256', '--seed', str(spec['seed']),
                        '--directory', str(out/'data'/spec['id'])]
                    rec = dict(spec=spec, argv=command, start_utc_ns=time.time_ns(),
                               binary_sha256=receipt['binary_sha256'], before=readings(), status='running')
                    try:
                        require(sha(binary) == receipt['binary_sha256'], 'ELF changed')
                        p = subprocess.run(command, capture_output=True, text=True, timeout=180,
                            preexec_fn=lambda: os.sched_setaffinity(0, cpus))
                        rec.update(stdout=p.stdout, stderr=p.stderr, returncode=p.returncode)
                        require(p.returncode == 0, 'ordinary client failed')
                        raw = json.loads(p.stdout)
                        review = verifier.check_output(spec, [raw], len(cpus))
                        require(not review['errors'], str(review['errors']))
                        row = dict(**spec, **review, raw=raw)
                        rows.append(row)
                        with (out/'rows.jsonl').open('a') as stream:
                            stream.write(json.dumps(row, separators=(',', ':'))+'\n')
                        rec['status'] = 'ok'
                        print(json.dumps(dict(id=spec['id'], **review['metrics'])), flush=True)
                    except BaseException as exc:
                        rec.update(status='failed', error=repr(exc))
                        if isinstance(exc, subprocess.TimeoutExpired):
                            rec.update(stdout=repr(exc.stdout), stderr=repr(exc.stderr))
                        raise
                    finally:
                        rec.update(end_utc_ns=time.time_ns(), after=readings())
                        save(out/(spec['id']+'.json'), rec)
            finally:
                fcntl.flock(lock, fcntl.LOCK_UN)
    pairs = []
    for work, threads, payload in CASES:
        for phase in ('throughput', 'latency'):
            chosen = [r for r in rows if (r['work'], r['workers'], r['payload'], r['pass_name']) == (work,threads,payload,phase)]
            by = {(r['rep'],r['variant']):r['metrics'] for r in chosen}
            metrics = {}
            for name in by[0,'base']:
                valid = [rep for rep in range(args.repetitions)
                         if by[rep,'s3'][name] is not None and by[rep,'base'][name] not in (None,0)]
                values = [by[rep,'s3'][name]/by[rep,'base'][name] for rep in valid]
                metrics[name] = dict(per_rep=values, repetitions=valid,
                    missing_repetitions=[rep for rep in range(args.repetitions) if rep not in valid],
                    median=statistics.median(values) if values else None,
                    minimum=min(values) if values else None, maximum=max(values) if values else None)
            pairs.append(dict(work=work, threads=threads, payload=payload, pass_name=phase, ratio='s3/base', metrics=metrics))
    save(out/'pairs.json', pairs)
    print(json.dumps(dict(complete=True, processes=len(rows))))


if __name__ == '__main__':
    ap = argparse.ArgumentParser(description=__doc__)
    sub = ap.add_subparsers(dest='action', required=True)
    b = sub.add_parser('build')
    b.add_argument('--source', type=Path, required=True)
    b.add_argument('--target', type=Path, required=True)
    b.set_defaults(call=build)
    r = sub.add_parser('run')
    r.add_argument('--out', type=Path, required=True)
    r.add_argument('--baseline', type=Path, required=True)
    r.add_argument('--candidate', type=Path, required=True)
    r.add_argument('--repetitions', type=int, default=3)
    r.add_argument('--seconds', type=float, default=1.0)
    r.add_argument('--warmup', type=float, default=.25)
    r.add_argument('--keys', type=int, default=8192)
    r.add_argument('--seed', type=int, default=490169)
    r.add_argument('--cpus', default='0,1,2,3')
    r.add_argument('--execute', action='store_true')
    r.set_defaults(call=execute)
    options = ap.parse_args()
    options.call(options)
