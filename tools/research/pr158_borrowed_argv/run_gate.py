#!/usr/bin/env python3
"""Execute immutable argv ownership/argument-view contracts; record actual layout."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shlex
import signal
import subprocess
import sys
import time
import traceback

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]

COMMON = [
    'resp::args_contract_tests::spans_preserve_binary_empty_and_iterator_contract',
    'resp::args_contract_tests::invalid_spans_keep_lazy_access_and_consumption_order',
    'resp::args_contract_tests::decoder_and_inline_arguments_preserve_the_same_view',
    'resp::args_contract_tests::record_real_args_and_iterator_layout',
    'embedded::argv_tests::command_and_request_preserve_binary_empty_and_session_state',
    'embedded::argv_tests::transaction_owns_arguments_after_the_caller_reuses_and_frees_buffers',
    'embedded::argv_tests::argument_count_and_closed_connection_error_order_are_preserved',
    'embedded::argv_tests::payload_and_wire_limits_keep_their_distinct_exact_boundaries',
    'embedded::argv_tests::inline_and_typed_requests_preserve_negotiated_protocol_semantics',
]
LUA = 'embedded::argv_tests::lua_nested_calls_and_queued_scripts_preserve_owned_state'
BORROWED = 'resp::borrowed_args_tests::borrowed_view_obeys_the_common_contract_and_records_real_layout'
SEARCH = 'resp::borrowed_args_tests::borrowed_search_envelopes_preserve_skip_views'
SCOPE = ('Correctness and actual Rust layout only. O0 and explicit O3/LTO-off/CGU128 '
         'are not default ThinLTO/CGU1 performance or adoption evidence.')
SOURCE_DELTA = {
    'crates/nazo-state-server/src/embedded.rs',
    'crates/nazo-state-server/src/resp.rs',
    'crates/nazo-state-server/src/resp/inline.rs',
    'crates/nazo-state-server/src/resp/borrowed_args_tests.rs',
    'docs/convergence/source-manifest.json',
}


def checkpoint(path, value):
    temporary = path.with_name(path.name+'.tmp')
    with temporary.open('w') as stream:
        json.dump(value, stream, indent=2)
        stream.write('\n')
        stream.flush()
    os.replace(temporary, path)

def sha(path):
    with Path(path).open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def git(*args):
    return subprocess.check_output(['git', '-C', str(ROOT), *args], text=True).strip()


def run(argv, directory, env, output, label, timeout=1500):
    out, err = output/(label+'.stdout'), output/(label+'.stderr')
    started = time.monotonic()
    record = dict(argv=list(map(str, argv)), cwd=str(directory), complete=False,
                  started_utc=time.strftime('%Y-%m-%dT%H:%M:%SZ', time.gmtime()))
    receipt = output/(label+'.process.json')
    checkpoint(receipt, record)
    try:
        with out.open('w') as stdout, err.open('w') as stderr:
            child = subprocess.Popen(argv, cwd=directory, env=env, stdout=stdout, stderr=stderr, start_new_session=True)
            record['pid'] = child.pid
            checkpoint(receipt, record)
            try:
                record['exit'] = child.wait(timeout=timeout)
            except BaseException:
                try:
                    if child.poll() is None:
                        os.killpg(child.pid, signal.SIGKILL)
                    record['exit'] = child.wait(timeout=15)
                except BaseException as cleanup:
                    record['cleanup_error'] = repr(cleanup)
                raise
        if record['exit'] != 0:
            raise RuntimeError(label+' failed; original stdout/stderr retained')
        record['complete'] = True
        return out
    except BaseException as error:
        record['error'] = repr(error)
        raise
    finally:
        record['seconds'] = time.monotonic()-started
        record['files'] = {path.name: dict(bytes=path.stat().st_size, sha256=sha(path)) for path in (out, err) if path.exists()}
        checkpoint(receipt, record)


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


def exact_pass(log):
    summaries = re.findall(r'^test result: (.+)$', log, re.MULTILINE)
    if len(summaries) != 1 or not re.fullmatch(
            r'ok\. 1 passed; 0 failed; 0 ignored; 0 measured; \d+ filtered out; finished in .+',
            summaries[0]):
        raise ValueError('exact test did not execute exactly one nonignored successful test')


def layout_records(log):
    layouts = [json.loads(match) for match in re.findall(r'ARGV_LAYOUT (\{[^\n]+\})', log)]
    fields = {'pointer_bits', 'args_bytes', 'args_align', 'option_bytes', 'iterator_bytes', 'iterator_align'}
    for layout in layouts:
        if set(layout) != fields | {'kind'} or layout['kind'] not in ('spans', 'borrowed'):
            raise ValueError('unexpected actual-layout schema')
        if any(type(layout[key]) is not int or layout[key] <= 0 for key in fields):
            raise ValueError('actual-layout fields must be positive integers')
        if layout['pointer_bits'] not in (32, 64) or layout['option_bytes'] < layout['args_bytes']:
            raise ValueError('inconsistent actual-layout fields')
        for item in ('args', 'iterator'):
            alignment = layout[item+'_align']
            if alignment & (alignment-1) or layout[item+'_bytes'] % alignment:
                raise ValueError('invalid actual-layout alignment')
    return layouts


def case_records(log, case):
    actual = re.findall(r'ARGV_CASE (\w+) (Memory|Write|Sync) RESP([23]) (Command|Request) (runtime-recreated|reopened)', log)
    expected = {(case, mode, str(version), invocation, 'runtime-recreated' if mode == 'Memory' else 'reopened')
                for mode in ('Memory', 'Write', 'Sync') for version in (2, 3)
                for invocation in ('Command', 'Request')}
    if len(actual) != 12 or set(actual) != expected:
        raise ValueError('missing or duplicated actual mode/protocol/input/recovery case')
    return [dict(case=a, mode=b, resp=int(c), input=d, recovery=e) for a, b, c, d, e in actual]


def selected_tests(features, arm):
    result = COMMON + ([LUA] if features == 'full' else [])
    if arm == 'candidate':
        result += [BORROWED] + ([SEARCH] if features == 'full' else [])
    return result


def environment(target):
    excluded = ('RUSTC', 'RUSTDOC', 'RUSTC_WRAPPER', 'RUSTC_WORKSPACE_WRAPPER', 'RUSTC_BOOTSTRAP',
                'CARGO_BUILD_RUSTC', 'CARGO_BUILD_TARGET', 'CARGO_BUILD_RUSTC_WRAPPER',
                'CARGO_BUILD_RUSTC_WORKSPACE_WRAPPER')
    env = {k: v for k, v in os.environ.items()
           if not k.startswith(('CARGO_PROFILE_', 'NAZO_')) and 'RUSTFLAGS' not in k and k not in excluded}
    env.update(CARGO_TARGET_DIR=str(target), CARGO_BUILD_JOBS='2', CARGO_INCREMENTAL='0',
               CARGO_TERM_COLOR='never', RUSTUP_TOOLCHAIN='1.100.0', PYTHONDONTWRITEBYTECODE='1')
    return env


def build_identity(source, target, directory, env, flags, features, profile, unit_test):
    if unit_test:
        arguments = ['test', '-p', 'nazo-state-server', '--lib', '--no-run']
        label = 'build'
    else:
        arguments = ['build', '-p', 'nazo-state-server', '--bin', 'nazo-state-server']
        label = 'server-build'
    built = run(['cargo', '+1.100.0', *arguments, '--locked', '--message-format=json', '-vv',
                 *flags, *features], source, env, directory, label)
    found = artifacts(built)
    name = 'nazo_state_server' if unit_test else 'nazo-state-server'
    matches = [a for a in found if a['target']['name'] == name and a.get('executable')
               and a['profile']['test'] == unit_test]
    if len(matches) != 1 or matches[0]['fresh'] is not False:
        raise ValueError('required real executable was absent, ambiguous, or reused as fresh')
    artifact = matches[0]
    verify_artifact_profile(artifact, profile, unit_test=unit_test)
    compiler = verify_compiler_profile((directory/(label+'.stderr')).read_text(), profile, unit_test=unit_test)
    executable = Path(artifact['executable']).resolve()
    with executable.open('rb') as stream:
        header = stream.read(4)
    if target.resolve() not in executable.parents or header != b'\x7fELF':
        raise ValueError('executable is not the expected local target ELF')
    return dict(artifact=artifact, compiler=compiler,
                binary=dict(path=str(executable), bytes=executable.stat().st_size, sha256=sha(executable))), found


def verify_source_pair(plan):
    if git('rev-parse', plan['parent']+'^') != plan['base']:
        raise ValueError('common oracle does not descend from the frozen native base')
    if git('rev-parse', plan['candidate']+'^') != plan['parent']:
        raise ValueError('candidate does not descend directly from the common oracle parent')
    if set(git('diff', '--name-only', plan['parent'], plan['candidate']).splitlines()) != SOURCE_DELTA:
        raise ValueError('product delta differs from the reviewed leaf')
    for arm in ('parent', 'candidate'):
        if git('rev-parse', plan[arm]+'^{tree}') != plan['trees'][arm]:
            raise ValueError('frozen source tree differs')
    for path, blob in plan['shared_blobs'].items():
        if any(git('rev-parse', plan[arm]+':'+path) != blob for arm in ('parent', 'candidate')):
            raise ValueError('common oracle/build/protocol input differs: '+path)
    supplement = 'crates/nazo-state-server/src/resp/borrowed_args_tests.rs'
    if git('rev-parse', plan['candidate']+':'+supplement) != plan['candidate_oracle_blob']:
        raise ValueError('candidate-only new constructor test differs')
    if subprocess.run(['git', '-C', str(ROOT), 'cat-file', '-e', plan['parent']+':'+supplement],
                      stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL).returncode == 0:
        raise ValueError('the common parent must not fake the new borrowed constructor')


def pending_tests(features, arm):
    return [dict(name=name, status='not_executed', complete=False, passed=False,
                 executed=False, execution_finished=False, rust_passed=False)
            for name in selected_tests(features, arm)]


def exercise_tests(data, arm, executable, source, env, directory, save, failures, runner=run):
    """Each exact test has its own process and may fail without hiding the next one."""
    for index, row in enumerate(data['tests']):
        test = row['name']
        label = 'exact-'+str(index)
        row['status'] = 'running'
        save()
        try:
            log = runner([executable, test, '--exact', '--nocapture', '--test-threads=1'],
                         source, env, directory, label, 180)
            text = log.read_text()
            exact_pass(text)
            row['rust_passed'] = True
            layout = layout_records(text)
            expected_kind = ('spans' if test == COMMON[3] else 'borrowed' if test == BORROWED else None)
            if [item['kind'] for item in layout] != ([] if expected_kind is None else [expected_kind]):
                raise ValueError('real layout observation missing or duplicated')
            data['layouts'].extend(layout)
            case = {COMMON[4]: 'binary', COMMON[5]: 'queued', LUA: 'lua'}.get(test)
            if case:
                row['actual_cases'] = case_records(text, case)
            row.update(status='passed', complete=True, passed=True)
        except Exception as error:
            row.update(status='failed', error=repr(error))
            failures.append(dict(arm=arm, phase='exact-test', test=test, error=repr(error)))
            (directory/(label+'.failure.txt')).write_text(traceback.format_exc())
        finally:
            for suffix in ('stdout', 'stderr'):
                path = directory/(label+'.'+suffix)
                if path.exists():
                    row[suffix+'_sha256'] = sha(path)
            receipt = directory/(label+'.process.json')
            if receipt.exists():
                process = json.loads(receipt.read_text())
                row['executed'] = 'pid' in process
                row['execution_finished'] = 'exit' in process
                row['process_exit'] = process.get('exit')
            save()


def observe_protocol(data, source, env, directory, save, runner=run):
    """The child isolates modes in fresh servers; a failed observation is never resumed."""
    path = directory/'protocol.json'
    data['protocol'] = dict(status='running', expected_cases=6, cases=0)
    save()
    try:
        runner([sys.executable, str(HERE/'protocol.py'), '--source', str(source), '--server', data['server']['binary']['path'],
                '--output', str(path)], source, env, directory, 'protocol', 240)
    finally:
        if path.exists():
            rows = json.loads(path.read_text())
            data['protocol'].update(cases=len(rows), sha256=sha(path),
                                    statuses=[dict(mode=row['mode'], resp=row['resp'], status=row['status']) for row in rows])
            data['protocol']['status'] = 'passed' if len(rows) == 6 and all(row['complete'] and row['passed'] and row.get('raw') for row in rows) else 'failed'
        else:
            data['protocol'].update(status='blocked', reason='protocol child produced no checkpoint')
        save()
    rows = json.loads(path.read_text())
    if data['protocol']['status'] != 'passed':
        raise ValueError('live public diagnostics matrix incomplete or failed')
    if {(row['mode'], row['resp']) for row in rows} != {(mode, version) for mode in ('memory', 'write', 'sync') for version in (2, 3)}:
        raise ValueError('live public diagnostics matrix differs')
    data['protocol']['scope'] = 'Original diagnostics.observations over TCP RESP2/3 x Memory/Write/Sync, including ordinary buffered commands and CPU observations; no benchmark.'


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--features', choices=['full', 'minimal'], required=True)
    parser.add_argument('--profile', choices=['debug', 'optimized'], required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=False)
    result_path = output/'result.json'
    plan = json.loads((HERE/'pair.json').read_text())
    checkpoint(output/'pair.json', plan)
    result = dict(features=args.features, profile=args.profile, complete=False, collection_finished=False, scope=SCOPE,
                  tools_sha=git('rev-parse', 'HEAD'), tools_tree=git('rev-parse', 'HEAD^{tree}'), failures=[],
                  arms={arm: dict(sha=plan[arm], tree=plan['trees'][arm], complete=False,
                                  tests=pending_tests(args.features, arm), layouts=[], phase='not_executed',
                                  protocol=dict(status='not_executed' if args.features == 'full' else 'not_required',
                                                expected_cases=6 if args.features == 'full' else 0, cases=0))
                        for arm in ('parent', 'candidate')})
    save = lambda: checkpoint(result_path, result)
    save()
    try:
        verify_source_pair(plan)
        run([sys.executable, 'tools/source_manifest.py', 'check'], ROOT, os.environ.copy(), output, 'tools-manifest', 60)
        toolchain = run(['rustc', '+1.100.0', '--version', '--verbose'], ROOT, os.environ.copy(), output, 'toolchain', 60)
        if 'release: 1.100.0' not in toolchain.read_text().splitlines():
            raise ValueError('unexpected actual rustc version')
        flags = (['--release', '--config', 'profile.release.lto="off"', '--config', 'profile.release.codegen-units=128',
                  '--config', 'profile.release.debug=0'] if args.profile == 'optimized'
                 else ['--config', 'profile.dev.debug=0', '--config', 'profile.test.debug=0'])
        features = [] if args.features == 'full' else ['--no-default-features']
        for arm in ('parent', 'candidate'):
            try:
                revision = plan[arm]
                source = output.parent/(output.name+'-'+arm+'-source')
                target = output.parent/(output.name+'-'+arm+'-target')
                if source.exists() or target.exists():
                    raise ValueError('source and target directories must be new per arm')
                directory = output/arm
                directory.mkdir()
                data = result['arms'][arm]
                data.update(cargo_flags=flags+features, target=str(target), source=str(source), phase='checkout')
                checkpoint(result_path, result)
                run(['git', '-C', str(ROOT), 'worktree', 'add', '--detach', str(source), revision], ROOT,
                    os.environ.copy(), directory, 'checkout', 60)
                env = environment(target)
                run([sys.executable, 'tools/source_manifest.py', 'check'], source, env, directory, 'source-manifest', 60)
                data['phase'] = 'compile-unit-tests'
                checkpoint(result_path, result)
                identity, found = build_identity(source, target, directory, env, flags, features, args.profile, True)
                if sorted(identity['artifact']['features']) != plan['service_features'][args.features]:
                    raise ValueError('actual service feature set differs')
                if args.features == 'minimal' and any(a['target']['name'] in ('omnilua', 'nazo_lua_libraries') for a in found):
                    raise ValueError('minimal source compiled a Lua dependency')
                data['identity'] = identity
                executable = identity['binary']['path']
                listed = run([executable, '--list'], source, env, directory, 'roster', 60).read_text()
                actual = {line.removesuffix(': test') for line in listed.splitlines() if line.endswith(': test')}
                selected = selected_tests(args.features, arm)
                prefixes = ('embedded::argv_tests::', 'resp::args_contract_tests::', 'resp::borrowed_args_tests::')
                if {name for name in actual if name.startswith(prefixes)} != set(selected):
                    raise ValueError('actual selected test roster differs, including absent-feature tests')
                data['phase'] = 'execute-unit-tests'
                checkpoint(result_path, result)
                exercise_tests(data, arm, executable, source, env, directory, save, result['failures'])
                if args.features == 'full':
                    data['phase'] = 'compile-server'
                    checkpoint(result_path, result)
                    server, _ = build_identity(source, target, directory, env, flags, features, args.profile, False)
                    if sorted(server['artifact']['features']) != plan['service_features']['full']:
                        raise ValueError('actual server feature set differs')
                    data['server'] = server
                    data['phase'] = 'execute-public-diagnostics'
                    checkpoint(result_path, result)
                    observe_protocol(data, source, env, directory, save)
                if subprocess.check_output(['git', 'status', '--porcelain'], cwd=source).strip():
                    raise ValueError('tested source changed')
                data['complete'] = all(row['passed'] for row in data['tests']) and data['protocol']['status'] in ('passed', 'not_required')
                data.update(status='passed' if data['complete'] else 'failed', execution_finished=True,
                            phase='complete' if data['complete'] else 'completed_with_failures')
                save()
                print(json.dumps(dict(arm=arm, sha=revision, features=args.features, profile=args.profile,
                                      passed=sum(row['passed'] for row in data['tests']),
                                      actual_rust_passed=sum(row['rust_passed'] for row in data['tests']),
                                      layouts=data['layouts'])), flush=True)
            except Exception as error:
                data = result['arms'][arm]
                phase = data['phase']
                data.update(status='failed', complete=False, error=repr(error), failure_phase=phase, phase='failed')
                for row in data['tests']:
                    if row['status'] == 'not_executed':
                        row.update(status='blocked', blocked_by=phase)
                if data['protocol']['status'] == 'not_executed':
                    data['protocol'].update(status='blocked', blocked_by=phase)
                result['failures'].append(dict(arm=arm, phase=phase, error=repr(error)))
                directory = output/arm
                directory.mkdir(exist_ok=True)
                (directory/'arm-failure.txt').write_text(traceback.format_exc())
                save()
        parent, candidate = [next((item for item in result['arms'][arm]['layouts'] if item['kind'] == 'spans'), None)
                             for arm in ('parent', 'candidate')]
        borrowed = next((item for item in result['arms']['candidate']['layouts'] if item['kind'] == 'borrowed'), None)
        if parent is not None and candidate is not None:
            if parent['pointer_bits'] != candidate['pointer_bits']:
                raise ValueError('paired layout targets differ')
            result['layout_delta_bytes'] = {key: candidate[key]-parent[key] for key in ('args_bytes', 'option_bytes', 'iterator_bytes')}
            result['layout_status'] = 'recorded'
        else:
            result['layout_status'] = 'blocked'
            result['failures'].append(dict(phase='layout', error='a required span layout was not observed; no value fabricated'))
        if candidate is not None and borrowed is not None:
            if {k:v for k,v in candidate.items() if k != 'kind'} != {k:v for k,v in borrowed.items() if k != 'kind'}:
                raise ValueError('candidate view and iterator layout differs between constructor arms')
        else:
            result['failures'].append(dict(phase='layout', error='candidate constructor comparison blocked by missing actual layout'))
        result['adoption_pending'] = 'Frozen default-profile full-feature TCP ordinary/RESP3 plus embedded argv/request CPU, throughput, P99 and memory counterexamples. Size equality would not prove the tag branch or loss of TrustedLen/try_fold specialization free.'
        result['collection_finished'] = True
        result['complete'] = not result['failures'] and all(data['complete'] for data in result['arms'].values())
        if not result['complete']:
            raise RuntimeError(str(len(result['failures']))+' independent gate failures or blocked observations; no retry or fabricated pass')
    except BaseException as error:
        result['error'] = repr(error)
        (output/'failure.txt').write_text(traceback.format_exc())
        raise
    finally:
        checkpoint(result_path, result)
        files = {str(path.relative_to(output)): dict(bytes=path.stat().st_size, sha256=sha(path))
                 for path in sorted(output.rglob('*')) if path.is_file() and path.name != 'files.json'}
        checkpoint(output/'files.json', files)
        print(json.dumps(dict(complete=result['complete'], scope=SCOPE,
                              passed={arm:sum(test['passed'] for test in data['tests']) for arm,data in result['arms'].items()})), flush=True)


if __name__ == '__main__':
    main()


