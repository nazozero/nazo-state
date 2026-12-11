#!/usr/bin/env python3
"""Retain one native-release test ELF, one precise negative ELF, and all outcomes."""
import argparse
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import re
import shlex
import shutil
import signal
import subprocess

BASE = '7b434a55b2d6718453ed5857234efed7c9eda8cb'
WORK = 'crates/nazo-state-server/src/script/work.rs'
SHUTDOWN = 'crates/nazo-state-server/src/shutdown.rs'
RESOURCE = 'crates/nazo-state-server/src/script/work/resource_tests.rs'
MARKER = 'D_LUA_STOPPED_COLD_START_FENCE: a stopped runtime accepted its first dispatch'
STOP_EXACT = 'script::work::resource_tests::stopped_lifecycle_rejects_first_dispatch_without_starting_a_worker'
RECOVERY_EXACT = 'script::work::resource_tests::failed_shutdown_save_restores_admission_for_the_first_lua_dispatch'
EXACTS = [
    'script::work::resource_tests::default_and_empty_script_administration_leave_owner_resources_uninitialized',
    'script::work::resource_tests::registering_an_unused_source_starts_nothing_and_drop_releases_its_only_lease',
    'script::work::resource_tests::cold_start_failure_returns_resources_then_same_registration_retries_once',
    'script::library::resource_tests::untouched_catalog_observation_and_reset_do_not_create_config_or_random',
    'script::library::resource_tests::existing_config_callbacks_observe_reset_without_replacing_config_or_random',
    'script::library::resource_tests::eval_function_and_flush_share_one_random_sequence_per_runtime',
    STOP_EXACT,
    RECOVERY_EXACT,
    'script::work::tests::panicking_worker_disconnects_before_releasing_its_claim',
    'script::work::tests::failed_claimed_dispatch_releases_waiters_and_permits_without_fake_completions',
    'script::work::tests::failed_dispatch_keeps_reactor_connections_alive',
]
FEATURES = ['cluster', 'default', 'json', 'lua', 'probabilistic', 'replication', 'search', 'sentinel', 'timeseries', 'vector']
RUNTIME = {
    'nazo_state': ['fixed-clock', 'json', 'key-watch', 'persistence', 'probabilistic', 'replication', 'search', 'timeseries', 'vector'],
    'omnilua': ['coroutine', 'debug'],
    'lua_stdlib': ['coroutine', 'debug'],
    'nazo_lua_libraries': [],
}
PROFILE = {'CARGO_INCREMENTAL': '0', 'CARGO_BUILD_JOBS': '2'}
CHECK = ('        if self.stopped() {\n'
         '            return Err(io::ErrorKind::NotConnected.into());\n'
         '        }\n')
HELPER = ('    #[cfg(feature = "lua")]\n'
          '    pub(crate) fn with_start<R>(&self, start: impl FnOnce() -> io::Result<R>) -> io::Result<R> {\n'
          '        let _active = self.active.lock().unwrap();\n' + CHECK +
          '        start()\n'
          '    }\n')
OBSERVATION = {
    'actual_step_claimed': True, 'shutdown_stopped_before_dispatch': True,
    'closed_record_before_dispatch': True, 'dispatch_rejected': True,
    'spawn_attempts': 0, 'lua_views_entered': 0, 'lua_views_exited': 0,
    'shutdown_views_entered': 1, 'shutdown_views_exited': 1,
    'socket_eof': True, 'permit_returned': True, 'busy_released': True,
    'sender_uninitialized': True, 'completion_empty': True,
    'source_dropped': 1, 'waiters_released': True,
}
RECOVERY_OBSERVATION = {
    'config_accepted': True, 'failure_reply_verified': True,
    'save_target_remained_directory': True, 'temporary_file_removed': True,
    'shutdown_stopped': False, 'shutdown_views_entered': 1, 'shutdown_views_exited': 1,
    'lua_views_entered': 1, 'lua_views_exited': 1, 'spawn_attempts': 1,
    'lua_reply_verified': True, 'socket_eof': True, 'permit_returned': True,
    'busy_released': True, 'source_dropped': 1, 'waiters_released': True,
}


