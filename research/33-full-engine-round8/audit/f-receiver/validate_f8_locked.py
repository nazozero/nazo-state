#!/usr/bin/env python3
"""One F8 recipient correctness gate; no benchmark or frozen-source mutation."""
import datetime
import fcntl
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import signal
import socket
import subprocess
import time

HERE = Path(__file__).resolve().parent
AUDIT = HERE.parent
REPO = AUDIT.parents[2]
OUT = HERE / 'integration-validation' / 'attempt-01'
SOURCE = Path('/tmp/nazo-p8-f8-integration-9a14c82de1a3')
TARGET = Path('/tmp/nazo-state-p8-retirement-9a14c82de1a3')
TOOLCHAIN = Path('/workspace/scratch/2e9d55551e95/toolchain/rustup/toolchains/1.100.0-x86_64-unknown-linux-gnu/bin')
LOCK = Path('/tmp/nazo-state-round5-timing.lock')
F8 = 'cb6b816923bd6f074599e7eda7afed3dea2df7d5'
PATCH_SHA = 'b431dde9641ff46c6c1339f9dd7a31198d115797cdd1f9d0ec4d48fbefa11945'
STORE_SHA = '14feab68b899a60bfd8957aabb74bf7449ba0f9cc700644035849028212b8a93'
TEST_SHA = 'cde12b3dcd937774b51782820f018deef49a21ee048fbe44d062573747105924'


def utc():
    return datetime.datetime.now(datetime.timezone.utc).isoformat(timespec='microseconds')


