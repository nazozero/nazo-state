#!/usr/bin/env python3
"""Run an identical expiry-access oracle against the exact parent and fix."""
import argparse
import ast
import json
import os
from pathlib import Path
import re
import shutil
import signal
import subprocess

from run_gates import BASE, EXPIRY_ACCESS, command, digest, environment, now, save


MEMORY = 'crates/nazo-state-server/src/memory.rs'
ORACLE = 'crates/nazo-state-server/src/embedded/memory_tests.rs'
SOURCE_MANIFEST = 'docs/convergence/source-manifest.json'


def inspect_source_pair(source, parent, candidate):
    def read(ref, path):
        return subprocess.check_output(['git', 'show', f'{ref}:{path}'], cwd=source)

    changed = subprocess.check_output(
        ['git', 'diff', '--name-only', parent, candidate], cwd=source, text=True).splitlines()
    if set(changed) != {MEMORY, SOURCE_MANIFEST}:
        raise RuntimeError(f'product pair contains unexpected changes: {changed}')
    before, after = read(parent, MEMORY), read(candidate, MEMORY)
    expected = before
    for signature in (
        b'    fn expiration(&self, key: &[u8]) -> io::Result<Option<Option<Instant>>> {\n',
        b'    fn ttl(&self, key: &[u8]) -> io::Result<Option<Option<std::time::Duration>>> {\n',
    ):
        if expected.count(signature) != 1:
            raise RuntimeError('Memory method signature is missing or ambiguous')
        expected = expected.replace(signature, signature + b'        let _peek = nazo_state::AccessNoTouch::enter();\n')
    if after != expected:
        raise RuntimeError('product change is not the two declared no-touch scopes')
    if read(parent, ORACLE) != read(candidate, ORACLE):
        raise RuntimeError('common oracle bytes differ')
    return {'changed': changed, 'common_oracle_bytes': len(read(parent, ORACLE)),
            'contract': 'two Memory metadata read scopes only; identical oracle and harness'}


def failure_values(stderr):
    left = re.search(r'^\s*left: (.+)$', stderr, re.MULTILINE)
    right = re.search(r'^\s*right: (.+)$', stderr, re.MULTILINE)
    if not left or not right:
        raise RuntimeError('required assertion values are absent')
    return ast.literal_eval(left[1]), ast.literal_eval(right[1])


def validate_assertion(name, stderr):
    left, right = failure_values(stderr)
    if name == EXPIRY_ACCESS[0]:
        if 'expiry inspection changed LFU access metadata' not in stderr:
            raise RuntimeError('direct read failed outside the declared counter observation')
        labels = [f'{version}/{method}/{expiring}' for version in ('Resp2', 'Resp3')
                  for method in ('expiration', 'ttl') for expiring in ('false', 'true')]
        expected_left = [(label, list(b':6\r\n'), list(b':7\r\n')) for label in labels]
        expected_right = [(label, list(b':5\r\n'), list(b':6\r\n')) for label in labels]
    elif name == EXPIRY_ACCESS[1]:
        if 'ordinary expiration metadata command "TTL" changed LFU' not in stderr:
            raise RuntimeError('ordinary path failed outside the declared TTL observation')
        expected_left, expected_right = list(b':6\r\n'), list(b':5\r\n')
    else:
        if '[[79, 66, 74, 69, 67, 84], [70, 82, 69, 81], [102, 114, 101, 115, 104]]' not in stderr:
            raise RuntimeError('existing mixed test failed at another command')
        expected_left, expected_right = list(b':11\r\n'), list(b':9\r\n')
    if (left, right) != (expected_left, expected_right):
        raise RuntimeError(f'counter values differ from the declared inherited observation: {name}')
    return {'left': left, 'right': right}


