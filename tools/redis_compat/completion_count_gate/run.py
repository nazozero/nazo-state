#!/usr/bin/env python3
"""Execute the common public completion oracle on two immutable full builds."""
import argparse
import ast
import hashlib
import json
import os
from pathlib import Path
import re
import shlex
import shutil
import signal
import subprocess
import tomllib

from common import (command, digest, environment, now, read_artifacts,
                    require_command, retain_generated_sources, save)


BASE = '1267f6822fb2c9bfd1eaec2fa6718b7966be413a'
SERVER = 'nazo-state-server'
REACTOR = 'crates/nazo-state-server/src/reactor.rs'
MANIFEST = 'docs/convergence/source-manifest.json'
TESTS = {
    'tcp': 'protocol::lua_completions::eager_completion_ownership_preserves_normal_tcp_replies_and_reopen',
    'lua_runtime': 'completion_owner_change_keeps_public_embedded_storage_and_functions',
}
CORE_FEATURES = {'fixed-clock', 'persistence', 'json', 'search', 'key-watch',
                 'vector', 'timeseries', 'probabilistic'}


def exact_test_passed(name, result, stdout):
    named = re.findall(r'^test (.+?) \.\.\. (ok|FAILED|ignored)\s*$', stdout, re.MULTILINE)
    summaries = re.findall(r'^test result: ok\. 1 passed; 0 failed; 0 ignored;.*$', stdout, re.MULTILINE)
    all_summaries = re.findall(r'^test result:.*$', stdout, re.MULTILINE)
    running = re.findall(r'^running (\d+) tests?\s*$', stdout, re.MULTILINE)
    return (result['exit_code'] == 0 and not result['timed_out']
            and named == [(name, 'ok')] and len(summaries) == 1
            and len(all_summaries) == 1 and running == ['1'])


def check_common_provenance(directory):
    record = json.loads((directory / 'common-provenance.json').read_text())
    raw = (directory / 'common.py').read_text()
    lines = raw.splitlines(keepends=True)
    functions = {node.name: ''.join(lines[node.lineno - 1:node.end_lineno]).encode()
                 for node in ast.parse(raw).body if isinstance(node, ast.FunctionDef)}
    for name, expected in record['copied_functions'].items():
        if name not in functions or hashlib.sha256(functions[name]).hexdigest() != expected:
            raise RuntimeError(f'audited common function changed: {name}')
    return record


def checked_source_pair(source, parent, candidate):
    def get(ref, path):
        return subprocess.check_output(['git', 'show', f'{ref}:{path}'], cwd=source)

    changed = subprocess.check_output(['git', 'diff', '--name-only', parent, candidate],
                                      cwd=source, text=True).splitlines()
    parents = subprocess.check_output(['git', 'show', '-s', '--format=%P', candidate],
                                      cwd=source, text=True).split()
    if parents != [parent]:
        raise RuntimeError('candidate must directly follow the common oracle parent')
    if set(changed) != {REACTOR, MANIFEST}:
        raise RuntimeError(f'parent/candidate changes are not reactor plus manifest: {changed}')
    baseline = get(BASE, REACTOR)
    if get(parent, REACTOR) != baseline:
        raise RuntimeError('common parent reactor differs from the exact eager base')
    differences = subprocess.check_output(
        ['git', 'diff', '--name-only', BASE, parent, '--', 'src', 'crates', 'Cargo.toml', 'Cargo.lock'],
        cwd=source, text=True,
    ).splitlines()
    if any(path.startswith('src/') or '/src/' in path
           or path.endswith(('Cargo.toml', 'Cargo.lock')) for path in differences):
        raise RuntimeError('common oracle parent changes product source or dependencies')
    identities = {}
    for path in (
        'crates/nazo-state-server/tests/protocol/lua_completions.rs',
        'crates/nazo-state-server/tests/protocol/mod.rs',
        'crates/nazo-state-server/tests/lua_runtime.rs',
        'tools/redis_compat/prove_completion_count.py',
        'tools/redis_compat/completion_count_gate/common.py',
        'tools/redis_compat/completion_count_gate/run.py',
        'tools/redis_compat/completion_count_gate/common-provenance.json',
        '.github/workflows/d-completion-count-correctness.yml',
    ):
        left, right = get(parent, path), get(candidate, path)
        if left != right:
            raise RuntimeError(f'common oracle or harness differs: {path}')
        identities[path] = {'bytes': len(left), 'sha256': hashlib.sha256(left).hexdigest()}
    return {'changed_files': changed, 'common_inputs': identities,
            'parent_reactor_sha256': hashlib.sha256(baseline).hexdigest()}