def digest(path):
    h = hashlib.sha256()
    with Path(path).open('rb') as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b''):
            h.update(chunk)
    return h.hexdigest()


def save(path, value):
    path.write_text(json.dumps(value, indent=2, sort_keys=True) + '\n')


def parse_cargo_output(lines):
    """Strict maintained-owner rule, streamed without retaining all diagnostics."""
    artifacts, finished = [], []
    counts = {'JSON_messages': 0, 'prefixed_build_script_lines': 0, 'blank_lines': 0}
    last = None
    for number, line in enumerate(lines, 1):
        line = line.rstrip('\r\n')
        if line.lstrip().startswith('{'):
            row = json.loads(line)
            if not isinstance(row, dict) or not isinstance(row.get('reason'), str):
                raise ValueError(f'invalid Cargo message at line {number}')
            counts['JSON_messages'] += 1
            last = row
            if row['reason'] == 'compiler-artifact':
                artifacts.append(row)
            elif row['reason'] == 'build-finished':
                finished.append(row)
        elif re.fullmatch(r'\[[A-Za-z0-9_-]+ v?[0-9][^\]\r\n]*\](?: .*)?', line):
            counts['prefixed_build_script_lines'] += 1
        elif not line.strip():
            counts['blank_lines'] += 1
        else:
            raise ValueError(f'unrecognized non-JSON Cargo stdout at line {number}')
    if len(finished) != 1 or finished[0].get('success') is not True or last is not finished[0]:
        raise ValueError('Cargo output lacks one successful terminal build-finished message')
    return artifacts, dict(counts, build_finished=finished[0])


def codegen(words):
    flags, features = {}, []
    for index, word in enumerate(words):
        if word in ('-C', '--cfg') and index + 1 == len(words):
            raise ValueError('truncated rustc argument')
        value = words[index + 1] if word == '-C' else word[2:] if word.startswith('-C') else None
        if value is not None:
            key, _, setting = value.partition('=')
            if key in flags:
                raise ValueError('ambiguous duplicate rustc codegen argument: ' + key)
            flags[key] = setting
        if word == '--cfg' and words[index + 1].startswith('feature="'):
            features.append(words[index + 1][9:-1])
    return flags, sorted(features)


def validate_profile(profile):
    if (str(profile['opt_level']) != '3' or profile['debuginfo'] != 1
            or profile['debug_assertions'] or profile['overflow_checks']):
        raise ValueError('actual native release profile differs')


def validate_codegen(words):
    flags, features = codegen(words)
    expected = {'opt-level': '3', 'lto': 'thin', 'codegen-units': '1', 'debuginfo': '1'}
    if features != FEATURES or any(flags.get(k) != value for k, value in expected.items()):
        raise ValueError('actual native release rustc flags/features differ')
    return {'flags': flags, 'features': features}


def validate_exact(stdout, exact, outcome='ok'):
    named = re.findall(r'^test (.+?) \.\.\. (ok|FAILED|ignored)\s*$', stdout, re.MULTILINE)
    running = re.findall(r'^running (\d+) tests?\s*$', stdout, re.MULTILINE)
    summaries = re.findall(r'^test result: (.*)$', stdout, re.MULTILINE)
    prefix = ('ok. 1 passed; 0 failed; 0 ignored;' if outcome == 'ok'
              else 'FAILED. 0 passed; 1 failed; 0 ignored;')
    if (named != [(exact, outcome)] or running != ['1'] or len(summaries) != 1
            or not summaries[0].startswith(prefix)):
        raise ValueError('one requested named exact did not have the required outcome')


def resource_observation(stdout, prefix, expected):
    lines = re.findall(r'^' + re.escape(prefix) + r' (.+)$', stdout, re.MULTILINE)
    if len(lines) != 1:
        raise ValueError('resource observation missing or duplicated: ' + prefix)
    observed = json.loads(lines[0])
    if observed != expected or any(type(observed[k]) is not type(v) for k, v in expected.items()):
        raise ValueError('actual resources or source namespaces differ: ' + prefix)
    return observed


def validate_observation(stdout):
    return resource_observation(stdout, 'on-demand-stopped-observation', OBSERVATION)


def validate_recovery(stdout):
    return resource_observation(stdout, 'on-demand-shutdown-failure-observation', RECOVERY_OBSERVATION)


