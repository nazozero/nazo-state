#!/usr/bin/env python3
"""Run the actual full-production core correctness gate under the shared lock."""
import argparse
import fcntl
import hashlib
import json
import os
from pathlib import Path
import subprocess
import time


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--repo', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--target-dir', type=Path, required=True)
    parser.add_argument('--lock', type=Path, required=True)
    args = parser.parse_args()
    with args.lock.open('a+') as lock:
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            raise SystemExit(75)
        output = args.output.resolve()
        output.mkdir(parents=True, exist_ok=False)
        env = os.environ.copy()
        for key in list(env):
            if key.startswith('CARGO_PROFILE_') or key in (
                    'RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS', 'RUSTC_WRAPPER',
                    'RUSTC_WORKSPACE_WRAPPER'):
                env.pop(key)
        env.update(CARGO_INCREMENTAL='0', CARGO_BUILD_JOBS='2',
                   CARGO_TARGET_DIR=str(args.target_dir.resolve()),
                   CARGO_PROFILE_TEST_OPT_LEVEL='0', CARGO_PROFILE_TEST_DEBUG='0',
                   CARGO_PROFILE_TEST_CODEGEN_UNITS='128')
        cargo = env.get('CARGO', 'cargo')
        patch = subprocess.check_output(['git', 'diff', '--binary', 'HEAD'], cwd=args.repo)
        (output / 'source.patch').write_bytes(patch)
        receipt = {
            'started_at_utc': time.strftime('%Y-%m-%dT%H:%M:%SZ', time.gmtime()),
            'head': subprocess.check_output(['git', 'rev-parse', 'HEAD'], cwd=args.repo, text=True).strip(),
            'patch_sha256': hashlib.sha256(patch).hexdigest(),
            'environment': {k: v for k, v in env.items() if k.startswith('CARGO_')},
            'rustc': subprocess.check_output([env.get('RUSTC', 'rustc'), '-Vv'], env=env, text=True),
            'runs': [], 'complete': False,
        }
        command = [cargo, 'test', '--offline', '--locked', '-p', 'nazo-state',
                   '--no-default-features', '--features',
                   'fixed-clock,key-watch,json,search,vector,timeseries,probabilistic',
                   '--lib', '--test', 'timeseries_storage', '--test', 'native_capability_types',
                   '--no-run', '--message-format=json-render-diagnostics']
        print('acquired heavy.lock; building full-production core gate', flush=True)
        start = time.monotonic()
        with (output / 'cargo.jsonl').open('w') as stdout, (output / 'cargo.log').open('w') as stderr:
            result = subprocess.run(command, cwd=args.repo, env=env, stdout=stdout, stderr=stderr)
        receipt['build'] = {'command': command, 'exit': result.returncode,
                            'seconds': time.monotonic() - start}
        if result.returncode == 0:
            for line in (output / 'cargo.jsonl').read_text().splitlines():
                try:
                    row = json.loads(line)
                except ValueError:
                    continue
                if row.get('reason') != 'compiler-artifact' or not row.get('executable'):
                    continue
                binary = row['executable']
                name = row['target']['name']
                filters = ['native::timeseries::', 'native::probabilistic::', 'native::tests::'] if name == 'nazo_state' else ['']
                for number, test_filter in enumerate(filters):
                    run = [binary, test_filter, '--test-threads=1', '--nocapture']
                    result = subprocess.run(run, capture_output=True, text=True, timeout=120)
                    log = f'{name}-{number}.log'
                    (output / log).write_text(result.stdout + result.stderr)
                    receipt['runs'].append({'command': run, 'exit': result.returncode,
                        'features': row.get('features'), 'log': log,
                        'elf_sha256': hashlib.sha256(Path(binary).read_bytes()).hexdigest()})
        receipt['complete'] = receipt['build']['exit'] == 0 and bool(receipt['runs']) and all(r['exit'] == 0 for r in receipt['runs'])
        receipt['finished_at_utc'] = time.strftime('%Y-%m-%dT%H:%M:%SZ', time.gmtime())
        if subprocess.check_output(['git', 'diff', '--binary', 'HEAD'], cwd=args.repo) != patch:
            receipt['complete'] = False
            receipt['source_changed'] = True
        (output / 'receipt.json').write_text(json.dumps(receipt, indent=2) + '\n')
        print(json.dumps({'complete': receipt['complete'], 'build': receipt['build'],
                          'tests': [{'command': r['command'], 'exit': r['exit']} for r in receipt['runs']]}), flush=True)
        raise SystemExit(0 if receipt['complete'] else 1)


if __name__ == '__main__':
    main()
