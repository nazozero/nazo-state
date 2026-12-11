#!/usr/bin/env python3
"""Execute the frozen real-counter oracle on both immutable Rust sources."""
import argparse
import hashlib
import json
import os
import re
from pathlib import Path
import shlex
import signal
import subprocess
import sys
import time

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
TESTS = [
    'diagnostics::cpu::contract_tests::samples_remain_in_legacy_thread_cpu_brackets',
    'diagnostics::cpu::contract_tests::samples_measure_this_threads_cpu_work',
    'diagnostics::cpu::contract_tests::samples_exclude_another_threads_cpu_work',
]


def sha(path):
    with Path(path).open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def git(*args):
    return subprocess.check_output(['git', '-C', str(ROOT), *args], text=True).strip()


def run(argv, directory, env, output, label, timeout=1500):
    out, err = output/(label+'.stdout'), output/(label+'.stderr')
    started = time.monotonic()
    record = dict(argv=list(map(str, argv)), cwd=str(directory), started_utc=time.strftime('%Y-%m-%dT%H:%M:%SZ', time.gmtime()))
    try:
        with out.open('w') as stdout, err.open('w') as stderr:
            child = subprocess.Popen(argv, cwd=directory, env=env, stdout=stdout, stderr=stderr, start_new_session=True)
            try:
                record['exit'] = child.wait(timeout=timeout)
            except BaseException:
                os.killpg(child.pid, signal.SIGKILL)
                child.wait(timeout=15)
                raise
        if record['exit'] != 0:
            raise RuntimeError(label+' failed; original stdout/stderr retained')
        return out
    finally:
        record['seconds'] = time.monotonic()-started
        record['files'] = {path.name: dict(bytes=path.stat().st_size, sha256=sha(path)) for path in (out, err) if path.exists()}
        (output/(label+'.process.json')).write_text(json.dumps(record, indent=2)+'\n')


def artifacts(path):
    result = []
    for line in path.read_text().splitlines():
        if line.startswith('{'):
            item = json.loads(line)
            if item.get('reason') == 'compiler-artifact':
                result.append(item)
    return result


def verify_compiler_profile(stderr, profile, *, unit_test):
    """Verify actual first-party rustc flags, independently of requested Cargo args."""
    commands = []
    for line in stderr.splitlines():
        # Cargo -vv includes multi-line third-party package descriptions in
        # the shell environment. Only tokenize actual first-party rustc
        # records; malformed target records still fail instead of being ignored.
        if 'Running `' not in line or not re.search(r'--crate-name (?:nazo_state|nazo_state_server)(?: |$)', line):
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
        expected_opt = '3' if profile == 'optimized' else '0'
        if flags.get('opt-level', '0') != expected_opt or flags.get('debuginfo', '0') != '0':
            raise ValueError('actual first-party optimization/debug info differs: '+name)
        if flags.get('lto') not in (None, 'off', 'no') or flags.get('linker-plugin-lto') not in (None, 'off', 'no'):
            raise ValueError('actual first-party compiler enabled LTO: '+name)
        if profile == 'optimized' and flags.get('codegen-units') != '128':
            raise ValueError('actual first-party codegen units differ: '+name)
        expected_assertions = 'no' if profile == 'optimized' else 'yes'
        asserted = flags.get('debug-assertions', expected_assertions)
        if asserted not in ({'no', 'off'} if profile == 'optimized' else {'yes', 'on'}):
            raise ValueError('actual debug assertion policy differs: '+name)
        commands.append(dict(crate=name, unit_test='--test' in words, flags=flags, command=line))
    if not commands or not any(c['crate'] == 'nazo_state_server' and c['unit_test'] == unit_test for c in commands):
        raise ValueError('actual service rustc command absent for the required target')
    return commands