def marker_lines(source):
    if source.count(MARKER) != 1:
        raise ValueError('the unique stopped-fence assertion marker changed')
    marker = source.index(MARKER)
    start = source.rfind('    assert!(\n', 0, marker)
    end = source.index('\n    );', marker) + 1
    if start < 0 or 'dispatched.is_err(),' not in source[start:end]:
        raise ValueError('marker is not the dispatch rejection assertion')
    return list(range(source.count('\n', 0, start) + 1, source.count('\n', 0, end) + 2))


def validate_negative(stdout, stderr, exit_code, timed_out, lines):
    if timed_out or exit_code != 101:
        raise ValueError('timeout, signal, build failure or another exit is not the expected negative')
    validate_exact(stdout, STOP_EXACT, 'FAILED')
    transcript = stdout + '\n' + stderr
    if transcript.count(MARKER) != 1 or 'on-demand-stopped-observation ' in transcript:
        raise ValueError('the negative did not fail at the unique stopped-fence marker')
    panics = re.findall(r"thread '([^']+)'(?: \(\d+\))? panicked at ([^\n]+):(\d+):(\d+):", transcript)
    if (len(panics) != 1 or panics[0][0] != STOP_EXACT
            or not panics[0][1].replace('\\', '/').endswith(RESOURCE)
            or int(panics[0][2]) not in lines):
        raise ValueError('the exact marker panic has an unexpected test, source or assertion location')
    return {'expected_failure': True, 'marker': MARKER, 'panic': panics[0]}


def without_stopped_check(source):
    if source.count(HELPER) != 1:
        raise ValueError('the exact production cold helper changed')
    negative = source.replace(HELPER, HELPER.replace(CHECK, ''), 1)
    if len(source) - len(negative) != len(CHECK):
        raise ValueError('negative control changed more than the terminal permission check')
    return negative


def source_boundary(work, shutdown):
    without_stopped_check(shutdown)
    start = work.index('    fn sender_for(')
    end = work.index('    pub(crate) fn dispatch(', start)
    body = work[start:end]
    hot = '        if let Some(sender) = self.sender.get() {\n            return Ok(sender);\n        }'
    if (body.count('shared.shutdown.with_start(|| {') != 1 or hot not in body
            or body.index(hot) > body.index('shared.shutdown.with_start(|| {')):
        raise ValueError('the cold helper no longer follows the unchanged initialized-sender return')
    finish = shutdown[shutdown.index('    fn finish('):shutdown.index('\npub(crate) fn bind')]
    if (finish.count('let mut active = self.active.lock().unwrap();') != 1
            or finish.count('self.stopped.store(true, Ordering::Release);') != 1
            or finish.index('let mut active = self.active.lock().unwrap();') > finish.index('self.stopped.store(true, Ordering::Release);')
            or 'drop(active)' in finish):
        raise ValueError('the existing terminal publication mutex boundary changed')
    return {'negative_scope': 'Only the STOPPED rejection is removed; active mutex and with_start call remain.',
            'concurrent_scope': 'Shared-mutex source proof only; this exact does not dynamically exercise overlapping check/spawn order.'}