def validate_results(directory, role):
    manifest = json.loads((directory / 'manifest.json').read_text())
    expected_overall = role == 'candidate'
    if manifest.get('error') or manifest['passed'] != expected_overall:
        raise RuntimeError(f'{role} overall result is not the declared observation')
    observed = []
    for configuration in ('no-lua', 'all-features'):
        output = directory / configuration
        receipt = json.loads((output / 'receipt.json').read_text())
        if receipt.get('error') or receipt.get('generated_source_error'):
            raise RuntimeError(f'{role}/{configuration} infrastructure or build failure')
        if receipt['passed'] != (role == 'candidate'):
            raise RuntimeError(f'{role}/{configuration} aggregate test result differs')
        if [item['name'] for item in receipt['tests']] != EXPIRY_ACCESS:
            raise RuntimeError(f'{role}/{configuration} exact test selection differs')
        for test in receipt['tests']:
            expected_pass = role == 'candidate' or (
                configuration == 'all-features' and test['name'] == EXPIRY_ACCESS[2])
            log = output / test['command']
            run = json.loads((log / 'command.json').read_text())
            stdout, stderr = (log / 'stdout').read_text(), (log / 'stderr').read_text()
            named = re.findall(r'^test (.+?) \.\.\. (ok|FAILED|ignored)\s*$', stdout, re.MULTILINE)
            status = 'ok' if expected_pass else 'FAILED'
            expected_exit = 0 if expected_pass else 101
            summary = 'test result: ok. 1 passed; 0 failed; 0 ignored;' if expected_pass else (
                'test result: FAILED. 0 passed; 1 failed; 0 ignored;')
            if (test['passed'] != expected_pass or run['exit_code'] != expected_exit
                    or run['timed_out'] or named != [(test['name'], status)]
                    or stdout.count(summary) != 1 or '--exact' not in run['argv']
                    or run['argv'][0] != test['artifact']['executable']):
                raise RuntimeError(f'{role}/{configuration} exact execution differs: {test["name"]}')
            row = {'configuration': configuration, 'test': test['name'], 'passed': expected_pass,
                   'binary_sha256': test['binary_sha256']}
            if not expected_pass:
                row['observed_assertion'] = validate_assertion(test['name'], stderr)
            observed.append(row)
    return observed


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--parent', required=True)
    parser.add_argument('--candidate', required=True)
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--target', type=Path, required=True)
    args = parser.parse_args()
    if any(re.fullmatch(r'[0-9a-f]{40}', value) is None for value in (args.parent, args.candidate)):
        raise RuntimeError('both product identities must be full commit SHAs')
    source = Path(__file__).resolve().parents[3]
    output, target = args.out.resolve(), args.target.resolve()
    output.mkdir(parents=True, exist_ok=False)
    if target.exists():
        raise RuntimeError('target must be new')
    worktrees = output.parent / f'memory-ttl-sources-{os.getpid()}'
    worktrees.mkdir(exist_ok=False)
    report = {'started': now(), 'passed': False, 'parent': args.parent,
              'candidate': args.candidate, 'eager_base': BASE, 'arms': []}
    env, _, _ = environment(target)
    created = []
    try:
        report['source_pair'] = inspect_source_pair(source, args.parent, args.candidate)
        shutil.copyfile(__file__, output / 'compare_expiry_access.py')
        for role, sha in (('parent', args.parent), ('candidate', args.candidate)):
            checkout = worktrees / role
            subprocess.run(['git', 'worktree', 'add', '--detach', str(checkout), sha], cwd=source, check=True)
            created.append(checkout)
            run = command(output, f'{role}-invocation', [
                'python3', str(checkout / 'tools/redis_compat/eager_lua_gate/run_gates.py'),
                '--candidate', sha, '--scope', 'expiry-access',
                '--out', str(output / role), '--target', str(target / role),
            ], checkout, env, timeout=1800)
            expected_exit = 1 if role == 'parent' else 0
            if run['exit_code'] != expected_exit or run['timed_out']:
                raise RuntimeError(f'{role} gate exited outside the declared contract')
            observations = validate_results(output / role, role)
            report['arms'].append({'role': role, 'sha': sha, 'observations': observations})
            save(output / 'comparison.json', report)
        report['passed'] = True
    except BaseException as error:
        report['error'] = repr(error)
        raise
    finally:
        for checkout in reversed(created):
            cleanup = subprocess.run(['git', 'worktree', 'remove', '--force', str(checkout)],
                                     cwd=source, capture_output=True, text=True)
            if cleanup.returncode:
                report.setdefault('cleanup_errors', []).append(cleanup.stderr)
                report['passed'] = False
        report['finished'] = now()
        save(output / 'comparison.json', report)
        inventory = {str(p.relative_to(output)): {'bytes': p.stat().st_size, 'sha256': digest(p)}
                     for p in sorted(output.rglob('*')) if p.is_file() and p != output / 'comparison-inventory.json'}
        save(output / 'comparison-inventory.json', inventory)
    if not report['passed']:
        raise SystemExit(1)


if __name__ == '__main__':
    def terminate(_signum, _frame):
        raise InterruptedError('runner terminated; preserve parent/candidate evidence')
    signal.signal(signal.SIGTERM, terminate)
    main()
