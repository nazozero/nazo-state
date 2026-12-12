#!/usr/bin/env python3
"""The Stats owner common-oracle pair, once, before both performance jobs (O0)."""
import argparse
import json
import os
from pathlib import Path
import re
import signal
import subprocess
import traceback

import run as shared

CAPABILITIES = {'lua', 'replication', 'cluster', 'sentinel', 'vector', 'timeseries',
                'probabilistic', 'json', 'search'}


def outcome(text, names, expected_failure):
    rows = re.findall(r'^test (\S+) \.\.\. (ok|FAILED|ignored)\s*$', text, re.M)
    if len(rows) != len(names) or {name for name, _ in rows} != set(names):
        raise ValueError('missing, duplicate or unexpected actual test result')
    if any(status == 'ignored' for _, status in rows):
        raise ValueError('ignored tests cannot satisfy the common oracle')
    failures = [name for name, status in rows if status != 'ok']
    if failures != ([expected_failure] if expected_failure else []):
        raise ValueError('unexpected common oracle outcome: ' + repr(failures))
    return dict(tests=len(rows), passed=sum(status == 'ok' for _, status in rows),
                expected_failures=failures, ignored=0)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--work', type=Path, required=True)
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=False)
    args.work.mkdir(parents=True, exist_ok=False)
    value = shared.config()
    receipt = dict(status='running', profile='O0/debug0 correctness only; not default release performance',
                   pairs_sha256=shared.digest(shared.HERE / 'pairs.json'), results=[])
    env = os.environ.copy()
    for key in list(env):
        if key.startswith(('CARGO_', 'NAZO_')) or 'RUSTFLAGS' in key or key in (
                'RUSTC_WRAPPER', 'RUSTC_WORKSPACE_WRAPPER', 'RUSTC_BOOTSTRAP', 'RUSTC', 'RUSTDOC'):
            env.pop(key)
    env.update(RUSTUP_TOOLCHAIN='1.100.0', CARGO_BUILD_JOBS='2', CARGO_INCREMENTAL='0',
               CARGO_PROFILE_DEV_OPT_LEVEL='0', CARGO_PROFILE_TEST_OPT_LEVEL='0',
               CARGO_PROFILE_DEV_DEBUG='0', CARGO_PROFILE_TEST_DEBUG='0', CARGO_TERM_COLOR='never',
               CARGO_TARGET_DIR=str(args.work / 'target'), CARGO_HOME=str(args.work / 'cargo-home'),
               NAZO_TEST_DATA_ROOT=str(args.work / 'data'))
    checkout = args.work / 'measured'

    def command(label, argv, *, expected=0, cwd=checkout):
        base = args.output / label
        process, timed_out = None, False
        try:
            with base.with_suffix('.stdout').open('wb') as out, base.with_suffix('.stderr').open('wb') as err:
                process = subprocess.Popen([str(a) for a in argv], cwd=cwd, env=env, stdout=out, stderr=err,
                                           start_new_session=True)
                process.wait(timeout=3600 if label.endswith('-build') else 600)
        except subprocess.TimeoutExpired:
            timed_out = True
            raise
        finally:
            if process is not None and process.poll() is None:
                os.killpg(process.pid, signal.SIGKILL)
                process.wait()
            shared.save(base.with_suffix('.json'), dict(command=[str(a) for a in argv], cwd=str(cwd),
                        exit=process.returncode if process else None, expected_exit=expected, timeout=timed_out,
                        stdout_sha256=shared.digest(base.with_suffix('.stdout')),
                        stderr_sha256=shared.digest(base.with_suffix('.stderr'))))
        if process.returncode != expected:
            raise RuntimeError(f'{label}: exit {process.returncode}, expected {expected}; original logs retained')
        return base.with_suffix('.stdout').read_text()

    def build(label, target):
        selector = ['--lib'] if target == 'lib' else ['--test', target]
        text = command(label + '-build', ['cargo', 'test', '--locked', '--no-run', '--verbose',
                       '--message-format=json-render-diagnostics', '-p', 'nazo-state-server', *selector])
        artifacts = [json.loads(line) for line in text.splitlines() if line.startswith('{')]
        name = 'nazo_state_server' if target == 'lib' else target
        matches = [r for r in artifacts if r.get('reason') == 'compiler-artifact'
                   and r['target']['name'] == name and r.get('executable') and r['profile']['test']]
        if len(matches) != 1:
            raise RuntimeError('expected one actual test ELF: ' + name)
        artifact = matches[0]
        if artifact['profile']['opt_level'] != '0' or artifact['profile']['debuginfo'] != 0:
            raise RuntimeError('unexpected actual correctness build profile')
        if not CAPABILITIES <= set(artifact['features']):
            raise RuntimeError('actual correctness build lacks a default capability')
        binary = Path(artifact['executable'])
        return binary, dict(artifact=artifact, sha256=shared.digest(binary), bytes=binary.stat().st_size,
                            payload_retained=False)

    def execute(label, binary, prefix, count, failure=None, *, show_output=False):
        filters = [prefix] if prefix else []
        listing = command(label + '-list', [binary, *filters, '--list'])
        names = re.findall(r'^(\S+): test$', listing, re.M)
        if len(names) != count:
            raise RuntimeError(f'{label}: listed {len(names)}, expected {count}')
        argv = [binary, *filters, '--test-threads=1', '--color', 'never']
        if show_output:
            argv.append('--show-output')
        text = command(label + '-run', argv,
                       expected=101 if failure else 0)
        if show_output:
            print('COMMON_ORACLE_STDOUT ' + label, flush=True)
            print(text, end='' if text.endswith('\n') else '\n', flush=True)
        return outcome(text, names, failure)

    code = 2
    try:
        shared.resolve(value)
        receipt['sources'] = shared.sources(value)
        receipt['rustc'] = command('rustc', ['rustc', '-Vv'], cwd=shared.ROOT)
        if not receipt['rustc'].startswith('rustc 1.100.0 '):
            raise RuntimeError('Rust 1.100.0 required')
        receipt['environment'] = {k: v for k, v in env.items() if k.startswith(('CARGO_', 'RUSTUP_', 'NAZO_'))}
        shared.git('worktree', 'add', '--detach', str(checkout), value['pairs'][0]['baseline'])
        for pair in value['pairs']:
            for role in ('baseline', 'candidate'):
                label = pair['id'] + '-' + role
                shared.git('checkout', '--detach', pair[role], cwd=checkout)
                before = dict(sha=shared.git('rev-parse', 'HEAD', cwd=checkout),
                              tree=shared.git('rev-parse', 'HEAD^{tree}', cwd=checkout),
                              dirty=shared.git('status', '--porcelain', cwd=checkout))
                if before['dirty'] or before['sha'] != pair[role]:
                    raise RuntimeError('unfrozen oracle source checkout')
                command(label + '-clean', ['cargo', 'clean', '-p', 'nazo-state-server', '-p', 'nazo-state'])
                binary, identity = build(label, 'lib')
                result = execute(label, binary, pair['oracle_filter'], pair['oracle_count'],
                                 pair['baseline_failure'] if role == 'baseline' else None, show_output=True)
                row = dict(pair=pair['id'], role=role, source_before=before, binary=identity, result=result)
                if role == 'candidate':
                    integration, integration_identity = build(label + '-integration', 'client_tracking')
                    row['integration'] = dict(binary=integration_identity,
                        result=execute(label + '-integration', integration, '', 2))
                row['source_after'] = dict(sha=shared.git('rev-parse', 'HEAD', cwd=checkout),
                                          tree=shared.git('rev-parse', 'HEAD^{tree}', cwd=checkout),
                                          dirty=shared.git('status', '--porcelain', cwd=checkout))
                if row['source_after'] != before or shared.digest(binary) != identity['sha256']:
                    raise RuntimeError('source or tested ELF changed during the common oracle')
                receipt['results'].append(row)
                shared.save(args.output / 'receipt.json', receipt)
                print(json.dumps(dict(label=label, **result, integration=row.get('integration', {}).get('result'))), flush=True)
        receipt['status'] = 'passed'
        code = 0
    except BaseException as error:
        receipt.update(status='failed', error=repr(error))
        (args.output / 'failure.txt').write_text(traceback.format_exc())
        print(traceback.format_exc(), flush=True)
    finally:
        shared.save(args.output / 'receipt.json', receipt)
    if code == 0 and os.environ.get('GITHUB_OUTPUT'):
        with open(os.environ['GITHUB_OUTPUT'], 'a') as stream:
            print('receipt_sha256=' + shared.digest(args.output / 'receipt.json'), file=stream)
            print('config_sha256=' + receipt['pairs_sha256'], file=stream)
    return code


if __name__ == '__main__':
    raise SystemExit(main())