def verify_artifact_profile(artifact, profile, *, unit_test):
    actual = artifact['profile']
    expected = dict(opt_level='3' if profile == 'optimized' else '0', debuginfo=0,
                    debug_assertions=profile != 'optimized', overflow_checks=profile != 'optimized',
                    test=unit_test)
    if any(actual.get(key) != value for key, value in expected.items()):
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
    result = dict(features=args.features, profile=args.profile, complete=False, arms={})
    result['scope'] = 'Real CPU semantics only; optimized is O3/LTO-off/CGU128, not default ThinLTO performance.'
    try:
        assert git('rev-parse', plan['candidate']+'^') == plan['parent']
        assert set(git('diff', '--name-only', plan['parent'], plan['candidate']).splitlines()) == {
            'crates/nazo-state-server/src/diagnostics/cpu.rs', 'docs/convergence/source-manifest.json'}
        oracle = 'crates/nazo-state-server/src/diagnostics/cpu/contract_tests.rs'
        assert git('rev-parse', plan['parent']+':'+oracle) == git('rev-parse', plan['candidate']+':'+oracle) == plan['oracle_blob']
        for name in ('Cargo.toml', 'Cargo.lock', 'crates/nazo-state-server/Cargo.toml', 'crates/nazo-state-server/src/diagnostics.rs'):
            assert git('rev-parse', plan['parent']+':'+name) == git('rev-parse', plan['candidate']+':'+name)
        for arm in ('parent', 'candidate'):
            revision = plan[arm]
            source = output.parent/(output.name+'-'+arm+'-source')
            target = output.parent/(output.name+'-'+arm+'-target')
            assert not source.exists() and not target.exists()
            subprocess.run(['git', '-C', str(ROOT), 'worktree', 'add', '--detach', str(source), revision], check=True)
            env = {k:v for k,v in os.environ.items() if not k.startswith(('CARGO_PROFILE_', 'NAZO_')) and 'RUSTFLAGS' not in k and k not in ('RUSTC','RUSTDOC','RUSTC_WRAPPER','RUSTC_WORKSPACE_WRAPPER','RUSTC_BOOTSTRAP','CARGO_BUILD_RUSTC','CARGO_BUILD_TARGET','CARGO_BUILD_RUSTC_WRAPPER','CARGO_BUILD_RUSTC_WORKSPACE_WRAPPER')}
            env.update(CARGO_TARGET_DIR=str(target), CARGO_BUILD_JOBS='2', CARGO_INCREMENTAL='0', CARGO_TERM_COLOR='never', RUSTUP_TOOLCHAIN='1.100.0')
            flags = (['--release', '--config', 'profile.release.lto="off"', '--config', 'profile.release.codegen-units=128', '--config', 'profile.release.debug=0'] if args.profile == 'optimized' else ['--config', 'profile.dev.debug=0', '--config', 'profile.test.debug=0'])
            features = [] if args.features == 'full' else ['--no-default-features']
            directory = output/arm
            directory.mkdir()
            data = dict(sha=revision, tree=git('rev-parse', revision+'^{tree}'), tests=[], cargo_flags=flags+features)
            result['arms'][arm] = data
            run([sys.executable, 'tools/source_manifest.py', 'check'], source, env, directory, 'source-manifest', 60)
            built = run(['cargo', '+1.100.0', 'test', '-p', 'nazo-state-server', '--lib', '--locked', '--no-run', '--message-format=json', '-vv', *flags, *features], source, env, directory, 'build')
            found = artifacts(built)
            matches = [a for a in found if a['target']['name'] == 'nazo_state_server' and a.get('executable') and a['profile']['test']]
            assert len(matches) == 1
            artifact = matches[0]
            assert artifact['fresh'] is False
            assert sorted(artifact['features']) == plan['service_features'][args.features]
            verify_artifact_profile(artifact, args.profile, unit_test=True)
            data['actual_test_compiler'] = verify_compiler_profile((directory/'build.stderr').read_text(), args.profile, unit_test=True)
            executable = Path(artifact['executable'])
            data['artifact'] = artifact
            data['binary'] = dict(path=str(executable), bytes=executable.stat().st_size, sha256=sha(executable))
            listed = run([str(executable), '--list'], source, env, directory, 'roster', 60).read_text()
            assert all(name+': test' in listed.splitlines() for name in TESTS)
            for index, test in enumerate(TESTS):
                log = run([str(executable), test, '--exact', '--nocapture', '--test-threads=1'], source, env, directory, 'exact-'+str(index), 60)
                assert '1 passed; 0 failed;' in log.read_text()
                data['tests'].append(dict(name=test, passed=True, stdout_sha256=sha(log), stderr_sha256=sha(log.with_suffix('.stderr'))))
            if args.features == 'full':
                service_build = run(['cargo', '+1.100.0', 'build', '-p', 'nazo-state-server', '--bin', 'nazo-state-server', '--locked', '--message-format=json', '-vv', *flags], source, env, directory, 'server-build')
                services = [item for item in artifacts(service_build) if item['target']['name'] == 'nazo-state-server' and item.get('executable')]
                assert len(services) == 1 and services[0]['fresh'] is False
                assert sorted(services[0]['features']) == plan['service_features']['full']
                verify_artifact_profile(services[0], args.profile, unit_test=False)
                data['actual_server_compiler'] = verify_compiler_profile((directory/'server-build.stderr').read_text(), args.profile, unit_test=False)
                service = Path(services[0]['executable'])
                data['server'] = dict(artifact=services[0], bytes=service.stat().st_size, sha256=sha(service))
                run([sys.executable, str(HERE/'protocol.py'), '--source', str(source), '--server', str(service), '--output', str(directory/'protocol.json')], source, env, directory, 'protocol', 180)
                protocol = json.loads((directory/'protocol.json').read_text())
                assert len(protocol) == 6 and all(row['passed'] for row in protocol)
                data['protocol'] = dict(cases=6, sha256=sha(directory/'protocol.json'), coverage='RESP2/3 x Memory/Write/Sync; existing command counts, rejections, hotkey accounting, SLOWLOG CPU and off-CPU disable contract')
            assert not subprocess.check_output(['git','status','--porcelain'], cwd=source).strip()
            print(json.dumps(dict(arm=arm, source=revision, actual_features=artifact['features'], profile=args.profile, executed=len(data['tests']), passed=True)), flush=True)
        result['complete'] = True
    finally:
        (output/'result.json').write_text(json.dumps(result, indent=2)+'\n')
        print(json.dumps(dict(complete=result['complete'], counts={k:len(v['tests']) for k,v in result['arms'].items()}, scope=result['scope'])), flush=True)


if __name__ == '__main__':
    main()
