#!/usr/bin/env python3
"""Author build and tiny admission only; never runs the frozen diagnostic panel."""
import datetime
import difflib
import fcntl
import hashlib
import json
import os
import shutil
import socket
import subprocess
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[2]
OUT = HERE / 'validation'
OUT.mkdir(exist_ok=True)
TARGET = Path('/tmp/nazo-state-p8-retirement-9a14c82de1a3')
TOOLCHAIN = Path('/workspace/scratch/2e9d55551e95/toolchain/rustup/toolchains/1.100.0-x86_64-unknown-linux-gnu/bin')
LOCK = Path('/tmp/nazo-state-round5-timing.lock')


def utc():
    return datetime.datetime.now(datetime.timezone.utc).isoformat(timespec='microseconds')


def sha(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def progress(event, **more):
    print(json.dumps({'event': event, 'utc': utc(), **more}), flush=True)


original_binding = json.loads((HERE.parent / 'unlock-order/SOURCE_BINDING.json').read_text())
protected = {str(REPO / name): value for name, value in original_binding['protected_original_files'].items()}
for directory in ('engine/src', 'harness/src'):
    for path in (HERE.parent / 'unlock-order' / directory).glob('*.rs'):
        protected[str(path)] = sha(path)
for path in list((REPO.parent / 'bin').glob('bench-full-engine-*')) + [HERE.parent / 'unlock-order/bin/bench-unlock-order-normal']:
    protected[str(path)] = sha(path)
receipt = {
    'purpose': 'separate scheduler diagnostic build and tiny correctness admission; formal16 not run',
    'requested_utc': utc(), 'status': 'waiting_for_shared_lock', 'features': ['phases'],
    'pid': os.getpid(), 'ppid': os.getppid(), 'host': socket.gethostname(),
    'process_status': [line for line in Path('/proc/self/status').read_text().splitlines()
                       if line.split(':', 1)[0] in ('Name', 'Pid', 'PPid', 'NSpid', 'Threads', 'Cpus_allowed_list', 'Mems_allowed_list')],
    'process_visibility': 'executor PID namespace, not a host-wide process inventory',
    'controller_initial_affinity': sorted(os.sched_getaffinity(0)),
    'lock_path': str(LOCK), 'lock_scope': 'whole new-format/build/test/smoke setup-to-Drop admission window',
    'protected_original_sha256': protected, 'formal_panel_executed': False, 'steps': [], 'smokes': [],
    'prior_attempts': ['validation/attempt-00-cancelled-before-lock/', 'validation/attempt-01-json-macro-limit/'],
    'admission_driver_sha256': sha(Path(__file__)),
}
env = os.environ.copy()
env.update({'CARGO_HOME': '/workspace/scratch/f24e11454917/toolchain/cargo',
            'CARGO_TARGET_DIR': str(TARGET), 'CARGO_INCREMENTAL': '0', 'CARGO_BUILD_JOBS': '2',
            'RUSTC': str(TOOLCHAIN / 'rustc'), 'RUSTDOC': str(TOOLCHAIN / 'rustdoc'),
            'RUSTFLAGS': '', 'PATH': str(TOOLCHAIN) + os.pathsep + env['PATH']})
env.pop('CARGO_PROFILE_RELEASE_DEBUG', None)
receipt['build_env'] = {key: env[key] for key in ('CARGO_HOME', 'CARGO_TARGET_DIR', 'CARGO_INCREMENTAL', 'CARGO_BUILD_JOBS', 'RUSTC', 'RUSTDOC', 'RUSTFLAGS')}


def save():
    (OUT / 'BUILD_TEST_RECEIPT.json').write_text(json.dumps(receipt, indent=2) + '\n')


def check_protected():
    for path, expected in protected.items():
        assert sha(path) == expected, path


def step(name, command, timeout=300):
    info = {'name': name, 'command': command, 'cwd': str(REPO), 'start_utc': utc()}
    receipt['steps'].append(info)
    save()
    progress('step_start', name=name)
    began = time.monotonic()
    with (OUT / (name + '.log')).open('wb') as output:
        result = subprocess.run(command, cwd=REPO, env=env, stdout=output, stderr=subprocess.STDOUT, timeout=timeout)
    info.update({'end_utc': utc(), 'seconds': time.monotonic() - began,
                 'exit': result.returncode, 'log_sha256': sha(OUT / (name + '.log'))})
    save()
    progress('step_end', name=name, exit=result.returncode)
    assert result.returncode == 0, f'{name} failed; raw log preserved'


save()
progress('waiting_for_shared_lock')
lock = LOCK.open('a+')
try:
    fcntl.flock(lock.fileno(), fcntl.LOCK_EX)
    stat = os.fstat(lock.fileno())
    receipt.update({'status': 'running_under_shared_lock', 'lock_acquired_utc': utc(),
                    'lock_device': stat.st_dev, 'lock_inode': stat.st_ino,
                    'git_head_observed_at_admission_start': subprocess.check_output(['git', 'rev-parse', 'HEAD'], cwd=REPO, text=True).strip(),
                    'rustc': subprocess.check_output([str(TOOLCHAIN/'rustc'), '-Vv'], env=env, text=True)})
    save()
    progress('shared_lock_acquired', inode=stat.st_ino)
    check_protected()
    main, sampler = HERE/'harness/src/main.rs', HERE/'harness/src/scheduler.rs'
    receipt['preformat_source_sha256'] = {str(path.relative_to(REPO)): sha(path) for path in (main, sampler)}
    step('format-new-files', [str(TOOLCHAIN/'rustfmt'), '--edition', '2024', '--config', 'skip_children=true', str(main), str(sampler)])
    check_protected()
    cargo, manifest = str(TOOLCHAIN/'cargo'), str(HERE/'harness/Cargo.toml')
    step('harness-fmt-check', [cargo, 'fmt', '--manifest-path', manifest, '--', '--check'])
    from freeze_plan import freeze
    plan = freeze()
    receipt.update({'plan_sha256': sha(HERE/'PLAN.json'), 'source_sha256': plan['source_sha256'],
                    'plan_frozen_utc': utc(), 'formal_panel_executed': False,
                    'freeze_generator_sha256': sha(HERE/'freeze_plan.py')})
    old = (HERE.parent/'unlock-order/harness/src/main.rs').read_text()
    (HERE/'main-diagnostic.patch').write_text(''.join(difflib.unified_diff(old.splitlines(keepends=True), main.read_text().splitlines(keepends=True), fromfile='a/unlock-order/harness/src/main.rs', tofile='b/scheduler-diagnostic/harness/src/main.rs')))
    save()
    progress('plan_frozen', sha256=receipt['plan_sha256'], processes=len(plan['jobs']))
    step('sampler-tests', [cargo, 'test', '--offline', '--locked', '--manifest-path', manifest, '--features', 'phases', 'scheduler::tests'])
    step('harness-clippy', [cargo, 'clippy', '--offline', '--locked', '--manifest-path', manifest, '--features', 'phases', '--bin', 'bench-scheduler-diagnostic', '--', '-D', 'warnings'])
    step('phases-build', [cargo, 'build', '--release', '--offline', '--locked', '--manifest-path', manifest, '--features', 'phases'])
    binary = HERE/'bin/bench-scheduler-diagnostic-phases'
    binary.parent.mkdir(exist_ok=True)
    shutil.copyfile(TARGET/'release/bench-scheduler-diagnostic', binary)
    binary.chmod(0o755)
    shutil.copyfile(TARGET/'release/bench-scheduler-diagnostic.d', OUT/'build-dependencies.d')
    receipt.update({'binary': str(binary.relative_to(REPO)), 'binary_absolute': str(binary),
                    'binary_sha256': sha(binary), 'depfile_sha256': sha(OUT/'build-dependencies.d')})
    save()
    cases = [('native', backend, 'pair', 'hot', 2, 5000, 50, 64, 'throughput', 256, 16, 'vec')
             for backend in ('baseline', 'retirement', 'candidate')]
    cases += [('native', 'candidate', 'pair', 'hot', 2, 100, 50, 4096, 'throughput', 256, 16, 'inline'),
              ('native', 'baseline', 'point', 'hot', 8, 100, 100, 64, 'throughput', 256, 16, 'vec')]
    for index, case in enumerate(cases):
        name, args = f'smoke-{index:02}', list(map(str, case))
        step(name, [str(binary), *args], timeout=30)
        result = json.loads((OUT/(name+'.log')).read_text())
        assert result['correct'] and result['timing_admissible'] is False
        assert result['features'] == ['phases'] and result['census'] is None
        assert result['phases']['timing_admissible'] is False
        assert result['operations'] == case[4] * case[5]
        assert result['allowed_cpus'] == receipt['controller_initial_affinity']
        assert result['coordinator_pin_ok'] and all(w['pin_ok'] for w in result['workers'])
        for worker in result['workers']:
            scheduler, window = worker['scheduler'], worker['scheduler_phase_window']
            assert scheduler['status'] == 'ok', scheduler
            before, after = scheduler['before'], scheduler['after']
            for field in ('runtime_ns', 'runqueue_wait_ns', 'timeslices'):
                assert scheduler['delta'][field] == after['counters'][field] - before['counters'][field]
            times = [worker['start_lag_ns'], before['read_start_epoch_ns'], before['read_end_epoch_ns'],
                     window['before_cpu_read_start_epoch_ns'], window['before_cpu_read_end_epoch_ns'],
                     window['loop_start_epoch_ns'], window['loop_end_epoch_ns'],
                     window['after_cpu_read_start_epoch_ns'], window['after_cpu_read_end_epoch_ns'],
                     after['read_start_epoch_ns'], after['read_end_epoch_ns'], worker['finish_ns']]
            assert times == sorted(times)
            assert window['after_thread_cpu_ns'] - window['before_thread_cpu_ns'] == worker['cpu_ns']
        for role in ('read', 'write'):
            samples = result['phases'][role]['slowest_joint_samples']
            assert len(samples) == min(64, result['phases'][role]['samples'])
            assert all(sample['pre_ns'] + sample['callback_ns'] + sample['post_ns'] == sample['wall_ns'] for sample in samples)
        receipt['smokes'].append({'args': args, 'operations': result['operations'], 'correct': True,
                                  'all_scheduler_reads_parsed': True, 'all_timestamp_and_delta_checks_passed': True,
                                  'controller_affinity': sorted(os.sched_getaffinity(0)),
                                  'child_initial_affinity': result['allowed_cpus'], 'all_pinned': True,
                                  'raw_output_sha256': sha(OUT/(name+'.log'))})
        save()
    check_protected()
    for path, expected in receipt['source_sha256'].items():
        assert sha(REPO/path) == expected, path
    assert sha(HERE/'PLAN.json') == receipt['plan_sha256']
    receipt.update({'status': 'passed_author_admission', 'original_inputs_unchanged': True,
                    'timed_smoke_operations': sum(s['operations'] for s in receipt['smokes']),
                    'readonly_smoke_warmup_operations': sum(int(s['args'][4])*1000 for s in receipt['smokes'])})
    save()
except BaseException as error:
    receipt.update({'status': 'failed', 'error': repr(error)})
    save()
    raise
finally:
    receipt['lock_release_begin_utc'] = utc()
    fcntl.flock(lock.fileno(), fcntl.LOCK_UN)
    lock.close()
    receipt['lock_released_utc'] = utc()
    save()
    progress('shared_lock_released', status=receipt['status'])
