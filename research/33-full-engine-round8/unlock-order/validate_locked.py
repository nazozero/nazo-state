#!/usr/bin/env python3
"""Authorized build/test/tiny-admission window; never executes the formal plan."""
import datetime
import fcntl
import hashlib
import json
import os
import re
import shutil
import socket
import subprocess
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[2]
AUDIT = HERE / 'validation'
AUDIT.mkdir(exist_ok=True)
TARGET = Path('/tmp/nazo-state-p8-retirement-9a14c82de1a3')
BIN = Path('/workspace/scratch/2e9d55551e95/toolchain/rustup/toolchains/1.100.0-x86_64-unknown-linux-gnu/bin')
LOCK = Path('/tmp/nazo-state-round5-timing.lock')
PLAN_SHA = '027f15c32ef1857638931bbe53ad5e52e1af8f5338c2edb5fcb2044370b8be91'


def utc():
    return datetime.datetime.now(datetime.timezone.utc).isoformat(timespec='microseconds')


def sha(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def save():
    (AUDIT / 'BUILD_TEST_RECEIPT.json').write_text(json.dumps(receipt, indent=2) + '\n')


def progress(event, **more):
    print(json.dumps({'event': event, 'utc': utc(), **more}), flush=True)


binding = json.loads((HERE / 'SOURCE_BINDING.json').read_text())
assert sha(HERE / 'PLAN.json') == PLAN_SHA
assert sha(HERE / 'harness/src/main.rs') == 'f8262250cde5da0e6a238edba1ec68ea4e9be2740bf3ce69a507fc0d215f50dc'
assert sha(HERE / 'engine/src/store.rs') == '6780fea4f099b91fabbf5dbc486741b60f6d93d0ff43d22ef4549493feb56468'
status = [s for s in Path('/proc/self/status').read_text().splitlines()
          if s.split(':', 1)[0] in ('Name', 'Pid', 'PPid', 'NSpid', 'Threads', 'Cpus_allowed_list', 'Mems_allowed_list')]
receipt = {
    'purpose': 'build, tests, tiny three-backend correctness admission; no formal panel',
    'requested_utc': utc(), 'status': 'waiting_for_shared_lock',
    'pid': os.getpid(), 'ppid': os.getppid(), 'host': socket.gethostname(),
    'process_status': status, 'process_visibility': 'executor PID namespace, not an inventory of all host namespaces',
    'coordination_notice': 'https://github.com/nazozero/nazo-state/issues/42#issuecomment-7259316295',
    'lock_path': str(LOCK), 'lock_scope': 'whole build/test/smoke setup-to-drop/ELF-extraction window',
    'plan_sha256': PLAN_SHA, 'formal_plan_executed': False,
    'target_dir': str(TARGET), 'features_normal': [], 'source_sha256': binding['source_sha256'],
    'controller_initial_affinity': sorted(os.sched_getaffinity(0)),
    'prior_attempt': 'validation/attempt-01-format-failure/BUILD_TEST_RECEIPT.json',
    'original_formal_binaries': {str(p): sha(p) for p in sorted((REPO.parent / 'bin').glob('bench-full-engine-*')) if p.is_file()},
    'steps': [], 'smoke_runs': [],
}
env = os.environ.copy()
env.update({'CARGO_HOME': '/workspace/scratch/f24e11454917/toolchain/cargo',
            'CARGO_TARGET_DIR': str(TARGET), 'CARGO_INCREMENTAL': '0', 'CARGO_BUILD_JOBS': '2',
            'RUSTC': str(BIN / 'rustc'), 'RUSTDOC': str(BIN / 'rustdoc'), 'RUSTFLAGS': '',
            'PATH': str(BIN) + os.pathsep + env['PATH']})
env.pop('CARGO_PROFILE_RELEASE_DEBUG', None)
receipt['build_env'] = {k: env[k] for k in ('CARGO_HOME', 'CARGO_TARGET_DIR', 'CARGO_INCREMENTAL', 'CARGO_BUILD_JOBS', 'RUSTC', 'RUSTDOC', 'RUSTFLAGS')}
save()


def protected_check():
    for name, expected in binding['protected_original_files'].items():
        assert sha(REPO / name) == expected, name
    for name, expected in receipt['original_formal_binaries'].items():
        assert sha(name) == expected, name


def step(name, command, timeout=300):
    log = AUDIT / (name + '.log')
    info = {'name': name, 'command': command, 'start_utc': utc()}
    receipt['steps'].append(info)
    save()
    progress('step_start', name=name)
    started = time.monotonic()
    with log.open('wb') as out:
        result = subprocess.run(command, cwd=REPO, env=env, stdout=out, stderr=subprocess.STDOUT, timeout=timeout)
    info.update({'end_utc': utc(), 'seconds': time.monotonic()-started, 'exit': result.returncode, 'log_sha256': sha(log)})
    save()
    progress('step_end', name=name, exit=result.returncode, seconds=info['seconds'])
    if result.returncode:
        raise RuntimeError(f'{name} failed with exit {result.returncode}; see {log}')


progress('waiting_for_shared_lock', pid=os.getpid())
lock_file = LOCK.open('a+')
try:
    fcntl.flock(lock_file.fileno(), fcntl.LOCK_EX)
    stat = os.fstat(lock_file.fileno())
    receipt.update({'lock_acquired_utc': utc(), 'lock_inode': stat.st_ino, 'lock_device': stat.st_dev,
                    'status': 'running_under_shared_lock',
                    'space_before': {str(p): shutil.disk_usage(p)._asdict() for p in (REPO, Path('/tmp'))}})
    save()
    progress('shared_lock_acquired', inode=stat.st_ino)
    protected_check()
    receipt['rustc'] = subprocess.check_output([str(BIN / 'rustc'), '-Vv'], text=True, env=env)
    cargo, engine, harness = str(BIN/'cargo'), str(HERE/'engine/Cargo.toml'), str(HERE/'harness/Cargo.toml')
    step('engine-fmt', [cargo, 'fmt', '--manifest-path', engine, '--', '--check'])
    step('harness-fmt', [cargo, 'fmt', '--manifest-path', harness, '--', '--check'])
    step('engine-debug-all-features', [cargo, 'test', '--offline', '--locked', '--manifest-path', engine, '--all-features'])
    step('engine-release-retirement-contracts', [cargo, 'test', '--release', '--offline', '--locked', '--manifest-path', engine, '--all-features', '--test', 'round8_retirement'])
    step('engine-clippy', [cargo, 'clippy', '--offline', '--locked', '--manifest-path', engine, '--all-features', '--all-targets', '--', '-D', 'warnings'])
    step('harness-normal-build', [cargo, 'build', '--release', '--offline', '--locked', '--manifest-path', harness])
    binary = HERE / 'bin/bench-unlock-order-normal'
    binary.parent.mkdir(exist_ok=True)
    shutil.copyfile(TARGET/'release/bench-full-engine', binary)
    binary.chmod(0o755)
    receipt.update({'binary': str(binary), 'binary_sha256': sha(binary)})
    save()
    cases = [
        ('pair', 'hot', 1, 100, 0, 8, 'throughput', 256, 16, 'scalar'),
        ('pair', 'hot', 2, 100, 100, 8, 'latency', 256, 16, 'scalar'),
        ('pair', 'shard', 2, 100, 50, 64, 'latency', 256, 16, 'vec'),
        ('txchurn', 'uniform', 2, 100, 50, 64, 'throughput', 256, 16, 'vec'),
        ('pair', 'disjoint', 2, 100, 50, 4096, 'latency', 256, 16, 'inline'),
    ]
    for backend in ('baseline', 'retirement', 'candidate'):
        for index, case in enumerate(cases):
            args = ['native', backend, *map(str, case)]
            name = f'smoke-{backend}-{index}'
            step(name, [str(binary), *args], timeout=30)
            output = json.loads((AUDIT/(name+'.log')).read_text())
            assert output['correct'] is True
            assert output['census'] is None and output['phases'] is None
            assert output['operations'] == case[2]*case[3]
            assert output['coordinator_pin_ok'] and all(w['pin_ok'] for w in output['workers'])
            assert output['allowed_cpus'] == receipt['controller_initial_affinity']
            receipt['smoke_runs'].append({'args': args, 'correct': True, 'operations': output['operations'],
                                         'census': None, 'phases': None, 'all_pinned': True,
                                         'controller_affinity_before_spawn': sorted(os.sched_getaffinity(0)),
                                         'child_initial_affinity': output['allowed_cpus'],
                                         'child_worker_affinities': [{k: w[k] for k in ('cpu', 'pin_ok')} for w in output['workers']],
                                         'stdout_sha256': sha(AUDIT/(name+'.log'))})
            save()
    symbols = subprocess.check_output(['nm', '-S', '-C', str(binary)], text=True)
    relevant = [s for s in symbols.splitlines() if ('Native<' in s and s.endswith('::pair')) or
                ('drop_glue' in s and 'RwLockWriteGuard' in s and 'Vec<' in s) or
                'unlock_exclusive_or_upgradable_slow' in s]
    (AUDIT/'elf-symbols.txt').write_text('\n'.join(relevant)+'\n')
    for index, line in enumerate(relevant):
        match = re.match(r'([0-9a-f]+) ([0-9a-f]+) [a-zA-Z] (.*)', line)
        if match:
            address, size = int(match[1],16), int(match[2],16)
            assembly = subprocess.check_output(['objdump','-d','-C',f'--start-address={address}',f'--stop-address={address+size}',str(binary)],text=True)
            (AUDIT/f'elf-{index:02d}-{address:x}.asm').write_text(assembly)
    protected_check()
    assert sha(HERE/'PLAN.json') == PLAN_SHA
    receipt.update({'status':'passed_build_tests_and_smoke','original_inputs_unchanged':True,
                    'space_after':{str(p):shutil.disk_usage(p)._asdict() for p in (REPO,Path('/tmp'))}})
    save()
except BaseException as error:
    receipt.update({'status':'failed','error':repr(error)})
    save()
    raise
finally:
    receipt['lock_release_begin_utc'] = utc()
    fcntl.flock(lock_file.fileno(), fcntl.LOCK_UN)
    lock_file.close()
    receipt['lock_released_utc'] = utc()
    save()
    progress('shared_lock_released', status=receipt['status'])
