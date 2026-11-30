#!/usr/bin/env python3
"""Execute the sole exclusive-read mutation with a bounded real Rust test."""
import datetime
import difflib
import fcntl
import hashlib
import json
import os
from pathlib import Path
import shutil
import signal
import subprocess
import time

SOURCE = Path('/workspace/scratch/b33a0b663bb4/nazo-state')
WORK = Path('/workspace/scratch/b33a0b663bb4/negative-read-intent')
TARGET = Path('/workspace/scratch/b33a0b663bb4/build-negative')
AUDIT = SOURCE / 'research/33-read-intent-round10/audit/negative-exclusive'
BIN = Path('/workspace/scratch/8fc155a8ccb5/toolchain/rustup/toolchains/1.100.0-x86_64-unknown-linux-gnu/bin')
CARGO_HOME = '/workspace/scratch/f24e11454917/toolchain/cargo'
LOCK = Path('/tmp/nazo-state-round5-timing.lock')
TEST = 'held_read_many_admits_ordinary_reads_and_preserves_native_retirement'


def sha(data):
    return hashlib.sha256(data).hexdigest()


def now():
    return datetime.datetime.now(datetime.timezone.utc).isoformat()


def files(root):
    return [root / 'Cargo.toml', root / 'Cargo.lock', *sorted((root / 'src').glob('*.rs')), root / 'tests/read_many.rs']


def hashes(root):
    return {str(path.relative_to(root)): sha(path.read_bytes()) for path in files(root)}


AUDIT.mkdir(parents=True, exist_ok=True)
WORK.mkdir(exist_ok=False)
(WORK / 'tests').mkdir()
for name in ['Cargo.toml', 'Cargo.lock']:
    shutil.copyfile(SOURCE / name, WORK / name)
shutil.copytree(SOURCE / 'src', WORK / 'src')
shutil.copyfile(SOURCE / 'tests/read_many.rs', WORK / 'tests/read_many.rs')
original = (WORK / 'src/store.rs').read_text()
begin = original.index('    pub fn read_many<')
end = original.index('    /// Hash and route', begin)
method = original[begin:end]
old = 'self.shards[id].0.read()'
new = 'self.shards[id].0.write()'
assert method.count(old) == 1
changed = original[:begin] + method.replace(old, new, 1) + original[end:]
assert changed != original
(WORK / 'src/store.rs').write_text(changed)
(AUDIT / 'store.rs.before').write_text(original)
(AUDIT / 'store.rs.after').write_text(changed)
(AUDIT / 'mutation.patch').write_text(''.join(difflib.unified_diff(original.splitlines(keepends=True), changed.splitlines(keepends=True), fromfile='a/src/store.rs', tofile='b/src/store.rs')))
source_hashes = hashes(SOURCE)
mutated_hashes = hashes(WORK)
assert [name for name in source_hashes if source_hashes[name] != mutated_hashes[name]] == ['src/store.rs']

env = os.environ.copy()
overrides = {
    'PATH': str(BIN) + os.pathsep + env.get('PATH', ''),
    'CARGO_HOME': CARGO_HOME,
    'CARGO_TARGET_DIR': str(TARGET),
    'RUSTC': str(BIN / 'rustc'),
    'RUSTDOC': str(BIN / 'rustdoc'),
    'CARGO_TERM_COLOR': 'never',
}
env.update(overrides)
command = [str(BIN / 'cargo'), 'test', '--locked', '--offline', '--release', '--test', 'read_many', TEST, '--', '--exact']
receipt = {
    'purpose': 'One actual negative control; ordinary read uses exclusive guard only inside Store::read_many.',
    'command': command,
    'cwd': str(WORK),
    'environment': overrides,
    'timeout_seconds': 60,
    'source_root': str(SOURCE),
    'source_sha256': source_hashes,
    'mutated_sha256': mutated_hashes,
    'mutation_patch_sha256': sha((AUDIT / 'mutation.patch').read_bytes()),
    'lock_path': str(LOCK),
    'queued_at': now(),
}
(AUDIT / 'receipt.json').write_text(json.dumps(receipt, indent=2) + '\n')
with LOCK.open('a+') as shared_lock:
    fcntl.flock(shared_lock, fcntl.LOCK_EX)
    receipt['lock_acquired_at'] = now()
    stat = os.fstat(shared_lock.fileno())
    receipt['lock_device_inode'] = [stat.st_dev, stat.st_ino]
    compiler = subprocess.run([str(BIN / 'rustc'), '--version', '--verbose'], env=env, text=True, capture_output=True, check=True)
    receipt['compiler'] = compiler.stdout
    assert compiler.stdout.startswith('rustc 1.100.0 ')
    receipt['started_at'] = now()
    before = time.monotonic()
    child = subprocess.Popen(command, cwd=WORK, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, start_new_session=True, pass_fds=(shared_lock.fileno(),))
    receipt['pid'] = child.pid
    receipt['timed_out'] = False
    try:
        output, _ = child.communicate(timeout=60)
    except subprocess.TimeoutExpired:
        receipt['timed_out'] = True
        os.killpg(child.pid, signal.SIGKILL)
        output, _ = child.communicate()
    receipt['elapsed_seconds'] = time.monotonic() - before
    receipt['finished_at'] = now()
    receipt['exit_code'] = child.returncode
    receipt['mutated_after_sha256'] = hashes(WORK)
    assert receipt['mutated_after_sha256'] == mutated_hashes
    receipt['output_sha256'] = sha(output.encode())
    (AUDIT / 'output.log').write_text(output)
    receipt['expected_failure_observed'] = (
        not receipt['timed_out']
        and child.returncode == 101
        and 'running 1 test' in output
        and 'FAILED' in output
        and 'read_progress' not in output  # Rust prints the actual unwrap error/line, not source.
        and 'Err` value: Timeout' in output
    )
    receipt['lock_released_after_all_children_finished_at'] = now()
    (AUDIT / 'receipt.json').write_text(json.dumps(receipt, indent=2) + '\n')
print(json.dumps({key: receipt[key] for key in ['exit_code', 'timed_out', 'elapsed_seconds', 'expected_failure_observed']}, indent=2))
raise SystemExit(0 if receipt['expected_failure_observed'] else 1)
