#!/usr/bin/env python3
"""One frozen Task-owner arm: exact common counterexamples or candidate positives."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import resource
import signal
import subprocess
import sys
import time


def utc():
    return time.strftime('%Y-%m-%dT%H:%M:%SZ', time.gmtime())


def digest(path):
    with Path(path).open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def verify_controls(source, locks):
    verified = []
    for lock in locks:
        raw = (source / lock['path']).read_bytes()
        if lock['kind'] == 'top-level-test-region':
            marker = lock['marker'].encode()
            assert raw.count(marker) == 1, 'control marker is not unique'
            start = raw.index(marker)
            # The frozen rustfmt'd control ends at its first column-zero brace.
            end = raw.index(b'\n}\n', start) + 3
            raw = raw[start:end]
        else:
            assert lock['kind'] == 'file'
        actual = hashlib.sha256(raw).hexdigest()
        assert actual == lock['sha256'], f"control bytes changed: {lock['path']}"
        verified.append(dict(path=lock['path'], kind=lock['kind'], sha256=actual, bytes=len(raw)))
    return verified


def evaluate(case, role, result, summary, log):
    expected = case[role]
    phase = case['phase']
    phase_positions = [match.start() for match in re.finditer(re.escape(phase), log)] if phase else []
    phase_ok = phase is None or len(phase_positions) == 1
    markers = re.findall(r'(?m)^LUA_TASK_OWNER_COUNTEREXAMPLE [^\r\n]+$', log)
    clean = (not result['timed_out'] and not result['stray_process_group']
             and not result['killed_process_group'])
    test_passed = clean and result['exit'] == 0 and summary == ('ok', '1', '0', '0')
    if expected == 'assertion-failure':
        marker = case['counterexample']
        accepted = (clean and result['exit'] == 101 and summary == ('FAILED', '0', '1', '0')
                    and phase_ok and phase is not None and markers == [marker]
                    and log.index(marker) > phase_positions[0])
    else:
        assert expected == 'pass'
        accepted = test_passed and phase_ok and not markers
    # Planned worker/poison panics may be caught; their text is not a verdict.
    return dict(expected=expected, accepted=accepted, test_passed=test_passed,
                phase_valid=phase_ok, phase=phase, counterexample_markers=markers)


def run(command, path, cwd, env, timeout):
    started = time.monotonic()
    with path.open('x') as output:
        process = subprocess.Popen(command, cwd=cwd, env=env, stdout=output,
                                   stderr=subprocess.STDOUT, start_new_session=True)
        timed_out = False
        stray_process_group = False
        killed_process_group = False
        code = None
        wait_error = None
        try:
            code = process.wait(timeout=timeout)
        except subprocess.TimeoutExpired:
            timed_out = True
        except BaseException as error:
            wait_error = error
        finally:
            cleanup_errors = []
            try:
                try:
                    os.killpg(process.pid, 0)
                except ProcessLookupError:
                    group_exists = False
                else:
                    group_exists = True
                # An exited leader with a remaining group is a product/control
                # cleanup failure, even when the runner can force it to stop.
                stray_process_group = code is not None and group_exists
                if group_exists:
                    try:
                        os.killpg(process.pid, signal.SIGKILL)
                    except ProcessLookupError:
                        pass
                    else:
                        killed_process_group = True
            except OSError as error:
                cleanup_errors.append(f'process-group cleanup: {error}')
            try:
                code = process.wait(timeout=5)
            except Exception as error:
                cleanup_errors.append(f'direct-child wait: {error}')
            if cleanup_errors:
                raise RuntimeError(
                    f'cleanup failed (timed_out={timed_out}, leader_exit={code}, '
                    f'stray_process_group={stray_process_group}): '
                    + '; '.join(cleanup_errors)) from wait_error
        if wait_error is not None:
            raise wait_error
    return dict(exit=code, timed_out=timed_out, stray_process_group=stray_process_group,
                killed_process_group=killed_process_group,
                seconds=round(time.monotonic() - started, 3), log=path.name)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--source', type=Path, required=True)
    parser.add_argument('--source-sha', required=True)
    parser.add_argument('--selection', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--role', choices=['common', 'candidate'], required=True)
    parser.add_argument('--prior-receipt', type=Path)
    args = parser.parse_args()
    assert re.fullmatch(r'[0-9a-f]{40}', args.source_sha)
    source = args.source.resolve()
    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=False)
    selection = json.loads(args.selection.read_text())
    assert selection['schema'] == 'pr158-task-ownership-selection-v1'
    assert args.source_sha == selection['source_bindings'][args.role], 'unbound source identity'
    groups = selection['groups']
    assert groups and all(isinstance(g['count'], int) and g['count'] > 0
                          and isinstance(g['prefix'], str) and g['prefix'] for g in groups)
    test_timeout = selection.get('test_timeout_seconds', 45)
    assert test_timeout == 40
    assert selection['test_budget_seconds'] == 600
    cases = {case['name']: case for case in selection['cases']}
    assert len(cases) == 4 and len(groups) == 4
    assert {g['prefix'] for g in groups} == set(cases) and all(g['count'] == 1 for g in groups)
    assert sum(case['common'] == 'assertion-failure' for case in cases.values()) == 3
    assert all(case['candidate'] == 'pass' for case in cases.values())
    assert (args.role == 'candidate') == (args.prior_receipt is not None)

    def git(*commands):
        return subprocess.check_output(['git', *commands], cwd=source, text=True).strip()

    receipt = dict(schema='pr158-task-ownership-gate-v1', started_utc=utc(), role=args.role,
                   requested_source_sha=args.source_sha, status='preflight', exit=2,
                   correctness_only=True, performance_accepted=False,
                   selection=selection, tests=[], tests_started=0,
                   selection_sha256=digest(args.selection),
                   planned_tests=sum(group['count'] for group in groups),
                   test_budget_seconds=600)
    code = 2
    test_clock_started = None
    try:
        sha = git('rev-parse', 'HEAD')
        assert sha == args.source_sha, 'source SHA mismatch'
        assert not git('status', '--porcelain'), 'source is dirty'
        receipt.update(source_sha=sha, source_tree=git('rev-parse', 'HEAD^{tree}'))
        receipt['control_locks'] = verify_controls(source, selection['control_locks'])
        if args.prior_receipt:
            prior = json.loads(args.prior_receipt.read_text())
            assert prior['schema'] == receipt['schema'] and prior['role'] == 'common'
            assert prior['source_sha'] == selection['source_bindings']['common']
            assert prior['selection_sha256'] == receipt['selection_sha256']
            # Read the commit header directly; shallow checkout hides parents
            # from revision-walking pretty formats such as show --format=%P.
            header = git('cat-file', '-p', 'HEAD').split('\n\n', 1)[0]
            parents = [line[7:] for line in header.splitlines() if line.startswith('parent ')]
            assert parents == [prior['source_sha']], 'fix parent mismatch'
            spent = prior['test_phase_seconds']
            assert isinstance(spent, (int, float)) and spent >= 0
            receipt['prior_test_phase_seconds'] = spent
            receipt['test_budget_seconds'] = max(0, 600 - spent)
            if receipt['test_budget_seconds'] <= 0:
                receipt['status'] = 'pair-test-budget-exhausted'
                code = 1
                return code
        env = os.environ.copy()
        removed = []
        for key in list(env):
            if key.startswith('CARGO_PROFILE_') or key in (
                'RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS', 'RUSTC', 'RUSTDOC',
                'RUSTC_WRAPPER', 'RUSTC_WORKSPACE_WRAPPER',
                'CARGO_BUILD_RUSTC', 'CARGO_BUILD_RUSTC_WRAPPER',
            ):
                removed.append(key)
                del env[key]
        env.update(CARGO_INCREMENTAL='0', CARGO_BUILD_JOBS='2',
                   CARGO_TARGET_DIR=str(output / 'target'),
                   CARGO_PROFILE_DEV_DEBUG='0', CARGO_PROFILE_TEST_DEBUG='0',
                   CARGO_PROFILE_TEST_OPT_LEVEL='0', CARGO_PROFILE_TEST_CODEGEN_UNITS='128',
                   CARGO_PROFILE_TEST_LTO='off', CARGO_PROFILE_TEST_DEBUG_ASSERTIONS='true',
                   CARGO_PROFILE_TEST_OVERFLOW_CHECKS='true',
                   CARGO_PROFILE_TEST_INCREMENTAL='false',
                   CARGO_TERM_COLOR='never', RUST_BACKTRACE='1')
        receipt['removed_inherited_keys'] = sorted(removed)
        version = subprocess.check_output(['rustc', '+1.100.0', '--version'],
                                          text=True, env=env).strip()
        assert version.startswith('rustc 1.100.0 '), version
        receipt['rustc'] = version
        receipt['profile'] = 'all-features, O0/debug0/CGU128/LTO-off; correctness only'
        receipt['cpu_affinity'] = sorted(os.sched_getaffinity(0))
        command = ['cargo', '+1.100.0', 'test', '--locked', '-p', 'nazo-state-server',
                   '--all-features', '--lib', '--no-run', '-vv',
                   '--message-format=json-render-diagnostics']
        receipt['build_command'] = command
        print(json.dumps(dict(event='build-start', source_sha=sha,
                              source_tree=receipt['source_tree'], profile=receipt['profile'])), flush=True)
        build_log = output / 'build.log'
        receipt['build'] = run(command, build_log, source, env, 1200)
        receipt['build']['maxrss_kib'] = resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss
        artifacts, errors, codegen = [], [], []
        with build_log.open() as stream:
            for line in stream:
                try:
                    entry = json.loads(line)
                except json.JSONDecodeError:
                    if '--crate-name nazo_state_server ' in line and ' --test ' in line:
                        codegen.append(re.findall(r'(?:^|\s)-C\s*([^\s`]+)', line))
                    continue
                if (entry.get('reason') == 'compiler-message'
                        and entry.get('message', {}).get('level') == 'error'
                        and len(errors) < 8):
                    errors.append(entry['message'].get('rendered', '')[:1800])
                if (entry.get('reason') == 'compiler-artifact' and entry.get('executable')
                        and entry.get('target', {}).get('name') == 'nazo_state_server'
                        and 'lib' in entry.get('target', {}).get('kind', [])
                        and entry.get('profile', {}).get('test')):
                    artifacts.append(entry)
        receipt['actual_service_codegen'] = codegen
        if (receipt['build']['exit'] != 0 or receipt['build']['timed_out']
                or receipt['build']['stray_process_group']):
            receipt.update(status='build-failed', errors=errors)
            code = 1
            print(json.dumps(dict(event='build-failed', errors=errors,
                                  exit=receipt['build']['exit'],
                                  timed_out=receipt['build']['timed_out'],
                                  stray_process_group=receipt['build']['stray_process_group'])), flush=True)
            return code
        assert len(artifacts) == 1, f'expected one service test ELF, found {len(artifacts)}'
        artifact = artifacts[0]
        profile = artifact['profile']
        assert str(profile['opt_level']) == '0' and profile['debuginfo'] == 0 and profile['test']
        assert len(codegen) == 1, f'expected one actual service rustc --test command, found {len(codegen)}'
        assert [flag for flag in codegen[0] if flag.startswith('codegen-units=')] == ['codegen-units=128'], codegen
        assert all(flag == 'lto=off' for flag in codegen[0]
                   if flag == 'lto' or flag.startswith('lto=')), codegen
        executable = Path(artifact['executable'])
        with executable.open('rb') as stream:
            assert stream.read(4) == b'\x7fELF', 'not a native ELF'
        elf_hash = digest(executable)
        receipt['elf'] = dict(path=str(executable.relative_to(output)), path_base='output',
                              bytes=executable.stat().st_size, sha256=elf_hash,
                              cargo_profile=profile, cargo_features=artifact['features'])
        print(json.dumps(dict(event='build-complete', elf_sha256=elf_hash,
                              actual_service_codegen=codegen[0], cargo_profile=profile,
                              seconds=receipt['build']['seconds'])), flush=True)
        listed = run([str(executable), '--list', '--format=terse'],
                     output / 'tests-list.log', source, env, 30)
        receipt['enumeration'] = listed
        assert (listed['exit'] == 0 and not listed['timed_out']
                and not listed['stray_process_group']), 'enumeration failed'
        names = [line[:-6] for line in (output / 'tests-list.log').read_text().splitlines()
                 if line.endswith(': test')]
        selected = []
        for group in groups:
            matches = [name for name in names if name.startswith(group['prefix'])]
            assert len(matches) == group['count'], (
                f"{group['prefix']}: expected {group['count']}, found {len(matches)}")
            selected.extend(matches)
        assert len(selected) == len(set(selected)), 'overlapping selectors'
        assert set(selected) == set(cases), 'an exact control was replaced by a prefix match'
        receipt['selected_tests'] = selected
        test_clock_started = time.monotonic()
        test_deadline = test_clock_started + receipt['test_budget_seconds']
        for index, name in enumerate(selected, 1):
            remaining = test_deadline - time.monotonic()
            if remaining <= 0:
                receipt['stop_reason'] = 'test-budget-exhausted'
                break
            assert digest(executable) == elf_hash, 'ELF changed before test'
            remaining = test_deadline - time.monotonic()
            if remaining <= 0:
                receipt['stop_reason'] = 'test-budget-exhausted'
                break
            path = output / f'case-{index:03d}.log'
            receipt['active_test'] = name
            receipt['tests_started'] += 1
            result = run([str(executable), name, '--exact', '--nocapture', '--test-threads=1'],
                         path, source, env, min(test_timeout, remaining))
            case_log = path.read_text(errors='replace')
            summaries = re.findall(r'test result: (\w+)\. (\d+) passed; (\d+) failed; (\d+) ignored;',
                                   case_log)
            summary = summaries[-1] if summaries else None
            result.update(name=name, summary=summary, elf_sha256=elf_hash)
            result.update(evaluate(cases[name], args.role, result, summary, case_log))
            receipt['tests'].append(result)
            receipt.pop('active_test')
            print(json.dumps(dict(event='test', role=args.role, name=name,
                                  expected=result['expected'], accepted=result['accepted'],
                                  test_passed=result['test_passed'], summary=summary,
                                  phase_valid=result['phase_valid'],
                                  counterexample_markers=result['counterexample_markers'],
                                  exit=result['exit'], timed_out=result['timed_out'],
                                  stray_process_group=result['stray_process_group'],
                                  seconds=result['seconds'])), flush=True)
            if result['timed_out']:
                receipt['stop_reason'] = 'test-timeout'
                break
        receipt['source_unchanged'] = sha == git('rev-parse', 'HEAD') and not git('status', '--porcelain')
        receipt['elf_unchanged'] = digest(executable) == elf_hash
        assert receipt['source_unchanged'] and receipt['elf_unchanged'], 'source or ELF drift'
        code = 0 if (len(receipt['tests']) == len(selected)
                     and all(test['accepted'] for test in receipt['tests'])) else 1
        receipt['status'] = 'expectations-satisfied' if code == 0 else 'expectations-failed'
        return code
    except Exception as error:
        receipt.update(status='runner-error', error=f'{type(error).__name__}: {error}')
        code = 2
        return code
    finally:
        receipt.update(exit=code, finished_utc=utc(),
                       test_phase_seconds=(round(time.monotonic() - test_clock_started, 6)
                                           if test_clock_started is not None else 0),
                       unrun_tests=receipt['planned_tests'] - receipt['tests_started'],
                       incomplete_tests=receipt['tests_started'] - len(receipt['tests']))
        try:
            (output / 'receipt.json').write_text(json.dumps(receipt, indent=2) + '\n')
        except OSError as error:
            print(json.dumps(dict(event='receipt-write-failed', original_status=receipt['status'],
                                  original_exit=code, original_error=receipt.get('error'),
                                  error=f'{type(error).__name__}: {error}')),
                  file=sys.stderr, flush=True)
            if code == 0:
                raise
        print(json.dumps(dict(event='receipt', role=args.role, status=receipt['status'], exit=code,
                              source_sha=receipt.get('source_sha'), tests=len(receipt['tests']),
                              unrun_tests=receipt['unrun_tests'], incomplete_tests=receipt['incomplete_tests'],
                              accepted=sum(test['accepted'] for test in receipt['tests']),
                              actual_passed=sum(test['test_passed'] for test in receipt['tests']),
                              accepted_counterexamples=sum(test['accepted'] and test['expected'] == 'assertion-failure'
                                                           for test in receipt['tests']),
                              timeouts=sum(test['timed_out'] for test in receipt['tests']),
                              error=receipt.get('error'))), flush=True)


if __name__ == '__main__':
    raise SystemExit(main())
