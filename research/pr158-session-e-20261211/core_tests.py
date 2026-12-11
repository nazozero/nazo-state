#!/usr/bin/env python3
"""Build and run the current core under the shared research resource lock."""
import argparse
import datetime
import fcntl
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import time


def sha(path):
    with open(path, 'rb') as f:
        return hashlib.file_digest(f, 'sha256').hexdigest()


def now():
    return datetime.datetime.now(datetime.timezone.utc).isoformat()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--tree', type=Path, required=True)
    parser.add_argument('--target', type=Path, required=True)
    parser.add_argument('--cargo-home', type=Path, required=True)
    parser.add_argument('--toolchain', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--lock', type=Path, required=True)
    parser.add_argument('--wait-seconds', type=float, default=0)
    args = parser.parse_args()
    lock = args.lock.open('a+')
    deadline = time.monotonic() + min(45, max(0, args.wait_seconds))
    while True:
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
            break
        except BlockingIOError:
            if time.monotonic() >= deadline:
                print('Resource lock busy; no build or tests started.', flush=True)
                return 75
            time.sleep(0.25)
    args.output.mkdir(parents=True, exist_ok=False)
    env = os.environ.copy()
    overrides = {'PATH': str(args.toolchain) + ':' + env['PATH'],
                 'CARGO_HOME': str(args.cargo_home),
                 'CARGO_TARGET_DIR': str(args.target),
                 'CARGO_BUILD_JOBS': '2', 'CARGO_PROFILE_DEV_DEBUG': '0'}
    env.update(overrides)
    identity = {'started_at': now(), 'tree': str(args.tree.resolve()),
                'head': subprocess.check_output(['git', '-C', str(args.tree), 'rev-parse', 'HEAD'], text=True).strip(),
                'source': {}, 'environment': overrides,
                'rustc': subprocess.check_output([args.toolchain / 'rustc', '-Vv'], text=True),
                'tests': []}
    for name in ('src/native/search.rs', 'src/native/json.rs', 'src/native/vector.rs',
                 'src/native/search/vector_selection_tests.rs', 'src/native/json/selection_tests.rs'):
        path = args.tree / name
        if path.exists():
            identity['source'][name] = sha(path)
    manifest = args.output / 'manifest.json'
    def save():
        manifest.write_text(json.dumps(identity, indent=2) + '\n')
    command = [str(args.toolchain / 'cargo'), 'test', '--manifest-path', str(args.tree / 'Cargo.toml'),
               '-p', 'nazo-state', '--all-features', '--lib', '--no-run', '--locked', '--offline',
               '--message-format=json']
    identity['build_command'] = command
    save()
    print('Acquired resource lock; building core test executable.', flush=True)
    with (args.output / 'build.jsonl').open('w') as stdout, (args.output / 'build.log').open('w') as stderr:
        result = subprocess.run(command, env=env, cwd=args.tree, stdout=stdout, stderr=stderr)
    identity['build_exit_code'] = result.returncode
    identity['build_finished_at'] = now()
    save()
    if result.returncode:
        print((args.output / 'build.log').read_text()[-12000:], flush=True)
        return result.returncode
    executables = []
    for line in (args.output / 'build.jsonl').read_text().splitlines():
        record = json.loads(line)
        if record.get('reason') == 'compiler-artifact' and record.get('executable') and record.get('target', {}).get('name') == 'nazo_state':
            executables.append(record['executable'])
    if len(set(executables)) != 1:
        raise ValueError(f'Expected one core test executable, got {executables}')
    executable = args.output / 'core-tests'
    shutil.copy2(executables[0], executable)
    identity['executable'] = {'original': executables[0], 'saved': str(executable), 'sha256': sha(executable)}
    save()
    for test_filter in ('native::json', 'native::search', 'native::vector'):
        command = [str(executable), test_filter, '--test-threads=1']
        log = args.output / (test_filter.replace('::', '-') + '.log')
        test = {'filter': test_filter, 'command': command, 'started_at': now()}
        identity['tests'].append(test)
        save()
        with log.open('w') as output:
            result = subprocess.run(command, stdout=output, stderr=subprocess.STDOUT, timeout=180)
        test.update({'finished_at': now(), 'exit_code': result.returncode, 'log_sha256': sha(log)})
        save()
        print(log.read_text(), flush=True)
        if result.returncode:
            return result.returncode
    identity['finished_at'] = now()
    identity['passed'] = True
    save()
    return 0


if __name__ == '__main__':
    sys.exit(main())