def retain_sources(source, output):
    tracked = subprocess.check_output(['git', 'ls-files', '-z'], cwd=source).split(b'\0')
    selected = []
    for value in tracked:
        if not value:
            continue
        rel = Path(value.decode())
        text = str(rel)
        if (text in {'Cargo.toml', 'Cargo.lock', MANIFEST,
                     'tools/redis_compat/prove_completion_count.py',
                     '.github/workflows/d-completion-count-correctness.yml',
                     'docs/convergence/lua-completion-count-study.md'}
                or (rel.parts[0] in {'src', 'crates'} and rel.suffix in {'.rs', '.toml', '.json'})
                or text.startswith('tools/redis_compat/completion_count_gate/')):
            selected.append(rel)
    receipt = {}
    for relative in sorted(selected):
        path = source / relative
        destination = output / 'source' / relative
        destination.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(path, destination)
        receipt[str(relative)] = {'bytes': path.stat().st_size, 'sha256': digest(path)}
        if digest(destination) != receipt[str(relative)]['sha256']:
            raise RuntimeError(f'source retention differs: {relative}')
    save(output / 'sources.json', receipt)
    return receipt


def compiler_commands(stderr):
    result = []
    for line in Path(stderr).read_text().splitlines():
        if 'Running `' in line and '--crate-name ' in line:
            raw = line.split('Running `', 1)[1].rsplit('`', 1)[0]
            result.append(shlex.split(raw))
    return result


def crate_name(words):
    index = words.index('--crate-name')
    return words[index + 1]


def cfg_features(words):
    return {word.removeprefix('feature="').removesuffix('"') for index, word in enumerate(words)
            if index and words[index - 1] == '--cfg' and word.startswith('feature="')}


def binary_identity(path, target):
    path = Path(path)
    path.resolve().relative_to(target.resolve())
    with path.open('rb') as handle:
        if handle.read(4) != b'\x7fELF':
            raise RuntimeError(f'expected an actual Linux ELF: {path}')
    return {'path': str(path), 'resolved_path': str(path.resolve()),
            'bytes': path.stat().st_size, 'sha256': digest(path)}


def validate_build(source, output, target):
    metadata = json.loads((output / 'metadata/stdout').read_text())
    names = {package['id']: package['name'] for package in metadata['packages']}
    artifacts = read_artifacts(output / 'build/stdout')
    save(output / 'cargo-artifacts.json', artifacts)
    expected = set(tomllib.loads((source / 'crates/nazo-state-server/Cargo.toml').read_text())['features'])
    server = [item for item in artifacts if names.get(item['package_id']) == SERVER]
    if not server or any(set(item['features']) != expected for item in server):
        raise RuntimeError('actual server features are not the complete declared set')
    for package, features in [('nazo-state', CORE_FEATURES), ('omnilua', {'coroutine', 'debug'}),
                              ('lua-stdlib', {'coroutine', 'debug'})]:
        found = [item for item in artifacts if names.get(item['package_id']) == package
                 and 'custom-build' not in item['target']['kind']]
        if not found or any(set(item['features']) != features for item in found):
            raise RuntimeError(f'actual dependency features differ: {package}')
    for item in server:
        if 'custom-build' in item['target']['kind']:
            continue
        profile = item['profile']
        if (str(profile['opt_level']) != '0' or str(profile['debuginfo']) != '1'
                or not profile['debug_assertions'] or not profile['overflow_checks']):
            raise RuntimeError(f'actual server profile differs: {profile}')
    libraries = [item for item in server if 'lib' in item['target']['kind'] and not item['profile']['test']]
    binaries = [item for item in server if item.get('executable') and 'bin' in item['target']['kind']
                and not item['profile']['test']]
    if len(libraries) != 1 or len(binaries) != 1:
        raise RuntimeError('the ordinary library and actual server executable must both exist')
    binary = binary_identity(binaries[0]['executable'], target)
    commands = compiler_commands(output / 'build/stderr')
    selected = [words for words in commands if crate_name(words) in {'nazo_state_server', *TESTS}]
    if not selected:
        raise RuntimeError('actual compiler commands are missing')
    for words in selected:
        if not {'-Clto=off', '-Ccodegen-units=128', '-Dwarnings'}.issubset(words):
            raise RuntimeError('actual compile codegen/warning flags differ')
        if cfg_features(words) != expected:
            raise RuntimeError('actual rustc feature flags differ from the complete set')
    compiled_kinds = {('test' if '--test' in words else 'ordinary', crate_name(words)) for words in selected}
    if not {('ordinary', 'nazo_state_server'), ('test', 'tcp'), ('test', 'lua_runtime')}.issubset(compiled_kinds):
        raise RuntimeError('ordinary and both exact test compilations must be recorded')
    bindings = []
    for words in selected:
        if crate_name(words) not in TESTS:
            continue
        binding = [word.split('=', 1)[1] for word in words
                   if word.startswith('CARGO_BIN_EXE_nazo-state-server=')]
        if len(binding) != 1:
            raise RuntimeError('test executable lacks its actual server binary binding')
        identity = binary_identity(binding[0], target)
        if identity['sha256'] != binary['sha256']:
            raise RuntimeError('CARGO_BIN_EXE points to a different server ELF')
        bindings.append({'test_target': crate_name(words), 'server': identity})
    if {item['test_target'] for item in bindings} != set(TESTS):
        raise RuntimeError('both public targets must bind the frozen server binary')
    save(output / 'actual-compiler-commands.json', selected)
    result = {'server_artifacts': server, 'server_binary': binary, 'test_server_bindings': bindings,
              'full_features': sorted(expected), 'core_features': sorted(CORE_FEATURES)}
    save(output / 'build-identity.json', result)
    return server, result


