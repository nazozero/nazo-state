#!/usr/bin/env python3
"""Run necessary core API gates, taking the existing timing lock per command."""
import datetime
import fcntl
import hashlib
import json
import os
from pathlib import Path
import re
import signal
import subprocess
import time

ROOT = Path('/workspace/scratch/b33a0b663bb4/nazo-state')
AUDIT = ROOT / 'research/33-read-intent-round10/audit/core-gates'
BIN = Path('/workspace/scratch/8fc155a8ccb5/toolchain/rustup/toolchains/1.100.0-x86_64-unknown-linux-gnu/bin')
LOCK = Path('/tmp/nazo-state-round5-timing.lock')
TARGET = '/workspace/scratch/b33a0b663bb4/build-core'
ENV_OVERRIDES = {
    'PATH': str(BIN) + os.pathsep + os.environ.get('PATH', ''),
    'CARGO_HOME': '/workspace/scratch/f24e11454917/toolchain/cargo',
    'CARGO_TARGET_DIR': TARGET,
    'RUSTC': str(BIN / 'rustc'),
    'RUSTDOC': str(BIN / 'rustdoc'),
    'CARGO_TERM_COLOR': 'never',
}
COMMANDS = [
    ('fmt', ['fmt', '--all']),
    ('fmt-check', ['fmt', '--all', '--check']),
    ('debug-all', ['test', '--locked', '--offline', '--all-features']),
    ('release-all', ['test', '--locked', '--offline', '--all-features', '--release']),
    ('no-default', ['test', '--locked', '--offline', '--no-default-features']),
    ('clippy', ['clippy', '--locked', '--offline', '--all-features', '--all-targets', '--', '-D', 'warnings']),
]


def now():
    return datetime.datetime.now(datetime.timezone.utc).isoformat()


def digest(data):
    return hashlib.sha256(data).hexdigest()


def inputs():
    paths = [ROOT / name for name in ['Cargo.toml', 'Cargo.lock', 'rust-toolchain.toml']]
    for directory in ['src', 'tests', 'examples', 'benches']:
        paths.extend((ROOT / directory).rglob('*.rs'))
    return {str(path.relative_to(ROOT)): digest(path.read_bytes()) for path in sorted(paths) if path.is_file()}


def test_counts(output):
    suite = None
    summaries = []
    ignored_tests = []
    for line in output.splitlines():
        if 'Running unittests ' in line or 'Running tests/' in line:
            suite = line.strip()
        elif line.strip().startswith('Doc-tests '):
            suite = line.strip()
        if line.startswith('test ') and ' ... ignored' in line:
            ignored_tests.append({'suite': suite, 'test': line})
        match = re.match(r'test result: (\w+)\. (\d+) passed; (\d+) failed; (\d+) ignored; (\d+) measured; (\d+) filtered out;', line)
        if match:
            summaries.append({'suite': suite, 'status': match[1], 'passed': int(match[2]), 'failed': int(match[3]), 'ignored': int(match[4]), 'measured': int(match[5]), 'filtered_out': int(match[6])})
    if not summaries:
        return None
    ordinary = [s for s in summaries if s['suite'] and not s['suite'].startswith('Doc-tests')]
    docs = [s for s in summaries if s['suite'] and s['suite'].startswith('Doc-tests')]
    return {
        'ordinary_passed': sum(s['passed'] for s in ordinary),
        'ordinary_failed': sum(s['failed'] for s in ordinary),
        'ordinary_ignored': sum(s['ignored'] for s in ordinary),
        'doctests_passed': sum(s['passed'] for s in docs),
        'doctests_failed': sum(s['failed'] for s in docs),
        'doctests_ignored': sum(s['ignored'] for s in docs),
        'summaries': summaries,
        'ignored_entries': ignored_tests,
    }


AUDIT.mkdir(parents=True, exist_ok=True)
env = os.environ.copy()
env.update(ENV_OVERRIDES)
compiler = subprocess.run([str(BIN / 'rustc'), '--version', '--verbose'], env=env, capture_output=True, text=True, check=True).stdout
assert compiler.startswith('rustc 1.100.0 ')
results = []
for label, args in COMMANDS:
    destination = AUDIT / (label + '.json')
    assert not destination.exists(), 'Refusing to replace an existing gate receipt: ' + str(destination)
    receipt = {
        'label': label,
        'command': [str(BIN / 'cargo'), *args],
        'cwd': str(ROOT),
        'environment': ENV_OVERRIDES,
        'compiler': compiler,
        'lock_path': str(LOCK),
        'queued_at': now(),
        'timeout_seconds': 180,
    }
    destination.write_text(json.dumps(receipt, indent=2) + '\n')
    print('QUEUED ' + label, flush=True)
    with LOCK.open('a+') as shared_lock:
        fcntl.flock(shared_lock, fcntl.LOCK_EX)
        receipt['lock_acquired_at'] = now()
        stat = os.fstat(shared_lock.fileno())
        receipt['lock_device_inode'] = [stat.st_dev, stat.st_ino]
        receipt['input_sha256_before'] = inputs()
        receipt['started_at'] = now()
        destination.write_text(json.dumps(receipt, indent=2) + '\n')
        print('START ' + label, flush=True)
        start = time.monotonic()
        child = subprocess.Popen(receipt['command'], cwd=ROOT, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, start_new_session=True, pass_fds=(shared_lock.fileno(),))
        receipt['timed_out'] = False
        try:
            output, _ = child.communicate(timeout=180)
        except subprocess.TimeoutExpired:
            receipt['timed_out'] = True
            os.killpg(child.pid, signal.SIGKILL)
            output, _ = child.communicate()
        receipt['finished_at'] = now()
        receipt['elapsed_seconds'] = time.monotonic() - start
        receipt['exit_code'] = child.returncode
        receipt['input_sha256_after'] = inputs()
        receipt['changed_inputs'] = [name for name in receipt['input_sha256_before'] if receipt['input_sha256_before'][name] != receipt['input_sha256_after'].get(name)]
        receipt['output_sha256'] = digest(output.encode())
        receipt['tests'] = test_counts(output)
        (AUDIT / (label + '.log')).write_text(output)
        receipt['lock_release_after_children_finished_at'] = now()
        destination.write_text(json.dumps(receipt, indent=2) + '\n')
    results.append({key: receipt.get(key) for key in ['label', 'exit_code', 'timed_out', 'changed_inputs', 'tests']})
    (AUDIT / 'summary.json').write_text(json.dumps(results, indent=2) + '\n')
    counts = receipt['tests']
    print(json.dumps({'label': label, 'exit_code': child.returncode, 'timed_out': receipt['timed_out'], 'elapsed_seconds': receipt['elapsed_seconds'], 'changed_inputs': receipt['changed_inputs'], 'counts': None if counts is None else {key: counts[key] for key in ['ordinary_passed', 'ordinary_failed', 'ordinary_ignored', 'doctests_passed', 'doctests_failed']}}), flush=True)
    if child.returncode != 0 or receipt['timed_out'] or (label != 'fmt' and receipt['changed_inputs']):
        raise SystemExit(1)