def run(args):
    source, out, target = args.repository.resolve(), args.output.resolve(), args.target.resolve()
    if (out.is_relative_to(source) or target.is_relative_to(source) or out.exists() or target.exists()
            or out.is_relative_to(target) or target.is_relative_to(out)):
        raise ValueError('fresh evidence and target directories must be disjoint and outside the checkout')
    out.mkdir(parents=True)
    environment = os.environ.copy()
    overrides = [key for key, value in environment.items() if value and
        (key in ('RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS', 'RUSTC_WRAPPER', 'RUSTC_WORKSPACE_WRAPPER', 'CARGO_BUILD_RUSTFLAGS')
         or key.startswith(('CARGO_PROFILE_RELEASE_', 'CARGO_PROFILE_TEST_'))
         or (key.startswith('CARGO_TARGET_') and key.endswith('_RUSTFLAGS')))]
    environment.update(PROFILE, CARGO_TARGET_DIR=str(target), CARGO_TERM_COLOR='never')
    receipt = {'schema': 'pr158.on-demand-resource-correctness.v1', 'status': 'running',
        'baseline': BASE, 'candidate': args.candidate, 'exacts': EXACTS,
        'scope': 'Eight resource/semantic exacts and three inherited worker exacts; one STOPPED negative; no performance claims.',
        'native_release': {'opt_level': '3', 'lto': 'thin', 'debuginfo': 1, 'codegen_units': 1},
        'profile_environment': PROFILE, 'commands': [], 'positive_results': [], 'negative_result': None}
    original = None

    def command(name, argv, timeout=120, check=True):
        row = {'name': name, 'argv': [str(x) for x in argv], 'started': datetime.now(timezone.utc).isoformat(),
               'stdout': name + '.stdout', 'stderr': name + '.stderr'}
        receipt['commands'].append(row)
        try:
            with (out / row['stdout']).open('wb') as stdout, (out / row['stderr']).open('wb') as stderr:
                process = subprocess.Popen(row['argv'], cwd=source, env=environment,
                    stdout=stdout, stderr=stderr, start_new_session=True)
                try:
                    row['exit_code'] = process.wait(timeout=timeout)
                    row['timed_out'] = False
                except subprocess.TimeoutExpired:
                    row['timed_out'] = True
                finally:
                    if process.poll() is None:
                        os.killpg(process.pid, signal.SIGTERM)
                        try:
                            process.wait(timeout=5)
                        except subprocess.TimeoutExpired:
                            os.killpg(process.pid, signal.SIGKILL)
                            process.wait(timeout=5)
                    row['exit_code'] = process.returncode
        finally:
            row['finished'] = datetime.now(timezone.utc).isoformat()
            for suffix in ('stdout', 'stderr'):
                path = out / row[suffix]
                if path.exists():
                    row[suffix + '_sha256'] = digest(path)
            save(out / 'receipt.json', receipt)
        if check and (row['exit_code'] or row.get('timed_out')):
            raise RuntimeError('command failed: ' + name)
        return row

    def output(row, stream='stdout'):
        path = out / row[stream]
        if path.stat().st_size > 16 * 1024 * 1024:
            raise ValueError('unexpected oversized non-build control output: ' + row['name'])
        return path.read_text()

    def snapshot(paths):
        return {name: {'bytes': (source / name).stat().st_size, 'sha256': digest(source / name)} for name in paths}

    def build(name):
        row = command(name + '-build', ['cargo', 'test', '-p', 'nazo-state-server', '--lib', '--release',
            '--locked', '--no-run', '--message-format=json', '-vv'], timeout=args.build_timeout)
        with (out / row['stdout']).open() as stream:
            artifacts, parser = parse_cargo_output(stream)
        save(out / (name + '-cargo-artifacts.json'), artifacts)
        found = [a for a in artifacts if a['target']['name'] == 'nazo_state_server'
            and a['target']['kind'] == ['lib'] and a['profile']['test'] and a.get('executable')]
        if len(found) != 1 or sorted(found[0]['features']) != FEATURES:
            raise ValueError('actual unit-test artifact/features differ')
        artifact = found[0]
        validate_profile(artifact['profile'])
        libraries = {}
        for package, features in RUNTIME.items():
            found = [a for a in artifacts if a['target']['name'] == package and a['target']['kind'] == ['lib']]
            if len(found) != 1 or sorted(found[0]['features']) != features:
                raise ValueError('actual runtime dependency/features differ: ' + package)
            library = found[0]
            validate_profile(library['profile'])
            paths = [Path(x) for x in library['filenames'] if x.endswith('.rlib')]
            if len(paths) != 1:
                raise ValueError('one actual runtime rlib is required: ' + package)
            paths[0].resolve().relative_to(target)
            libraries[package] = {'package_id': library['package_id'], 'features': library['features'],
                'profile': library['profile'], 'path': str(paths[0]), 'bytes': paths[0].stat().st_size,
                'sha256': digest(paths[0])}
        compiler = []
        with (out / row['stderr']).open() as stream:
            for line in stream:
                if 'Running `' in line and '--crate-name nazo_state_server ' in line:
                    words = shlex.split(line.split('Running `', 1)[1].rsplit('`', 1)[0])
                    if '--test' in words:
                        compiler.append(words)
        if len(compiler) != 1:
            raise ValueError('the actual unit-test rustc invocation is missing or ambiguous')
        actual_codegen = validate_codegen(compiler[0])
        save(out / (name + '-rustc-command.json'), compiler[0])
        binary = Path(artifact['executable'])
        binary.resolve().relative_to(target)
        with binary.open('rb') as stream:
            if stream.read(4) != b'\x7fELF':
                raise ValueError('the actual test executable is not a Linux ELF')
        retained = out / (name + '.elf')
        shutil.copy2(binary, retained)
        if digest(binary) != digest(retained):
            raise ValueError('retained test ELF differs')
        listed = output(command(name + '-list', [str(retained), '--list']))
        names = [line[:-6] for line in listed.splitlines() if line.endswith(': test')]
        if any(names.count(exact) != 1 for exact in EXACTS):
            raise ValueError('a required exact is absent or duplicated in the actual ELF')
        return {'path': retained.name, 'bytes': retained.stat().st_size, 'sha256': digest(retained),
            'artifact': artifact, 'actual_codegen': actual_codegen, 'runtime_libraries': libraries,
            'cargo_parser': parser, 'listed_tests': len(names)}

    def execute(name, identity, exact):
        binary = out / identity['path']
        if digest(binary) != identity['sha256']:
            raise ValueError('retained executable identity changed before execution')
        row = command(name, [str(binary), exact, '--exact', '--test-threads=1', '--show-output'], check=False)
        if digest(binary) != identity['sha256']:
            raise ValueError('retained executable identity changed during execution')
        return row

    def interrupted(signum, _frame):
        raise InterruptedError('received signal ' + str(signum))

    handlers = {sig: signal.signal(sig, interrupted) for sig in (signal.SIGINT, signal.SIGTERM)}
    try:
        if overrides:
            raise ValueError('native profile must not be externally overridden: ' + ', '.join(sorted(overrides)))
        receipt['source_sha'] = output(command('source-sha', ['git', 'rev-parse', 'HEAD'])).strip()
        if not re.fullmatch('[0-9a-f]{40}', args.candidate) or receipt['source_sha'] != args.candidate:
            raise ValueError('the checked-out immutable candidate differs')
        receipt['source_tree'] = output(command('source-tree', ['git', 'rev-parse', 'HEAD^{tree}'])).strip()
        if output(command('source-clean', ['git', 'status', '--porcelain'])).strip():
            raise ValueError('the initial candidate checkout is not clean')
        command('source-manifest-before', ['python3', 'tools/source_manifest.py', 'check'])
        receipt['rustc'] = output(command('rustc-version', ['rustc', '-vV']))
        receipt['cargo'] = output(command('cargo-version', ['cargo', '-V']))
        if 'release: 1.100.0\n' not in receipt['rustc'] or not receipt['cargo'].startswith('cargo 1.100.0 '):
            raise ValueError('the exact Rust/Cargo 1.100.0 toolchain is required')
        tracked = output(command('source-files', ['git', 'ls-files', '-z'])).split('\0')
        inputs = sorted(name for name in tracked if name.startswith(('src/', 'crates/', '.cargo/'))
                        or name in ('Cargo.toml', 'Cargo.lock'))
        baseline = snapshot(inputs)
        save(out / 'source-inputs.json', baseline)
        original = (source / SHUTDOWN).read_bytes()
        negative = without_stopped_check(original.decode()).encode()
        receipt['source_boundary'] = source_boundary((source / WORK).read_text(), original.decode())
        lines = marker_lines((source / RESOURCE).read_text())
        receipt['negative_assertion_lines'] = lines
        normal = receipt['normal_binary'] = build('normal')
        receipt['source_inputs_match_after_normal_build'] = snapshot(inputs) == baseline
        if not receipt['source_inputs_match_after_normal_build']:
            raise ValueError('normal build modified a tracked source input')
        try:
            (source / SHUTDOWN).write_bytes(negative)
            changed = snapshot(inputs)
            if [name for name in inputs if changed[name] != baseline[name]] != [SHUTDOWN]:
                raise ValueError('negative input tree differs outside the sole declared production change')
            differences = output(command('negative-diff-names', ['git', 'diff', '--name-only'])).splitlines()
            if differences != [SHUTDOWN]:
                raise ValueError('negative Git diff includes an undeclared path')
            command('negative-diff', ['git', 'diff', '--', SHUTDOWN])
            receipt['negative_source'] = {'path': SHUTDOWN, 'normal': baseline[SHUTDOWN], 'negative': changed[SHUTDOWN]}
            mutated = receipt['negative_binary'] = build('without-stopped-check')
            if mutated['sha256'] == normal['sha256'] or mutated['runtime_libraries'] != normal['runtime_libraries']:
                raise ValueError('negative ELF identity or unchanged runtime library identities differ')
            if snapshot(inputs) != changed:
                raise ValueError('negative build modified another tracked source input')
            row = execute('negative-exact', mutated, STOP_EXACT)
            receipt['negative_result'] = dict(validate_negative(output(row), output(row, 'stderr'),
                row['exit_code'], row.get('timed_out', False), lines), command=row['name'])
        except Exception as error:
            receipt['negative_result'] = {'expected_failure': False, 'error': repr(error)}
        finally:
            (source / SHUTDOWN).write_bytes(original)
            receipt['restored_inputs_match'] = snapshot(inputs) == baseline
            save(out / 'receipt.json', receipt)
        if not receipt['restored_inputs_match']:
            raise ValueError('source restoration did not reproduce every original input hash')
        command('source-manifest-restored', ['python3', 'tools/source_manifest.py', 'check'])
        if output(command('source-clean-restored', ['git', 'status', '--porcelain'])).strip():
            raise ValueError('restored checkout differs from the immutable candidate')
        for index, exact in enumerate(EXACTS):
            outcome = {'exact': exact, 'passed': False}
            receipt['positive_results'].append(outcome)
            try:
                row = execute('positive-' + str(index), normal, exact)
                outcome['command'] = row['name']
                if row['exit_code'] or row.get('timed_out'):
                    raise ValueError('normal exact returned nonzero or timed out')
                stdout = output(row)
                validate_exact(stdout, exact)
                if exact == STOP_EXACT:
                    outcome['actual_observation'] = validate_observation(stdout)
                elif exact == RECOVERY_EXACT:
                    outcome['actual_observation'] = validate_recovery(stdout)
                outcome['passed'] = True
            except Exception as error:
                outcome['error'] = repr(error)
            save(out / 'receipt.json', receipt)
        command('source-manifest-after', ['python3', 'tools/source_manifest.py', 'check'])
        receipt['final_inputs_match'] = snapshot(inputs) == baseline
        complete = (receipt['final_inputs_match'] and receipt['negative_result']['expected_failure']
            and len(receipt['positive_results']) == len(EXACTS) and all(x['passed'] for x in receipt['positive_results']))
        receipt['status'] = 'complete' if complete else 'failed'
    except Exception as error:
        receipt.update(status='failed', error=repr(error))
    finally:
        if original is not None:
            (source / SHUTDOWN).write_bytes(original)
            receipt['shutdown_source_restored'] = digest(source / SHUTDOWN) == hashlib.sha256(original).hexdigest()
        for sig, handler in handlers.items():
            signal.signal(sig, handler)
        save(out / 'receipt.json', receipt)
        save(out / 'evidence-sha256.json', {str(p.relative_to(out)): {'bytes': p.stat().st_size, 'sha256': digest(p)}
            for p in sorted(out.rglob('*')) if p.is_file() and p.name != 'evidence-sha256.json'})
    print(json.dumps({'status': receipt['status'], 'source_sha': receipt.get('source_sha'),
        'passed_exacts': sum(x['passed'] for x in receipt['positive_results']),
        'negative_expected_failure': (receipt['negative_result'] or {}).get('expected_failure'),
        'error': receipt.get('error')}))
    return 0 if receipt['status'] == 'complete' else 1


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--repository', type=Path, required=True)
    p.add_argument('--candidate', required=True)
    p.add_argument('--output', type=Path, required=True)
    p.add_argument('--target', type=Path, required=True)
    p.add_argument('--build-timeout', type=int, default=2400)
    return run(p.parse_args())


if __name__ == '__main__':
    raise SystemExit(main())