def sha(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def emit(event, **kwargs):
    print(json.dumps(dict(event=event, utc=utc(), **kwargs)), flush=True)


def save():
    (OUT / 'BUILD_TEST_RECEIPT.json').write_text(json.dumps(receipt, indent=2) + '\n')


def source_check():
    actual = {str(p.relative_to(SOURCE)) for p in SOURCE.rglob('*') if p.is_file()}
    if actual != set(receipt['source_sha256']):
        raise RuntimeError('integration source file set changed')
    for name, expected in receipt['source_sha256'].items():
        if sha(SOURCE / name) != expected:
            raise RuntimeError('integration source changed: ' + name)
    for name, expected in receipt['protected_frozen_sha256'].items():
        if sha(name) != expected:
            raise RuntimeError('frozen input changed: ' + name)


def child_affinity():
    os.sched_setaffinity(0, initial_affinity)


def step(name, command, timeout=300):
    path = OUT / (name + '.log')
    item = dict(name=name, command=command, cwd=str(SOURCE), start_utc=utc(),
                child_initial_affinity=sorted(initial_affinity), timeout_seconds=timeout)
    receipt['steps'].append(item)
    save()
    emit('step_started', name=name)
    started = time.monotonic()
    child = None
    try:
        with path.open('wb') as stream:
            child = subprocess.Popen(command, cwd=SOURCE, env=env, stdout=stream,
                                     stderr=subprocess.STDOUT, start_new_session=True,
                                     preexec_fn=child_affinity)
            item['pid'] = child.pid
            item['child_observed_affinity_after_spawn'] = sorted(os.sched_getaffinity(child.pid))
            save()
            item['exit_code'] = child.wait(timeout=timeout)
    except BaseException as error:
        item['error'] = repr(error)
        if child is not None:
            try:
                os.killpg(child.pid, signal.SIGTERM)
            except ProcessLookupError:
                pass
            try:
                child.wait(timeout=5)
            except subprocess.TimeoutExpired:
                os.killpg(child.pid, signal.SIGKILL)
                child.wait()
            item['exit_code'] = child.returncode
        raise
    finally:
        item.update(end_utc=utc(), seconds=time.monotonic() - started,
                    log=str(path.relative_to(REPO)), log_sha256=sha(path))
        text = path.read_text(errors='replace')
        item['test_result_lines'] = [line for line in text.splitlines() if line.startswith('test result:')]
        item['own_compiler_artifacts'] = []
        for line in text.splitlines():
            try:
                obj = json.loads(line)
            except (json.JSONDecodeError, ValueError):
                continue
            if obj.get('reason') != 'compiler-artifact' or obj.get('manifest_path') != str(SOURCE / 'Cargo.toml'):
                continue
            art = {key: obj.get(key) for key in ('package_id', 'manifest_path', 'target', 'profile', 'features', 'fresh', 'executable')}
            art['files_sha256'] = {file: sha(file) for file in obj['filenames'] if Path(file).is_file()}
            executable = obj.get('executable')
            if executable:
                depfile = Path(executable + '.d')
                if depfile.is_file():
                    dest = OUT / (name + '-' + depfile.name)
                    shutil.copyfile(depfile, dest)
                    art['depfile'] = str(dest.relative_to(REPO))
                    art['depfile_sha256'] = sha(dest)
            item['own_compiler_artifacts'].append(art)
        save()
        emit('step_completed', name=name, exit_code=item.get('exit_code'), seconds=item['seconds'])
    if item['exit_code'] != 0:
        raise RuntimeError(name + ' failed; full log preserved')


OUT.mkdir(parents=True, exist_ok=False)
compat_path = AUDIT / 'F_RECEIVER_COMPATIBILITY.json'
compat = json.loads(compat_path.read_text())
assert compat['latest_f8'] == F8 and compat['integration_directory'] == str(SOURCE)
assert len(compat['integration_files']) == 16
assert sha(SOURCE / 'src/store.rs') == STORE_SHA
assert sha(SOURCE / 'tests/p8_round8_retirement.rs') == TEST_SHA
patch = AUDIT.parent / 'candidates/f8-normal-reverse-release.patch'
assert sha(patch) == PATCH_SHA
initial_affinity = set(os.sched_getaffinity(0))
protected = set()
for relative in ('harness', 'unlock-order/harness', 'unlock-order/engine', 'scheduler-diagnostic/harness'):
    base = AUDIT.parent / relative
    for p in base.rglob('*'):
        if p.is_file() and ('target' not in p.parts) and (p.suffix == '.rs' or p.name in ('Cargo.lock', 'Cargo.toml', 'rust-toolchain.toml')):
            protected.add(p)
protected.update((REPO / 'src').glob('*.rs'))
protected.update(REPO / name for name in ('Cargo.toml', 'Cargo.lock', 'rust-toolchain.toml'))
protected.update(AUDIT.parent / name for name in ('PLAN.json', 'DIAGNOSTIC_PLAN.json', 'unlock-order/PLAN.json', 'scheduler-diagnostic/PLAN.json'))
protected.update(p for p in (REPO.parent / 'bin').glob('bench-full-engine-*') if p.is_file())
protected.add(AUDIT.parent / 'unlock-order/bin/bench-unlock-order-normal')
protected.add(AUDIT.parent / 'scheduler-diagnostic/bin/bench-scheduler-diagnostic-phases')
receipt = dict(schema='nazo-f8-recipient-correctness-gate-v1', status='waiting_for_shared_lock',
               requested_utc=utc(), pid=os.getpid(), ppid=os.getppid(), host=socket.gethostname(),
               process_status=[line for line in Path('/proc/self/status').read_text().splitlines()
                               if line.split(':', 1)[0] in ('Name', 'Pid', 'PPid', 'NSpid', 'Threads', 'Cpus_allowed_list', 'Mems_allowed_list')],
               process_visibility='executor PID namespace; not an inventory of all host namespaces',
               based_on_f8_commit=F8, source_directory=str(SOURCE), target_directory=str(TARGET),
               source_identity='exported exact F8 files plus the bound two-normal-exit patch and separately copied P8 tests; not a new Git commit',
               static_compatibility_receipt=str(compat_path.relative_to(REPO)), static_compatibility_sha256=sha(compat_path),
               patch=str(patch.relative_to(REPO)), patch_sha256=PATCH_SHA,
               source_sha256={name: info['sha256'] for name, info in compat['integration_files'].items()},
               protected_frozen_sha256={str(p): sha(p) for p in sorted(protected)},
               controller_initial_affinity=sorted(initial_affinity), lock_path=str(LOCK),
               lock_scope='entire source-check/build/test/artifact-binding window',
               protocol='cooperative shared advisory flock; not physical host exclusivity',
               features_requested='--all-features', declared_crate_features=['default', 'persistence'],
               benchmarks_executed=False, performance_transfer_from_c2=False,
               copied_p8_test_count=4, original_f8_test_files_unchanged=True,
               driver_sha256=sha(__file__), steps=[])
env = os.environ.copy()
env.update(CARGO_HOME='/workspace/scratch/f24e11454917/toolchain/cargo',
           CARGO_TARGET_DIR=str(TARGET), CARGO_INCREMENTAL='0', CARGO_BUILD_JOBS='2',
           RUSTC=str(TOOLCHAIN / 'rustc'), RUSTDOC=str(TOOLCHAIN / 'rustdoc'), RUSTFLAGS='',
           PATH=str(TOOLCHAIN) + os.pathsep + env['PATH'])
env.pop('CARGO_PROFILE_RELEASE_DEBUG', None)
receipt['build_env'] = {key: env[key] for key in ('CARGO_HOME', 'CARGO_TARGET_DIR', 'CARGO_INCREMENTAL', 'CARGO_BUILD_JOBS', 'RUSTC', 'RUSTDOC', 'RUSTFLAGS')}
save()
emit('waiting_for_shared_lock', pid=os.getpid())
lock_file = LOCK.open('a+b')
acquired = False
try:
    fcntl.flock(lock_file, fcntl.LOCK_EX)
    acquired = True
    lock_stat = os.fstat(lock_file.fileno())
    receipt.update(status='running_under_shared_lock', lock_acquired_utc=utc(),
                   lock_device=lock_stat.st_dev, lock_inode=lock_stat.st_ino,
                   space_before={str(p): shutil.disk_usage(p)._asdict() for p in (SOURCE, REPO)})
    save()
    emit('shared_lock_acquired', inode=lock_stat.st_ino)
    source_check()
    receipt['rustc'] = subprocess.check_output([str(TOOLCHAIN / 'rustc'), '-Vv'], text=True, env=env)
    cargo = str(TOOLCHAIN / 'cargo')
    step('fmt', [cargo, 'fmt', '--all', '--', '--check'])
    step('all-features', [cargo, 'test', '--offline', '--locked', '--all-features', '--message-format=json-render-diagnostics'])
    step('strict-clippy', [cargo, 'clippy', '--offline', '--locked', '--all-features', '--all-targets', '--message-format=json-render-diagnostics', '--', '-D', 'warnings'])
    step('release-p8-retirement', [cargo, 'test', '--offline', '--locked', '--release', '--all-features', '--test', 'p8_round8_retirement', '--message-format=json-render-diagnostics'])
    source_check()
    now = LOCK.stat()
    assert (now.st_dev, now.st_ino) == (lock_stat.st_dev, lock_stat.st_ino)
    receipt.update(status='passed', source_unchanged=True, protected_frozen_unchanged=True,
                   lock_path_stable=True, space_after={str(p): shutil.disk_usage(p)._asdict() for p in (SOURCE, REPO)})
    save()
except BaseException as error:
    receipt.update(status='failed', error=repr(error))
    save()
    raise
finally:
    if acquired:
        receipt['lock_release_begin_utc'] = utc()
        fcntl.flock(lock_file, fcntl.LOCK_UN)
        receipt['lock_released_utc'] = utc()
    lock_file.close()
    save()
    emit('validation_finished', status=receipt['status'], lock_acquired=acquired)
