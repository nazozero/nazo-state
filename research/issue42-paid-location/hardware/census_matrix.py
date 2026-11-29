#!/usr/bin/env python3
"""C2 native lifecycle: separate 75-row plain and 25-row counted campaigns.

All six phases and failed observations survive. Counted timings are diagnostic;
this runner makes no physical-host, PMU or per-operation tail-latency claim.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import random
import subprocess
import sys

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[2]
CRATE = HERE / 'census'
OLD = REPO / 'research/round5-integrated'
WRAPPER = OLD / 'hardware/run_observed.py'
KINDS = ['baseline', 'box', 'arena', 'direct', 'grouped-swiss']
SHAPES = [('scalar', 4096), ('scalar', 65536), ('owned64', 4096),
          ('owned64', 65536), ('inline4096', 4096)]
PHASES = ['no-store-baseline', 'construct-empty', 'insert-n',
          'insert-another-n', 'remove-all', 'drop-empty-store']
SHARDS = 16


def digest(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def sources():
    paths = [REPO/'Cargo.toml', REPO/'Cargo.lock', REPO/'benchmarks/src/resources.rs',
             WRAPPER, Path(__file__), HERE/'C2_CENSUS_PLAN.md', CRATE/'README.md']
    for root in [REPO/'src', OLD/'prototype', OLD/'arena',
                 HERE.parent/'direct-native', HERE.parent/'grouped-swiss', CRATE]:
        paths.extend(p for p in root.rglob('*') if p.is_file() and 'target' not in p.parts
                     and p.suffix in {'.rs', '.toml', '.lock'})
    return {str(p.relative_to(REPO)): digest(p) for p in sorted(set(paths))}


def validate_report(report, case, mode):
    """Recompute phase states and allocator arithmetic, without using Rust verdicts."""
    def require(condition, reason):
        if not condition:
            raise ValueError(reason)

    n = case['keys']
    require(report['schema_version'] == 1, 'schema version')
    require(report['kind'] == case['kind'] and report['shape'] == case['shape'], 'engine/shape')
    require(report['initial_keys'] == n and report['final_inserted_keys'] == 2*n, 'key counts')
    require(report['shards'] == SHARDS, 'shards')
    require(report['final_lifetime'] == {'births': 2*n, 'drops': 2*n}, 'final lifetime')
    expected_mode = 'plain-system' if mode == 'plain' else 'counted-system-glibc-usable'
    require(report['allocator_mode'] == expected_mode, 'allocator feature selection')
    phases = report['phases']
    require([p['name'] for p in phases] == PHASES, 'all six phases in order')
    require([p['operations'] for p in phases] == [0, 1, n, n, 2*n, 1], 'phase operations')
    require([p['resident_records'] for p in phases] == [0, 0, n, 2*n, 0, 0], 'resident counts')
    require([p['validation_keys'] for p in phases] == [0, 1, 6, 6, 1, 0], 'validation sample counts')
    require([p['lifetime_before']['births'] for p in phases] == [0, 0, 0, n, 2*n, 2*n], 'births before')
    require([p['lifetime_after']['births'] for p in phases] == [0, 0, n, 2*n, 2*n, 2*n], 'births after')
    require([p['lifetime_before']['drops'] for p in phases] == [0, 0, 0, 0, 0, 2*n], 'drops before')
    require([p['lifetime_after']['drops'] for p in phases] == [0, 0, 0, 0, 2*n, 2*n], 'drops after')
    checksums = [0, 0]
    for live in [n, 2*n]:
        checksums.append(sum(k+1 for k in [0, live//4, live//2, 3*live//4, live-1]))
    require([p['validation_checksum'] for p in phases] == checksums + [0, 0], 'sample identity checksum')
    require([p['removed_identity_checksum'] for p in phases] ==
            [0, 0, 0, 0, (2*n)*(2*n+1)//2, 0], 'all removed identities checksum')
    for phase in phases:
        require(isinstance(phase['wall_ns'], int) and phase['wall_ns'] >= 0, 'wall clock')
        require(isinstance(phase['cpu_ns'], int) and phase['cpu_ns'] >= 0, 'process CPU clock')
    if case['kind'] in {'direct', 'grouped-swiss'}:
        require(phases[0]['capacity'] is None and phases[5]['capacity'] is None, 'no-store capacity')
        for phase in phases[1:5]:
            require(phase['capacity']['resident_records'] == phase['resident_records'], 'capacity resident count')
        grown, removed = phases[3]['capacity'], phases[4]['capacity']
        for field in ['physical_cells', 'cell_capacity_bytes', 'auxiliary_capacity_bytes']:
            require(grown[field] == removed[field], 'retained capacity: ' + field)
        if case['kind'] == 'direct':
            require(grown['cell_capacity'] == removed['cell_capacity'], 'retained direct Vec capacity')
    else:
        require(all(p['capacity'] is None for p in phases), 'unexposed capacity must stay null')
    residual = None
    if mode == 'plain':
        require(all(p['allocator_before'] is None and p['allocator_after'] is None
                    for p in phases), 'plain build must not report allocation counters')
    else:
        require(bool(report['glibc_version']), 'GNU runtime identification')
        cumulative = ['alloc_calls', 'zeroed_calls', 'dealloc_calls', 'realloc_calls',
                      'failed_calls', 'requested_acquired_bytes', 'requested_released_bytes']
        previous = None
        for phase in phases:
            a, b = phase['allocator_before'], phase['allocator_after']
            require(all(b[k] >= a[k] for k in cumulative), 'counter monotonicity within phase')
            if previous is not None:
                require(all(a[k] >= previous[k] for k in cumulative), 'counter monotonicity between phases')
            acquired = b['requested_acquired_bytes'] - a['requested_acquired_bytes']
            released = b['requested_released_bytes'] - a['requested_released_bytes']
            require(b['requested_live_bytes'] == a['requested_live_bytes'] + acquired - released,
                    'requested-byte conservation')
            require(a['requested_peak_bytes'] == a['requested_live_bytes'], 'requested peak reset')
            require(b['requested_peak_bytes'] >= max(a['requested_live_bytes'], b['requested_live_bytes']),
                    'requested peak endpoints')
            require(a['usable_live_bytes'] >= a['requested_live_bytes']
                    and b['usable_live_bytes'] >= b['requested_live_bytes'], 'usable/requested relation')
            require(a['usable_peak_bytes'] == a['usable_live_bytes'], 'usable peak reset')
            require(b['usable_peak_bytes'] >= max(a['usable_live_bytes'], b['usable_live_bytes']),
                    'usable peak endpoints')
            require(b['failed_calls'] == a['failed_calls'], 'allocation failure in measured phase')
            previous = b
        residual = {k: phases[-1]['allocator_after'][k] - phases[0]['allocator_after'][k]
                    for k in ['requested_live_bytes', 'usable_live_bytes']}
        # Residual process/runtime storage is an observation, not a discarded row.
    return {'all_phase_checks_passed': True, 'post_drop_minus_no_store_live_bytes': residual}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--mode', choices=['plain', 'counted'], required=True)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--scratch', type=Path, required=True)
    parser.add_argument('--cargo-home', type=Path, required=True)
    parser.add_argument('--cpus', default='0', help='one allowed logical CPU')
    args = parser.parse_args()
    cpus = [int(x) for x in args.cpus.split(',')]
    if len(cpus) != 1 or cpus[0] not in os.sched_getaffinity(0):
        raise SystemExit('this single-thread campaign requires one allowed logical CPU')
    for directory in [args.output, args.scratch]:
        if directory.exists() and any(directory.iterdir()):
            raise SystemExit('output and receipt directories must be empty; prior evidence is retained')
    frozen = sources()
    dirty = subprocess.check_output(['git', 'status', '--porcelain', '--', *frozen], cwd=REPO, text=True)
    if dirty.strip():
        raise SystemExit('commit the measured source before running:\n' + dirty)
    args.output.mkdir(parents=True, exist_ok=True)
    args.scratch.mkdir(parents=True, exist_ok=True)
    env = dict(os.environ, CARGO_HOME=str(args.cargo_home))
    env['PATH'] = '/home/agent/.cargo/bin:' + env.get('PATH', '')
    compiler = subprocess.check_output(['/home/agent/.cargo/bin/rustc', '+1.100.0', '-Vv'], env=env, text=True)
    if 'release: 1.100.0\n' not in compiler:
        raise SystemExit('exact Rust 1.100.0 required')
    target = CRATE / 'target' / args.mode
    binary = target / 'release/paid-location-census'
    build = ['/home/agent/.cargo/bin/cargo', '+1.100.0', 'build', '--release', '--offline', '--locked',
             '--manifest-path', str(CRATE/'Cargo.toml'), '--target-dir', str(target)]
    if args.mode == 'counted':
        build += ['--features', 'glibc-usable']
    built = subprocess.run(build, cwd=REPO, env=env, capture_output=True, text=True)
    (args.output/'build.json').write_text(json.dumps(dict(command=build, returncode=built.returncode,
        stdout=built.stdout, stderr=built.stderr, rustc=compiler), indent=2) + '\n')
    if built.returncode or frozen != sources():
        raise SystemExit('build failed or measured source changed; build receipt retained')
    repetitions = 3 if args.mode == 'plain' else 1
    cases = []
    for rep in range(repetitions):
        group = [dict(repetition=rep, kind=kind, shape=shape, keys=n)
                 for kind in KINDS for shape, n in SHAPES]
        random.Random(4220261201 + rep).shuffle(group)
        cases.extend(group)
    expected_sources = {str(REPO/p): sha for p, sha in frozen.items()}
    binary_hash = digest(binary)
    runner_hash = digest(Path(__file__))
    wrapper_hash = digest(WRAPPER)
    manifest = dict(schema_version=1, mode=args.mode, repetitions=repetitions,
        expected_rows=len(cases), git_head=subprocess.check_output(['git','rev-parse','HEAD'], cwd=REPO, text=True).strip(),
        sources=frozen, binary_path=str(binary), binary_sha256=binary_hash,
        runner_sha256=runner_hash, wrapper_sha256=wrapper_hash,
        rustc=compiler, build_command=build, argv=sys.argv, shards=SHARDS, run_order=cases,
        build_environment={k: env.get(k) for k in ['CARGO_HOME', 'RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS',
            'RUSTC_WRAPPER', 'RUSTC_WORKSPACE_WRAPPER', 'RUSTC', 'CARGO_BUILD_TARGET']},
        timing_classification='plain native lifetime comparison' if args.mode == 'plain' else 'instrumented diagnostic only',
        hardware_classification='exploratory shared guest; #35 physical/PMU admission blocked',
        source_admission='all measured paths committed before build; bytes bound before/after every process',
        latency_scope='six phase aggregates per process; no P95/P99/P99.9 estimator',
        compact_rows_preserve_all_phases=True)
    (args.output/'manifest.json').write_text(json.dumps(manifest, indent=2) + '\n')
    with (args.output/'runs.jsonl').open('w') as out:
        for order, case in enumerate(cases):
            receipt = args.scratch/f'run-{order:04d}.json'
            command = [sys.executable, str(WRAPPER), '--cpus', args.cpus, '--output', str(receipt), '--repo', str(REPO)]
            for path in expected_sources:
                command += ['--source', path]
            command += ['--', str(binary), case['kind'], case['shape'], str(case['keys']), str(SHARDS)]
            executed = subprocess.run(command, cwd=REPO, env=env, capture_output=True, text=True)
            try:
                raw = json.loads(receipt.read_text())
            except (OSError, json.JSONDecodeError) as error:
                raw = {'receipt_error': str(error), 'stdout': '', 'stderr': executed.stderr}
            report = None
            try:
                report = json.loads(raw.get('stdout', ''))
                validation = validate_report(report, case, args.mode)
            except (json.JSONDecodeError, KeyError, TypeError, ValueError, IndexError) as error:
                validation = {'all_phase_checks_passed': False, 'error': str(error)}
            bound = (raw.get('binary_sha256_before') == binary_hash == raw.get('binary_sha256_after')
                     and raw.get('source_sha256_before') == expected_sources == raw.get('source_sha256_after')
                     and raw.get('wrapper_sha256') == wrapper_hash
                     and raw.get('source_binary_binding_unchanged') is True)
            row = dict(order=order, mode=args.mode, **case, observation=report, validation=validation,
                binary_source_runner_binding_ok=bound, command=command,
                launcher_returncode=executed.returncode, launcher_stderr=executed.stderr,
                receipt_sha256=digest(receipt) if receipt.exists() else None,
                receipt={k: v for k, v in raw.items() if k != 'stdout'},
                resource_scope='phase endpoints separate from whole-process setup/observation/serialization/destruction')
            if report is None:
                row['unparsed_or_rejected_stdout'] = raw.get('stdout')
            out.write(json.dumps(row, separators=(',', ':')) + '\n')
            out.flush()
            if (executed.returncode or raw.get('exit_code') != 0 or raw.get('timed_out')
                    or not bound or not validation['all_phase_checks_passed']):
                raise SystemExit('failed observation retained; matrix stopped')
            print(json.dumps(dict(completed=order+1, total=len(cases), mode=args.mode, **case)), flush=True)
    final = dict(sources_unchanged=frozen == sources(), binary_unchanged=binary_hash == digest(binary),
                 runner_unchanged=runner_hash == digest(Path(__file__)), rows=len(cases),
                 runs_sha256=digest(args.output/'runs.jsonl'), hardware_admission='blocked')
    (args.output/'verification.json').write_text(json.dumps(final, indent=2) + '\n')
    if not all(final[k] for k in ['sources_unchanged', 'binary_unchanged', 'runner_unchanged']):
        raise SystemExit('binding changed; observations retained but not accepted')


if __name__ == '__main__':
    main()
