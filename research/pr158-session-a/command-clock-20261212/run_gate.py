#!/usr/bin/env python3
"""One immutable, std-only command-clock correctness/layout attempt."""
import argparse
import fcntl
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import signal
import subprocess
import time

ROOT = Path(__file__).resolve().parents[3]
STUDY = Path(__file__).resolve().parent
SOURCE = ROOT / 'crates/nazo-state-server/src/command_clock.rs'
ORACLE = STUDY / 'oracle.rs'
RUSTC = Path('/workspace/scratch/59073e5e7fc1/audit-toolchain/toolchains/1.100.0-x86_64-unknown-linux-gnu/bin/rustc')
LOCK = Path('/workspace/scratch/nazo-state-pr158-heavy.lock')


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def git(*args):
    return subprocess.check_output(['git', *args], cwd=ROOT, text=True).strip()


def run(command):
    started = time.monotonic()
    child = subprocess.Popen(command, cwd=ROOT, stdout=subprocess.PIPE,
                             stderr=subprocess.STDOUT, text=True, start_new_session=True)
    timed_out = False
    try:
        output, _ = child.communicate(timeout=30)
    except subprocess.TimeoutExpired:
        timed_out = True
        try:
            os.killpg(child.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
        output, _ = child.communicate()
    except BaseException:
        try:
            os.killpg(child.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
        child.communicate()
        raise
    return dict(command=[str(arg) for arg in command], exit=child.returncode,
                timed_out=timed_out, seconds=round(time.monotonic() - started, 6),
                output=output)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('attempt')
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    assert re.fullmatch(r'[A-Za-z0-9][A-Za-z0-9_.-]*', args.attempt)
    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=False)
    receipt = dict(schema='pr158-command-clock-std-v1', attempt=args.attempt,
                   started_utc=time.strftime('%Y-%m-%dT%H:%M:%SZ', time.gmtime()),
                   source_sha=git('rev-parse', 'HEAD'), source_tree=git('rev-parse', 'HEAD^{tree}'),
                   product_path=str(SOURCE), product_sha256=digest(SOURCE),
                   oracle_path=str(ORACLE), oracle_sha256=digest(ORACLE),
                   driver_sha256=digest(Path(__file__)), wrapper_path_verified=False,
                   cpu=8, profile='Rust1.100.0 std-only O0/debug0/CGU1/panic-unwind',
                   performance_accepted=False, steps=[], status='preflight', exit=1)
    try:
        assert not git('status', '--porcelain'), 'freeze a clean source before running'
        source_path = re.search(r'#\[path = "([^"]+)"\]', ORACLE.read_text()).group(1)
        assert (ORACLE.parent / source_path).resolve() == SOURCE.resolve()
        receipt['wrapper_path_verified'] = True
        with LOCK.open('a+') as lock:
            receipt['lock_inode'] = os.fstat(lock.fileno()).st_ino
            assert receipt['lock_inode'] == 265119
            try:
                fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
            except BlockingIOError:
                receipt.update(status='heavy-slot-occupied', exit=75)
                return 75
            assert 8 in os.sched_getaffinity(0)
            os.sched_setaffinity(0, {8})
            receipt['affinity'] = sorted(os.sched_getaffinity(0))
            receipt['free_bytes'] = shutil.disk_usage(output).free
            if receipt['free_bytes'] < 64 * 1024 * 1024:
                receipt.update(status='disk-preflight-blocked', exit=78)
                return 78
            version = run([str(RUSTC), '-vV'])
            receipt['steps'].append(version)
            assert version['exit'] == 0 and not version['timed_out']
            assert version['output'].startswith('rustc 1.100.0 ')
            flags = ['--edition=2024', '-C', 'opt-level=0', '-C', 'debuginfo=0',
                     '-C', 'codegen-units=1', '-C', 'panic=unwind']
            test_binary = output / 'clock-tests'
            layout_binary = output / 'clock-layout'
            commands = [
                [str(RUSTC), *flags, '--test', str(ORACLE), '-o', str(test_binary)],
                [str(test_binary), '--test-threads=1'],
                [str(RUSTC), *flags, str(ORACLE), '-o', str(layout_binary)],
                [str(layout_binary)],
            ]
            for command in commands:
                step = run(command)
                receipt['steps'].append(step)
                if step['exit'] != 0 or step['timed_out']:
                    receipt.update(status='command-failed', exit=1)
                    return 1
            result = re.search(r'test result: ok\. (\d+) passed; (\d+) failed;',
                               receipt['steps'][2]['output'])
            assert result and result.groups() == ('8', '0'), 'exact eight common controls required'
            receipt['tests'] = dict(passed=8, failed=0)
            receipt['layout'] = json.loads(receipt['steps'][-1]['output'])
            receipt['test_binary_sha256'] = digest(test_binary)
            receipt['layout_binary_sha256'] = digest(layout_binary)
            assert digest(SOURCE) == receipt['product_sha256']
            assert digest(ORACLE) == receipt['oracle_sha256']
            receipt.update(status='passed', exit=0)
            return 0
    except BaseException as error:
        receipt.update(status='gate-error', error=f'{type(error).__name__}: {error}', exit=1)
        return 1
    finally:
        with (output / 'receipt.json').open('x') as target:
            json.dump(receipt, target, indent=2, sort_keys=True)
            target.write('\n')
        print(json.dumps({key: receipt[key] for key in
                          ['attempt', 'source_sha', 'product_sha256', 'status', 'exit']}
                         | {key: receipt[key] for key in ['tests', 'layout'] if key in receipt}))


if __name__ == '__main__':
    raise SystemExit(main())
