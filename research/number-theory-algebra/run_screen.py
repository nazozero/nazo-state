#!/usr/bin/env python3
"""Run the preregistered diagnostic matrix serially; retain every raw row.

This runner never labels CPU affinity as exclusive hardware. A formal isolated
run needs separately verified host reservation and its own source-frozen plan.
"""

import argparse
import csv
import fcntl
import hashlib
import io
import itertools
import json
import os
from pathlib import Path
import platform
import random
import resource
import subprocess
import time

from build_screen import CARGO, RUSTC, source_hashes


HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]


def digest(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def command(args, **kwargs):
    return subprocess.check_output(args, text=True, **kwargs).strip()


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--cpu', type=int, default=4)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--binary', type=Path, default=HERE / 'kernel/target/x86_64-unknown-linux-gnu/release/page_screen')
    parser.add_argument('--read-ops', type=int, default=1_048_576)
    parser.add_argument('--rotate-ops', type=int, default=2048)
    parser.add_argument('--pages', type=int, nargs='+', default=[1, 4096])
    parser.add_argument('--seeds', type=int, nargs='+', default=[11, 23, 37, 53, 71])
    args = parser.parse_args()
    assert args.cpu in os.sched_getaffinity(0)
    assert args.binary.is_file()
    build = json.loads(Path(str(args.binary) + '.build.json').read_text())
    assert build['binary_sha256'] == digest(args.binary), 'Binary differs from controlled build.'
    assert build['sources_sha256'] == source_hashes(), 'Source differs from controlled build.'
    assert build['features'] == [] and build['default_features'] is False
    assert build['rustc'] == command([RUSTC, '+1.100.0', '-Vv'])
    assert build['cargo'] == command([CARGO, '+1.100.0', '-V'])
    assert build['rustflags'] == '-C target-cpu=native'
    assert build['target'] == 'x86_64-unknown-linux-gnu'
    assert not args.output.exists(), 'Use a fresh output directory; never overwrite raw trials.'
    args.output.mkdir(parents=True)

    # Cooperative same-workspace serialization, explicitly not host exclusivity.
    with open('/tmp/nazo-state-number-algebra-screen.lock', 'a') as reservation:
        fcntl.flock(reservation, fcntl.LOCK_EX | fcntl.LOCK_NB)
        configs = list(itertools.product(args.seeds, args.pages, [1, 2, 4, 8],
                                         ['uniform', 'residue_collision'],
                                         ['scalar', 'swar', 'residue_swar', 'hashbrown', 'polynomial',
                                          'guarded_polynomial', 'selected_polynomial']))
        random.Random(20261129).shuffle(configs)
        manifest = dict(
            schema=1, evidence_kind='diagnostic, serialized process-affinity run',
            physical_core_exclusivity='not established',
            exclusive_vcpu_reservation='not established; cooperative lock only',
            requested_cpu=args.cpu, controller_affinity=sorted(os.sched_getaffinity(0)),
            source=command(['git', 'rev-parse', 'HEAD'], cwd=REPO),
            tracked_changes=command(['git', 'status', '--porcelain', '--untracked-files=no'], cwd=REPO),
            binary=str(args.binary.resolve()), binary_sha256=digest(args.binary),
            rustc=command([RUSTC, '+1.100.0', '-Vv']),
            cargo=command([CARGO, '+1.100.0', '-V']),
            platform=platform.platform(), cpuinfo=Path('/proc/cpuinfo').read_text(),
            memory=Path('/proc/meminfo').read_text(),
            cgroup=Path('/proc/self/cgroup').read_text(),
            sys_exposed=Path('/sys').exists(),
            read_ops=args.read_ops, rotate_ops=args.rotate_ops,
            variant_order=configs, order_seed=20261129,
            command_line=__import__('sys').argv,
            started_utc=time.strftime('%Y-%m-%dT%H:%M:%SZ', time.gmtime()),
            build_provenance=build,
            rustflags=build['rustflags'],
            notes=['No compiler or parallel trial is launched by this runner.',
                   'Native u64 payload, supplied stable prehash; no TTL/transactions/durability.',
                   'Each case constructs once, reads, overwrites, rotates, validates, then drops.',
                   'ns_per_op is an aggregate mean, not a request percentile.',
                   'Construction/retuning and drop rows are retained separately.'])
        if manifest['tracked_changes']:
            raise RuntimeError('Tracked working tree must be clean at source freeze.')
        manifest_path = args.output / 'environment.json'
        manifest_path.write_text(json.dumps(manifest, indent=2) + '\n')
        columns = ['trial', 'backend', 'occupancy', 'pages', 'mode', 'seed', 'workload',
                   'operations', 'elapsed_ns', 'ns_per_op', 'checksum', 'errors', 'resident_bytes']
        with (args.output / 'trials.csv').open('x', newline='') as raw, \
             (args.output / 'processes.csv').open('x', newline='') as process_file:
            writer = csv.DictWriter(raw, fieldnames=columns, lineterminator='\n')
            writer.writeheader()
            process_writer = csv.writer(process_file, lineterminator='\n')
            process_writer.writerow(['trial', 'wall_seconds', 'user_seconds', 'system_seconds', 'exit_code'])
            for trial, (seed, pages, occupancy, mode, backend) in enumerate(configs):
                cmd = ['taskset', '-c', str(args.cpu), str(args.binary), backend, str(occupancy),
                       str(pages), mode, str(seed), str(args.read_ops), str(args.rotate_ops)]
                before = resource.getrusage(resource.RUSAGE_CHILDREN)
                start = time.monotonic()
                result = subprocess.run(cmd, text=True, capture_output=True)
                elapsed = time.monotonic() - start
                after = resource.getrusage(resource.RUSAGE_CHILDREN)
                process_writer.writerow([trial, elapsed, after.ru_utime-before.ru_utime,
                                         after.ru_stime-before.ru_stime, result.returncode])
                process_file.flush()
                os.fsync(process_file.fileno())
                if result.returncode:
                    (args.output / f'failure-{trial}.txt').write_text(
                        repr(cmd) + '\nSTDOUT\n' + result.stdout + '\nSTDERR\n' + result.stderr)
                    raise RuntimeError(f'Trial {trial} failed; all earlier rows retained.')
                assert result.stderr.strip() == f'observed_affinity={args.cpu}', 'Child affinity mismatch.'
                rows = list(csv.DictReader(io.StringIO(result.stdout)))
                assert [r['workload'] for r in rows] == [
                    'construction', 'hit', 'miss', 'mixed', 'dependent_hit', 'overwrite', 'rotate', 'drop']
                for row in rows:
                    assert int(row['errors']) == 0
                    assert int(row['operations']) > 0
                    assert row['backend'] == backend and int(row['seed']) == seed
                    row['trial'] = trial
                    writer.writerow(row)
                    raw.flush()
                    os.fsync(raw.fileno())
                if (trial + 1) % 20 == 0 or trial + 1 == len(configs):
                    print(f'Completed {trial + 1}/{len(configs)} cases; all raw rows retained.', flush=True)
        manifest['finished_utc'] = time.strftime('%Y-%m-%dT%H:%M:%SZ', time.gmtime())
        manifest['completed_cases'] = len(configs)
        manifest['raw_rows'] = len(configs) * 8
        manifest['trials_sha256'] = digest(args.output / 'trials.csv')
        manifest['processes_sha256'] = digest(args.output / 'processes.csv')
        manifest_path.write_text(json.dumps(manifest, indent=2) + '\n')


if __name__ == '__main__':
    main()
