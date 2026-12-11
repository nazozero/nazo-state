"""Freeze a complete default service and its actual core feature union.

One shared heavy.lock covers compilation. No baseline is cleaned or overwritten.
The bounded research profile is O3, LTO off, debug=0, CGU=128 for every package.
It is explicitly distinct from the repository's default ThinLTO release profile.
"""
import argparse
import fcntl
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import time


def sha(path):
    with Path(path).open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--repo', type=Path, required=True)
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--target', type=Path, required=True)
    parser.add_argument('--lock', type=Path, required=True)
    parser.add_argument('--actual-time', required=True,
                        help='UTC clock-tool observation; execution wall clock is recorded separately')
    parser.add_argument('--tests', action='store_true')
    parser.add_argument('--run-test-filter', action='append', default=[])
    parser.add_argument('--core-only', action='store_true')
    parser.add_argument('--pretest-manifest', type=Path)
    parser.add_argument('--pretest-filter', action='append', default=[])
    parser.add_argument('--freeze-deps', action='store_true',
                        help='copy the complete actual rlib/proc-macro closure for shared baseline reuse')
    parser.add_argument('--driver', type=Path,
                        help='compile normal and allocation-counting Native drivers under this lock')
    parser.add_argument('--wire-driver', type=Path,
                        help='compile the standalone Rust TCP client with O3/off/0/128 under this lock')
    args = parser.parse_args()
    repo, out = args.repo.resolve(), args.out.resolve()
    args.lock.parent.mkdir(parents=True, exist_ok=True)
    lock = args.lock.open('a')
    try:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except BlockingIOError:
        print(json.dumps({'state': 'busy', 'lock': str(args.lock)}), flush=True)
        raise SystemExit(75)
    out.mkdir(parents=True, exist_ok=False)
    def git(*items):
        return subprocess.check_output(['git', '-C', str(repo), *items])
    paths = git('ls-files', '-z', 'src', 'crates', 'Cargo.toml', 'Cargo.lock').decode().split('\0')
    sources = {p: sha(repo / p) for p in paths if p and (repo / p).is_file()}
    # Include new production/tests files, which are not yet in the Git index.
    for root in ('src', 'crates'):
        for path in (repo / root).rglob('*.rs'):
            sources[str(path.relative_to(repo))] = sha(path)
    env = os.environ.copy()
    for key in list(env):
        if key.startswith('CARGO_PROFILE_') or key in ('RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS',
                                                      'RUSTC_WRAPPER', 'RUSTC_WORKSPACE_WRAPPER'):
            env.pop(key)
    env.update(CARGO_BUILD_JOBS='2', CARGO_INCREMENTAL='0', CARGO_TARGET_DIR=str(args.target.resolve()))
    if args.tests:
        env.update(CARGO_PROFILE_DEV_DEBUG='0', CARGO_PROFILE_TEST_DEBUG='0')
        command = [env.get('CARGO', 'cargo'), 'test', '--offline', '--locked', '-p', 'nazo-state',
                   '--lib', '--all-features', '--no-run', '--message-format=json-render-diagnostics']
    else:
        env.update(CARGO_PROFILE_RELEASE_OPT_LEVEL='3', CARGO_PROFILE_RELEASE_LTO='off',
                   CARGO_PROFILE_RELEASE_DEBUG='0', CARGO_PROFILE_RELEASE_CODEGEN_UNITS='128')
        command = [env.get('CARGO', 'cargo'), 'build', '--offline', '--locked', '--release',
                   '--message-format=json-render-diagnostics']
        command += (['-p', 'nazo-state', '--lib', '--no-default-features', '--features',
                     'fixed-clock,key-watch,json,search,vector,timeseries,probabilistic']
                    if args.core_only else ['-p', 'nazo-state-server', '--bin', 'nazo-state-server'])
    manifest = {'head': git('rev-parse', 'HEAD').decode().strip(),
                'head_tree': git('rev-parse', 'HEAD^{tree}').decode().strip(),
                'source_sha256': sources, 'source_diff_sha256': hashlib.sha256(git('diff', 'HEAD')).hexdigest(),
                'clock_tool_observation': args.actual_time, 'execution_wall_time_start': time.time(),
                'boot_id': Path('/proc/sys/kernel/random/boot_id').read_text().strip(),
                'affinity': sorted(os.sched_getaffinity(0)), 'repo': str(repo),
                'rustc': subprocess.check_output([env.get('RUSTC', 'rustc'), '-Vv'], env=env, text=True),
                'command': command, 'environment': {k: v for k, v in env.items()
                    if k.startswith('CARGO_PROFILE_') or k in ('CARGO_BUILD_JOBS', 'CARGO_INCREMENTAL', 'CARGO_TARGET_DIR')},
                'complete': False}
    def save():
        (out / 'manifest.json').write_text(json.dumps(manifest, indent=2) + '\n')
    save()
    if args.pretest_manifest:
        tests = json.loads(args.pretest_manifest.read_text())
        binary = Path(tests['core-tests']['path'])
        if not tests['complete'] or sha(binary) != tests['core-tests']['sha256']:
            raise ValueError('pretest executable differs from the frozen build')
        manifest['pretests'] = {'manifest': str(args.pretest_manifest.resolve()),
                               'manifest_sha256': sha(args.pretest_manifest),
                               'source_head': tests['head'], 'source_tree': tests['head_tree'],
                               'executable_sha256': sha(binary), 'runs': []}
        for index, selected in enumerate(args.pretest_filter):
            test_command = [str(binary), selected, '--nocapture', '--test-threads=1']
            tick = time.monotonic()
            with (out / f'pretest-{index}.log').open('w') as log:
                tested = subprocess.run(test_command, stdout=log, stderr=log, timeout=180)
            manifest['pretests']['runs'].append({'filter': selected, 'command': test_command,
                'exit_code': tested.returncode, 'seconds': time.monotonic() - tick})
            save()
            if tested.returncode:
                print(json.dumps({'state': 'pretest-failed', 'filter': selected, 'out': str(out)}), flush=True)
                raise SystemExit(tested.returncode)
        print(json.dumps({'state': 'pretests-complete', 'out': str(out)}), flush=True)
    print(json.dumps({'state': 'building', 'out': str(out), 'command': command}), flush=True)
    started = time.monotonic()
    with (out / 'build.jsonl').open('w') as stdout, (out / 'build.log').open('w') as stderr:
        result = subprocess.run(command, cwd=repo, env=env, stdout=stdout, stderr=stderr)
    manifest.update(exit_code=result.returncode, elapsed_seconds=time.monotonic()-started)
    artifacts = []
    all_artifacts = []
    for line in (out / 'build.jsonl').read_text().splitlines():
        try:
            item = json.loads(line)
        except ValueError:
            continue
        if item.get('reason') == 'compiler-artifact':
            all_artifacts.append(item)
            if item['target']['name'] in ('nazo_state', 'nazo_state_server', 'nazo-state-server'):
                artifacts.append(item)
    manifest['artifacts'] = artifacts
    frozen = out / 'deps'
    if not args.tests:
        frozen.mkdir()
        files = sorted({path for item in all_artifacts for path in item['filenames']
                        if path.endswith(('.rlib', '.so'))}) if args.freeze_deps else []
        manifest['frozen_dependencies'] = {}
        for path in files:
            destination = frozen / Path(path).name
            shutil.copy2(path, destination)
            manifest['frozen_dependencies'][destination.name] = sha(destination)
        manifest['dependency_directory'] = str(frozen) if args.freeze_deps else None
    for item in artifacts:
        if item.get('executable'):
            name = 'core-tests' if args.tests else 'server'
            shutil.copy2(item['executable'], out / name)
            manifest[name] = {'path': str(out / name), 'sha256': sha(out / name)}
        if item['target']['name'] == 'nazo_state':
            for path in item['filenames']:
                if path.endswith('.rlib'):
                    destination = frozen / Path(path).name
                    if not destination.exists():
                        shutil.copy2(path, destination)
                    manifest['core_rlib'] = {'path': str(destination), 'sha256': sha(destination),
                                             'origin': path, 'features': item['features']}
        if item['target']['name'] == 'nazo_state_server' and args.freeze_deps:
            for path in item['filenames']:
                if path.endswith('.rlib'):
                    destination = frozen / Path(path).name
                    manifest['service_rlib'] = {'path': str(destination), 'sha256': sha(destination),
                                                'features': item['features']}
    if result.returncode == 0 and args.driver:
        if args.tests or 'core_rlib' not in manifest:
            raise ValueError('Native drivers require a release core library build')
        manifest['driver_source_sha256'] = sha(args.driver)
        manifest['drivers'] = {}
        directories = ([str(frozen)] if args.freeze_deps else
                       sorted({str(Path(path).parent) for item in all_artifacts for path in item['filenames']}))
        for name, cfg in [('native-probe', []), ('native-alloc-probe', ['--cfg', 'allocation_probe'])]:
            driver_command = [env.get('RUSTC', 'rustc'), '--edition=2024', '-C', 'opt-level=3',
                              '-C', 'lto=off', '-C', 'debuginfo=0', '-C', 'codegen-units=128',
                              '--check-cfg', 'cfg(allocation_probe)', *cfg]
            for directory in directories:
                driver_command += ['-L', 'dependency=' + directory]
            driver_command += ['--extern', 'nazo_state=' + manifest['core_rlib']['path'],
                               str(args.driver.resolve()), '-o', str(out / name)]
            with (out / (name + '.log')).open('w') as log:
                driver_result = subprocess.run(driver_command, env=env, stdout=log, stderr=log)
            manifest['drivers'][name] = {'path': str(out / name), 'command': driver_command,
                                        'exit_code': driver_result.returncode,
                                        'sha256': sha(out / name) if driver_result.returncode == 0 else None}
            save()
            if driver_result.returncode:
                print(json.dumps({'state': 'driver-failed', 'out': str(out), 'driver': name}), flush=True)
                raise SystemExit(driver_result.returncode)
    if result.returncode == 0 and args.tests:
        manifest['test_runs'] = []
        for index, selected in enumerate(args.run_test_filter):
            test_command = [manifest['core-tests']['path'], selected, '--nocapture', '--test-threads=1']
            tick = time.monotonic()
            with (out / f'test-{index}.log').open('w') as log:
                tested = subprocess.run(test_command, stdout=log, stderr=log, timeout=180)
            manifest['test_runs'].append({'filter': selected, 'command': test_command,
                'exit_code': tested.returncode, 'seconds': time.monotonic() - tick})
            save()
            if tested.returncode:
                print(json.dumps({'state': 'test-failed', 'out': str(out), 'filter': selected}), flush=True)
                raise SystemExit(tested.returncode)
    if result.returncode == 0 and args.wire_driver:
        wire_source_sha = sha(args.wire_driver)
        wire_command = [env.get('RUSTC', 'rustc'), '--edition=2024', '-C', 'opt-level=3',
                        '-C', 'lto=off', '-C', 'debuginfo=0', '-C', 'codegen-units=128',
                        str(args.wire_driver.resolve()), '-o', str(out / 'wire-probe')]
        with (out / 'wire-probe.log').open('w') as log:
            wired = subprocess.run(wire_command, env=env, stdout=log, stderr=log)
        manifest['wire_driver'] = {'command': wire_command, 'exit_code': wired.returncode,
            'source_sha256': wire_source_sha, 'source_unchanged': sha(args.wire_driver) == wire_source_sha,
            'path': str(out / 'wire-probe'), 'sha256': sha(out / 'wire-probe') if wired.returncode == 0 else None}
        save()
        if wired.returncode or not manifest['wire_driver']['source_unchanged']:
            raise SystemExit(wired.returncode or 1)
    manifest['sources_unchanged'] = all((repo / p).is_file() and sha(repo / p) == value
                                       for p, value in sources.items())
    manifest['complete'] = result.returncode == 0 and manifest['sources_unchanged']
    save()
    print(json.dumps({'state': 'complete' if manifest['complete'] else 'failed',
                      'out': str(out), 'exit_code': result.returncode,
                      'seconds': manifest['elapsed_seconds']}), flush=True)
    if not manifest['complete']:
        raise SystemExit(result.returncode or 1)


if __name__ == '__main__':
    main()