def run_arm(source, sha, output, target):
    output.mkdir(parents=True, exist_ok=False)
    env, settings, removed = environment(target)
    receipt = {'started': now(), 'passed': False, 'sha': sha, 'tests': [],
               'environment': settings, 'removed_environment_names': removed,
               'profile_scope': 'full-feature O0 correctness only; not ThinLTO or performance'}
    retained = None
    try:
        require_command(output, 'identity', ['git', 'rev-parse', 'HEAD'], source, env, timeout=60)
        if (output / 'identity/stdout').read_text().strip() != sha:
            raise RuntimeError('worktree does not match its immutable source identity')
        require_command(output, 'tree', ['git', 'show', '-s', '--format=%H %T %P', 'HEAD'], source, env, timeout=60)
        require_command(output, 'source-manifest', ['python3', 'tools/source_manifest.py', 'check'], source, env, timeout=60)
        require_command(output, 'rustc', ['rustc', '+1.100.0', '-vV'], source, env, timeout=60)
        require_command(output, 'cargo', ['cargo', '+1.100.0', '-Vv'], source, env, timeout=60)
        retained = retain_sources(source, output)
        options = ['--manifest-path', str(source / 'crates/nazo-state-server/Cargo.toml'),
                   '-p', SERVER, '--all-features', '--locked']
        require_command(output, 'normal-tree', ['cargo', '+1.100.0', 'tree', *options,
                        '--edges', 'normal', '--prefix', 'none', '--format', '{p}'], source, env)
        # This metadata is package-id/name lookup, not compiled-feature proof.
        require_command(output, 'metadata', ['cargo', '+1.100.0', 'metadata', '--manifest-path',
                        str(source / 'Cargo.toml'), '--format-version', '1', '--locked'], source, env)
        require_command(output, 'build', ['cargo', '+1.100.0', 'test', *options,
                        '--test', 'tcp', '--test', 'lua_runtime', '--no-run',
                        '--message-format=json-render-diagnostics', '-vv'], source, env, timeout=1500)
        artifacts, identity = validate_build(source, output, target)
        receipt['build'] = identity
        for index, (target_name, test_name) in enumerate(TESTS.items(), 1):
            found = [item for item in artifacts if item.get('executable')
                     and item['target']['name'] == target_name and item['profile']['test']]
            if len(found) != 1:
                raise RuntimeError(f'exactly one executable required for {target_name}')
            artifact = found[0]
            binary = binary_identity(artifact['executable'], target)
            require_command(output, f'list-{index}', [binary['path'], '--list', '--format', 'terse'],
                            source, env, timeout=60)
            listing = (output / f'list-{index}/stdout').read_text().splitlines()
            if listing.count(test_name + ': test') != 1:
                raise RuntimeError(f'exact test name is missing or duplicated: {test_name}')
            label = f'test-{index}'
            result = command(output, label, [binary['path'], test_name, '--exact', '--nocapture',
                             '--test-threads=1', '--color=never'], source, env, timeout=90)
            stdout = (output / label / 'stdout').read_text()
            passed = exact_test_passed(test_name, result, stdout)
            if digest(binary['path']) != binary['sha256'] or digest(identity['server_binary']['path']) != identity['server_binary']['sha256']:
                raise RuntimeError('executed test or server ELF changed during the gate')
            receipt['tests'].append({'name': test_name, 'target': target_name, 'passed': passed,
                                     'command': label, 'elf': binary, 'artifact': artifact})
            save(output / 'receipt.json', receipt)
        receipt['passed'] = len(receipt['tests']) == len(TESTS) and all(item['passed'] for item in receipt['tests'])
        if any(digest(source / path) != value['sha256'] for path, value in retained.items()):
            raise RuntimeError('source changed during the build or execution')
    except Exception as error:
        receipt['error'] = repr(error)
        receipt['passed'] = False
        if isinstance(error, InterruptedError):
            raise
    finally:
        try:
            generated, directories = retain_generated_sources(output, target, receipt['passed'])
            receipt['generated_sources'] = generated
            receipt['generated_out_dirs'] = directories
        except Exception as error:
            receipt['generated_source_error'] = repr(error)
            receipt['passed'] = False
        receipt['finished'] = now()
        save(output / 'receipt.json', receipt)
    return receipt


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--parent', required=True)
    parser.add_argument('--candidate', required=True)
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--target', type=Path, required=True)
    args = parser.parse_args()
    if any(re.fullmatch(r'[0-9a-f]{40}', value) is None for value in (args.parent, args.candidate)):
        raise RuntimeError('parent and candidate must be exact commit SHA values')
    source = Path(__file__).resolve().parents[3]
    output, target = args.out.resolve(), args.target.resolve()
    output.mkdir(parents=True, exist_ok=False)
    if target.exists():
        raise RuntimeError('the isolated target directory must be new')
    worktrees = output.parent / f'completion-count-worktrees-{os.getpid()}'
    worktrees.mkdir(exist_ok=False)
    report = {'started': now(), 'passed': False, 'parent': args.parent, 'candidate': args.candidate,
              'base': BASE, 'arms': [], 'scope': 'two common public exact tests per immutable full build'}
    env, _, _ = environment(target)
    created = []
    try:
        report['common_provenance'] = check_common_provenance(Path(__file__).resolve().parent)
        require_command(output, 'controller-head', ['git', 'rev-parse', 'HEAD'], source, env, timeout=60)
        if (output / 'controller-head/stdout').read_text().strip() != args.candidate:
            raise RuntimeError('controller checkout must be the requested candidate')
        require_command(output, 'controller-status', ['git', 'status', '--porcelain', '--untracked-files=all'],
                        source, env, timeout=60)
        if (output / 'controller-status/stdout').read_text().strip():
            raise RuntimeError('controller checkout must be clean before source proof')
        report['source_pair'] = checked_source_pair(source, args.parent, args.candidate)
        require_command(output, 'source-proof', ['python3', 'tools/redis_compat/prove_completion_count.py',
                        '--out', str(output / 'source-proof.json')], source, env, timeout=60)
        for role, sha in [('parent', args.parent), ('candidate', args.candidate)]:
            checkout = worktrees / role
            require_command(output, f'{role}-checkout', ['git', 'worktree', 'add', '--detach', str(checkout), sha],
                            source, env, timeout=60)
            created.append(checkout)
            result = run_arm(checkout, sha, output / role, target / role)
            report['arms'].append({'role': role, 'sha': sha, 'passed': result['passed'],
                                   'executed_tests': len(result['tests'])})
            save(output / 'comparison.json', report)
        report['passed'] = len(report['arms']) == 2 and all(item['passed'] for item in report['arms'])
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
        inventory = {str(path.relative_to(output)): {'bytes': path.stat().st_size, 'sha256': digest(path)}
                     for path in sorted(output.rglob('*')) if path.is_file() and path != output / 'inventory.json'}
        save(output / 'inventory.json', inventory)
    if not report['passed']:
        raise SystemExit(1)


if __name__ == '__main__':
    def terminate(_signum, _frame):
        raise InterruptedError('runner stopped; retain partial common-oracle evidence')
    signal.signal(signal.SIGTERM, terminate)
    main()
