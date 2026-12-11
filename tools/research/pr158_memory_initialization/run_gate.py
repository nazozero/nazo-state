#!/usr/bin/env python3
"""Execute the same native publication oracle against immutable source arms."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import shlex
import signal
import subprocess
import time

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
PREFIX = 'memory_controls::initialization_tests::'
COUNTEREXAMPLE = PREFIX+'initialization_cannot_restore_stale_policy_after_configuration'
TESTS = [
    COUNTEREXAMPLE,
    PREFIX+'failed_initialization_can_retry_real_native_configuration',
    PREFIX+'failed_configuration_preserves_native_policy_options_and_limit',
    PREFIX+'completed_initialization_does_not_acquire_options_or_reconfigure',
    PREFIX+'configuration_before_first_initialization_keeps_its_policy',
    'embedded::memory_tests::logical_access_and_reclamation_are_safe_inside_scripts_and_exec',
    'embedded::memory_tests::memory_expiration_and_ttl_reads_preserve_frequency',
    'embedded::memory_tests::ordinary_expiration_reads_preserve_frequency_in_memory_write_and_sync',
]


def sha(path):
    with Path(path).open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def git(*args):
    return subprocess.check_output(['git', '-C', str(ROOT), *args], text=True).strip()


def execute(argv, cwd, env, output, label, *, expected_exit=0, timeout=1500):
    out, err = output/(label+'.stdout'), output/(label+'.stderr')
    started = time.monotonic()
    record = dict(argv=list(map(str, argv)), cwd=str(cwd), expected_exit=expected_exit,
                  started_utc=time.strftime('%Y-%m-%dT%H:%M:%SZ', time.gmtime()))
    try:
        with out.open('w') as stdout, err.open('w') as stderr:
            child = subprocess.Popen(argv, cwd=cwd, env=env, stdout=stdout,
                                     stderr=stderr, start_new_session=True)
            try:
                record['exit'] = child.wait(timeout=timeout)
            except BaseException as error:
                record['interrupted'] = repr(error)
                if child.poll() is None:
                    os.killpg(child.pid, signal.SIGKILL)
                record['exit'] = child.wait(timeout=15)
                raise
        if record['exit'] != expected_exit:
            raise RuntimeError(f'{label}: expected exit {expected_exit}, observed {record["exit"]}; original logs retained')
        return out, err
    finally:
        record['seconds'] = time.monotonic()-started
        record['files'] = {p.name: dict(bytes=p.stat().st_size, sha256=sha(p))
                           for p in (out, err) if p.exists()}
        (output/(label+'.process.json')).write_text(json.dumps(record, indent=2)+'\n')


def compiler_artifacts(path):
    result = []
    for line in path.read_text().splitlines():
        if line.startswith('{'):
            item = json.loads(line)
            if item.get('reason') == 'compiler-artifact':
                result.append(item)
    return result


def check_observation(name, arm, stdout, stderr, marker):
    if name == COUNTEREXAMPLE and arm == 'parent':
        assert '0 passed; 1 failed;' in stdout
        assert marker in stderr
        assert 'MEMORY_MANAGER_SCHEDULE publication_owned=false' in stderr
        return 'expected parent counterexample'
    assert '1 passed; 0 failed;' in stdout
    if name == COUNTEREXAMPLE:
        assert 'MEMORY_MANAGER_SCHEDULE publication_owned=true' in stderr
        assert marker not in stderr
    return 'passed'


def verify_compiler_profile(stderr, profile):
    """Check the executed compiler, independently of requested Cargo options."""
    commands = []
    for line in stderr.splitlines():
        if 'Running `' not in line:
            continue
        # Dependency package descriptions may span physical log lines. Select
        # the frozen first-party compiler invocations before shell tokenizing;
        # their package descriptions are single-line. A selected command must
        # still parse, and both required target commands must be present.
        if not re.search(r'(?:^|\s)--crate-name (?:nazo_state|nazo_state_server)(?:\s|$)', line):
            continue
        words = shlex.split(line.split('Running `', 1)[1].rsplit('`', 1)[0])
        if '--crate-name' not in words:
            continue
        name = words[words.index('--crate-name')+1]
        if name not in ('nazo_state', 'nazo_state_server'):
            continue
        flags = {}
        for index, word in enumerate(words):
            option = words[index+1] if word == '-C' else word[2:] if word.startswith('-C') else None
            if option is not None:
                key, _, value = option.partition('=')
                flags[key] = value or True
        if flags.get('opt-level', '0') != ('3' if profile == 'optimized' else '0'):
            raise ValueError('actual first-party optimization differs: '+name)
        if flags.get('debuginfo', '0') != '0' or flags.get('codegen-units') != '128':
            raise ValueError('actual first-party debug/codegen units differ: '+name)
        if flags.get('lto') not in (None, 'off', 'no') or flags.get('linker-plugin-lto') not in (None, 'off', 'no'):
            raise ValueError('actual first-party compiler enabled LTO: '+name)
        expected_assertions = 'no' if profile == 'optimized' else 'yes'
        accepted = {'no', 'off'} if profile == 'optimized' else {'yes', 'on'}
        for option in ('debug-assertions', 'overflow-checks'):
            if flags.get(option, expected_assertions) not in accepted:
                raise ValueError('actual '+option+' differs: '+name)
        commands.append(dict(crate=name, unit_test='--test' in words, flags=flags, command=line))
    if not any(c['crate'] == 'nazo_state' and not c['unit_test'] for c in commands):
        raise ValueError('actual native library rustc command absent')
    if not any(c['crate'] == 'nazo_state_server' and c['unit_test'] for c in commands):
        raise ValueError('actual service unit-test rustc command absent')
    return commands


def verify_artifact_profile(artifact, profile):
    expected = dict(opt_level='3' if profile == 'optimized' else '0', debuginfo=0,
                    debug_assertions=profile != 'optimized', overflow_checks=profile != 'optimized', test=True)
    if any(artifact['profile'].get(key) != value for key, value in expected.items()):
        raise ValueError('actual executable Cargo profile differs')


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--features', choices=['full', 'minimal'], required=True)
    parser.add_argument('--profile', choices=['debug', 'optimized'], required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=False)
    plan = json.loads((HERE/'pair.json').read_text())
    (output/'pair.json').write_text(json.dumps(plan, indent=2)+'\n')
    result = dict(features=args.features, profile=args.profile, complete=False, arms={},
                  scope='Correctness: same Manager native publication. O3/LTO-off/CGU128 is not default release performance.')
    try:
        assert git('rev-parse', plan['candidate']+'^') == plan['parent']
        assert set(git('diff', '--name-only', plan['parent'], plan['candidate']).splitlines()) == {
            'crates/nazo-state-server/src/memory_controls.rs', 'docs/convergence/source-manifest.json'}
        oracle = 'crates/nazo-state-server/src/memory_controls/initialization_tests.rs'
        assert git('rev-parse', plan['parent']+':'+oracle) == git('rev-parse', plan['candidate']+':'+oracle) == plan['oracle_blob']
        for name in ('Cargo.toml', 'Cargo.lock', 'crates/nazo-state-server/Cargo.toml',
                     'crates/nazo-state-server/src/embedded/memory_tests.rs'):
            assert git('rev-parse', plan['parent']+':'+name) == git('rev-parse', plan['candidate']+':'+name)
        for arm in ('parent', 'candidate'):
            revision = plan[arm]
            source = output.parent/(output.name+'-'+arm+'-source')
            target = output.parent/(output.name+'-'+arm+'-target')
            assert not source.exists() and not target.exists()
            subprocess.run(['git', '-C', str(ROOT), 'worktree', 'add', '--detach', str(source), revision], check=True)
            env = {k:v for k,v in os.environ.items()
                   if not k.startswith(('CARGO_PROFILE_', 'NAZO_')) and 'RUSTFLAGS' not in k
                   and k not in ('RUSTC','RUSTDOC','RUSTC_WRAPPER','RUSTC_WORKSPACE_WRAPPER')}
            env.update(CARGO_TARGET_DIR=str(target), CARGO_BUILD_JOBS='2', CARGO_INCREMENTAL='0',
                       CARGO_TERM_COLOR='never', RUSTUP_TOOLCHAIN='1.100.0')
            flags = (['--release', '--config', 'profile.release.lto="off"', '--config',
                      'profile.release.codegen-units=128', '--config', 'profile.release.debug=0']
                     if args.profile == 'optimized' else
                     ['--config', 'profile.dev.debug=0', '--config', 'profile.test.debug=0',
                      '--config', 'profile.dev.codegen-units=128', '--config', 'profile.test.codegen-units=128',
                      '--config', 'profile.dev.lto="off"', '--config', 'profile.test.lto="off"'])
            features = [] if args.features == 'full' else ['--no-default-features']
            directory = output/arm
            directory.mkdir()
            data = dict(sha=revision, tree=git('rev-parse', revision+'^{tree}'), tests=[], cargo_flags=flags+features)
            result['arms'][arm] = data
            execute(['rustc', '+1.100.0', '-vV'], source, env, directory, 'rustc', timeout=60)
            execute(['python3', 'tools/source_manifest.py', 'check'], source, env, directory, 'source-manifest', timeout=90)
            built, build_err = execute(['cargo', '+1.100.0', 'test', '-p', 'nazo-state-server', '--lib',
                                        '--locked', '--no-run', '--message-format=json', '-vv', *flags, *features],
                                       source, env, directory, 'build', timeout=1500)
            matches = [a for a in compiler_artifacts(built) if a['target']['name'] == 'nazo_state_server'
                       and a.get('executable') and a['profile']['test']]
            assert len(matches) == 1
            artifact = matches[0]
            assert artifact['fresh'] is False
            assert sorted(artifact['features']) == plan['service_features'][args.features]
            verify_artifact_profile(artifact, args.profile)
            data['actual_compiler_commands'] = verify_compiler_profile(build_err.read_text(), args.profile)
            executable = Path(artifact['executable'])
            retained = directory/'test-binary'
            shutil.copy2(executable, retained)
            assert sha(retained) == sha(executable)
            data['artifact'] = artifact
            data['binary'] = dict(path=str(executable), retained=retained.name,
                                  bytes=executable.stat().st_size, sha256=sha(executable))
            listed, _ = execute([str(executable), '--list'], source, env, directory, 'roster', timeout=60)
            assert all(name+': test' in listed.read_text().splitlines() for name in TESTS)
            for index, test in enumerate(TESTS):
                expected_failure = arm == 'parent' and test == COUNTEREXAMPLE
                stdout, stderr = execute([str(executable), test, '--exact', '--nocapture', '--test-threads=1'],
                                         source, env, directory, 'exact-'+str(index),
                                         expected_exit=101 if expected_failure else 0, timeout=90)
                observation = check_observation(test, arm, stdout.read_text(), stderr.read_text(),
                                                plan['parent_counterexample'])
                data['tests'].append(dict(name=test, expected_failure=expected_failure,
                                         observation=observation, stdout_sha256=sha(stdout), stderr_sha256=sha(stderr)))
                print(json.dumps(dict(arm=arm, test=test, observation=observation)), flush=True)
            assert not subprocess.check_output(['git','status','--porcelain'], cwd=source).strip()
            execute(['python3', 'tools/source_manifest.py', 'check'], source, env, directory, 'source-manifest-after', timeout=90)
        result['complete'] = True
    except BaseException as error:
        result['error'] = repr(error)
        raise
    finally:
        (output/'result.json').write_text(json.dumps(result, indent=2)+'\n')
        print(json.dumps(dict(complete=result['complete'], counts={k:len(v['tests']) for k,v in result['arms'].items()},
                              scope=result['scope'])), flush=True)


if __name__ == '__main__':
    main()
