#!/usr/bin/env python3
"""Check frozen non-test service targets; never run product tests or benchmarks."""
import argparse
import hashlib
from collections import deque
import json
import os
from pathlib import Path
import re
import signal
import subprocess
import time


def utc():
    return time.strftime('%Y-%m-%dT%H:%M:%SZ', time.gmtime())


def compile_metadata(command, log, source, env):
    started = time.monotonic()
    with log.open('x') as output:
        child = subprocess.Popen(command, cwd=source, env=env, stdout=output,
                                 stderr=subprocess.STDOUT, start_new_session=True)
        code, timed_out, stray, wait_error = None, False, False, None
        try:
            code = child.wait(timeout=1200)
        except subprocess.TimeoutExpired:
            timed_out = True
        except BaseException as error:
            wait_error = error
        finally:
            cleanup_errors = []
            try:
                try:
                    os.killpg(child.pid, 0)
                except ProcessLookupError:
                    exists = False
                else:
                    exists = True
                stray = code is not None and exists
                if exists:
                    try:
                        os.killpg(child.pid, signal.SIGKILL)
                    except ProcessLookupError:
                        pass
            except OSError as error:
                cleanup_errors.append(f'group cleanup: {error}')
            try:
                code = child.wait(timeout=5)
            except Exception as error:
                cleanup_errors.append(f'direct child wait: {error}')
            if cleanup_errors:
                raise RuntimeError(
                    f'cleanup failed (timeout={timed_out}, exit={code}, stray={stray}): '
                    + '; '.join(cleanup_errors)) from wait_error
        if wait_error is not None:
            raise wait_error
    return dict(exit=code, timed_out=timed_out, stray_process_group=stray,
                seconds=round(time.monotonic() - started, 3), log=log.name)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--source', type=Path, required=True)
    parser.add_argument('--source-sha', required=True)
    parser.add_argument('--case', choices=['all-features', 'minimal', 'lua-only'], required=True)
    parser.add_argument('--selection', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    assert re.fullmatch('[0-9a-f]{40}', args.source_sha)
    source, output = args.source.resolve(), args.output.resolve()
    output.mkdir(parents=True, exist_ok=False)

    def git(*args):
        return subprocess.check_output(['git', *args], cwd=source, text=True).strip()

    receipt = dict(schema='pr158-non-test-metadata-check-v1', started_utc=utc(),
                   requested_source_sha=args.source_sha, case=args.case,
                   tests_run=0, benchmarks_run=0, performance_accepted=False,
                   status='preflight', compiler_started=False)
    code = 2
    try:
        selection_bytes = args.selection.read_bytes()
        selection = json.loads(selection_bytes)
        assert selection['schema'] == 'pr158-lua-typed-selection-v1'
        assert args.source_sha == selection['source_bindings']['candidate'], 'unbound candidate source'
        receipt['selection_sha256'] = hashlib.sha256(selection_bytes).hexdigest()
        assert git('rev-parse', 'HEAD') == args.source_sha, 'source SHA mismatch'
        assert not git('status', '--porcelain'), 'source is dirty'
        receipt.update(source_sha=args.source_sha, source_tree=git('rev-parse', 'HEAD^{tree}'))
        env = os.environ.copy()
        removed = []
        for key in list(env):
            if key.startswith('CARGO_PROFILE_') or key in (
                    'RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS', 'RUSTC', 'RUSTDOC',
                    'RUSTC_WRAPPER', 'RUSTC_WORKSPACE_WRAPPER',
                    'CARGO_BUILD_RUSTC', 'CARGO_BUILD_RUSTC_WRAPPER'):
                removed.append(key)
                del env[key]
        env.update(RUSTFLAGS='-Dwarnings', CARGO_BUILD_JOBS='2', CARGO_INCREMENTAL='0',
                   CARGO_PROFILE_DEV_DEBUG='0', CARGO_PROFILE_DEV_OPT_LEVEL='0',
                   CARGO_TARGET_DIR=str(output / 'target'), CARGO_TERM_COLOR='never')
        receipt['removed_inherited_keys'] = sorted(removed)
        receipt['environment'] = {key: env[key] for key in (
            'RUSTFLAGS', 'CARGO_BUILD_JOBS', 'CARGO_INCREMENTAL',
            'CARGO_PROFILE_DEV_DEBUG', 'CARGO_PROFILE_DEV_OPT_LEVEL', 'CARGO_TARGET_DIR')}
        version = subprocess.check_output(['rustc', '+1.100.0', '--version'],
                                          env=env, text=True).strip()
        assert version.startswith('rustc 1.100.0 '), version
        receipt['rustc'] = version
        receipt['cpu_affinity'] = sorted(os.sched_getaffinity(0))
        command = ['cargo', '+1.100.0', 'check', '--lib', '--bins', '-p',
                   'nazo-state-server', '--locked', '-vv',
                   '--message-format=json-render-diagnostics']
        command += {'all-features': ['--all-features'],
                    'minimal': ['--no-default-features'],
                    'lua-only': ['--no-default-features', '--features', 'lua']}[args.case]
        receipt['command'] = command
        print(json.dumps(dict(event='check-start', case=args.case, source_sha=args.source_sha,
                              source_tree=receipt['source_tree'], command=command,
                              environment=receipt['environment'])), flush=True)
        receipt['compiler_started'] = True
        result = compile_metadata(command, output / 'check.log', source, env)
        receipt['check'] = result
        diagnostics, actual_commands, artifacts, tail = [], [], [], deque(maxlen=12)
        manifest = source / 'crates/nazo-state-server/Cargo.toml'
        for line in (output / 'check.log').open(errors='replace'):
            tail.append(line.rstrip()[-900:])
            try:
                entry = json.loads(line)
            except json.JSONDecodeError:
                if ' --crate-name nazo_state_server ' in line and 'Running ' in line:
                    actual_commands.append(line.rstrip())
                continue
            if (entry.get('reason') == 'compiler-message'
                    and entry.get('message', {}).get('level') in ('error', 'warning')
                    and len(diagnostics) < 8):
                diagnostics.append(entry['message'].get('rendered', '')[:1800])
            if (entry.get('reason') == 'compiler-artifact'
                    and entry.get('manifest_path') == str(manifest)
                    and set(entry.get('target', {}).get('kind', [])).intersection({'lib', 'bin'})):
                artifacts.append({key: entry[key] for key in ('target', 'profile', 'features')})
        receipt.update(diagnostics=diagnostics, actual_service_rustc_commands=actual_commands,
                       service_artifacts=artifacts)
        receipt['source_unchanged'] = (
            git('rev-parse', 'HEAD') == args.source_sha and not git('status', '--porcelain'))
        assert receipt['source_unchanged'], 'source drift'
        code = 0 if result['exit'] == 0 and not result['timed_out'] and not result['stray_process_group'] else 1
        if code == 0:
            kinds = {kind for artifact in artifacts for kind in artifact['target']['kind']}
            assert kinds == {'lib', 'bin'} and len(artifacts) == 2, 'missing service metadata targets'
            assert all(str(a['profile']['opt_level']) == '0'
                       and a['profile']['debuginfo'] == 0 and not a['profile']['test']
                       for a in artifacts), 'unexpected non-test profile'
            assert len(actual_commands) == 2, 'expected two actual non-test service rustc commands'
            for command_line in actual_commands:
                assert '-Dwarnings' in command_line, 'warnings are not errors'
                assert ' --test ' not in command_line, 'unexpected test target'
                emission = re.search(r'--emit=([^\s`]+)', command_line)
                assert emission and 'metadata' in emission[1].split(',')
                assert 'link' not in emission[1].split(','), 'unexpected product link'
        receipt['status'] = 'passed' if code == 0 else 'check-failed'
        if code:
            receipt['failure_tail'] = list(tail)
        print(json.dumps(dict(event='check-result', case=args.case, **result,
                              diagnostics=diagnostics,
                              failure_tail=list(tail) if code and not diagnostics else [])), flush=True)
    except Exception as error:
        receipt.update(status='runner-error', error=f'{type(error).__name__}: {error}')
        code = 2
    finally:
        receipt.update(exit=code, finished_utc=utc())
        try:
            (output / 'receipt.json').write_text(json.dumps(receipt, indent=2) + '\n')
        except OSError as error:
            print(json.dumps(dict(event='receipt-write-failed', original_status=receipt['status'],
                                  original_exit=code, original_error=receipt.get('error'),
                                  error=str(error))), flush=True)
            code = code or 2
        print(json.dumps(dict(event='receipt', case=args.case, status=receipt['status'],
                              exit=code, source_sha=receipt.get('source_sha'),
                              error=receipt.get('error'), tests_run=0, benchmarks_run=0)), flush=True)
    return code


if __name__ == '__main__':
    raise SystemExit(main())
