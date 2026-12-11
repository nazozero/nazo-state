#!/usr/bin/env python3
"""Execute only the paired argument oracles and original string-view unit tests."""
import argparse
from collections import Counter
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import signal
import subprocess
import tomllib


PUBLIC = [
    'lua_command_arguments_preserve_binary_aliases_numbers_and_atomic_errors',
    'lua_command_arguments_cannot_escape_the_existing_memory_budget',
]
PRIVATE = [
    'string_view_tests::string_view_survives_collection_and_nested_heap_activation',
    'string_view_tests::string_view_keeps_native_copy_charged_and_releases_it_after_quota_failure',
    'string_view_tests::string_view_restores_heap_and_root_after_host_unwind',
]
TEST_SOURCE = 'crates/nazo-state-server/tests/lua_runtime.rs'
TEST_SHA256 = '933084c54778597c46f5b61b98cc78a138c89c066f2b094d55c687c94e0362e4'
STRING_TEST_SHA256 = '68fe9c8652e6db93e1db3b73509364be318901cb9e33f6c020e18b2b8be017e7'


def now():
    return datetime.now(timezone.utc).isoformat()


def digest(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def write_json(path, value):
    Path(path).write_text(json.dumps(value, indent=2, sort_keys=True) + '\n')


def command(output, name, argv, cwd, env, timeout=1800):
    directory = output / name
    directory.mkdir(parents=True, exist_ok=False)
    record = dict(argv=[str(x) for x in argv], cwd=str(cwd), started=now(),
                  timeout_seconds=timeout, timed_out=False, exit_code=None)
    write_json(directory / 'command.json', record)
    process = None
    try:
        with (directory / 'stdout').open('w') as stdout, (directory / 'stderr').open('w') as stderr:
            process = subprocess.Popen(record['argv'], cwd=cwd, env=env, stdout=stdout,
                                       stderr=stderr, text=True, start_new_session=True)
            try:
                record['exit_code'] = process.wait(timeout=timeout)
            except subprocess.TimeoutExpired:
                record['timed_out'] = True
                raise
    except BaseException as error:
        record['error'] = repr(error)
        if process is not None:
            for sig in (signal.SIGTERM, signal.SIGKILL):
                try:
                    os.killpg(process.pid, sig)
                except ProcessLookupError:
                    break
                if sig == signal.SIGTERM:
                    try:
                        process.wait(timeout=2)
                    except subprocess.TimeoutExpired:
                        pass
            process.wait()
            record['exit_code'] = process.returncode
        raise
    finally:
        record['finished'] = now()
        for name in ('stdout', 'stderr'):
            if (directory / name).exists():
                record[name + '_sha256'] = digest(directory / name)
        write_json(directory / 'command.json', record)
    return record


def require_command(*args, **kwargs):
    result = command(*args, **kwargs)
    if result['exit_code'] != 0:
        raise RuntimeError(f"command exited {result['exit_code']}: {result['argv']}")
    return result


def clean_environment(target, release):
    env = os.environ.copy()
    removed = []
    for name in list(env):
        if name.startswith('CARGO_PROFILE_') or name in {
            'RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS', 'RUSTC_WRAPPER',
            'RUSTC_WORKSPACE_WRAPPER', 'CARGO_TARGET_DIR', 'RUSTC', 'RUSTDOC', 'CARGO',
        }:
            removed.append(name)
            env.pop(name)
    settings = dict(CARGO_BUILD_JOBS='2', CARGO_INCREMENTAL='0',
                    CARGO_TARGET_DIR=str(target), CARGO_TERM_COLOR='never',
                    RUST_BACKTRACE='1')
    for profile in ('DEV', 'TEST', 'RELEASE'):
        prefix = 'CARGO_PROFILE_' + profile + '_'
        settings.update({prefix + 'OPT_LEVEL': '3' if release else '0',
                         prefix + 'LTO': 'off', prefix + 'DEBUG': '0' if release else '1',
                         prefix + 'CODEGEN_UNITS': '128',
                         prefix + 'DEBUG_ASSERTIONS': 'false' if release else 'true'})
    env.update(settings)
    return env, settings, sorted(removed)


def retain_sources(source, output):
    paths = {source / 'Cargo.toml', source / 'Cargo.lock', source / TEST_SOURCE,
             source / 'crates/nazo-state-server/Cargo.toml',
             source / 'crates/nazo-state-server/src/script.rs'}
    for crate in source.glob('crates/nazo-lua-*'):
        paths.add(crate / 'Cargo.toml')
        paths.update((crate / 'src').rglob('*.rs'))
    paths.update((source / 'crates/nazo-state-server/src/script').rglob('*.rs'))
    retained = {}
    for path in sorted(paths):
        relative = path.relative_to(source)
        destination = output / 'original-source' / relative
        destination.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(path, destination)
        retained[str(relative)] = dict(sha256=digest(path), bytes=path.stat().st_size)
        if digest(destination) != retained[str(relative)]['sha256']:
            raise RuntimeError(f'source copy mismatch: {path}')
    write_json(output / 'sources.json', retained)
    return retained


def build_and_test(source, output, target, manifest, private=False):
    output.mkdir(parents=True, exist_ok=False)
    retained = retain_sources(source, output)
    receipt = dict(started=now(), passed=False, expected_tests=PRIVATE if private else PUBLIC,
                   original_source=retained, scope='correctness only; no performance claim')
    env, settings, removed = clean_environment(target, private)
    receipt.update(environment=settings, removed_environment_names=removed)
    write_json(output / 'receipt.json', receipt)
    try:
        cargo = ['cargo', '+1.100.0']
        options = ['--manifest-path', str(manifest), '--locked']
        if private:
            options += ['--no-default-features', '--features', 'coroutine,debug']
        else:
            options += ['--all-features']
        require_command(output, 'metadata', cargo + ['metadata', *options, '--format-version', '1'], source, env)
        metadata = json.loads((output / 'metadata/stdout').read_text())
        names = {package['id']: package['name'] for package in metadata['packages']}
        active = {names[node['id']]: node['features'] for node in metadata['resolve']['nodes']}
        for name in ('omnilua', 'lua-stdlib'):
            if set(active[name]) != {'coroutine', 'debug'}:
                raise RuntimeError(f'unexpected active {name} features: {active[name]}')
        receipt['metadata_features'] = active
        selectors = ['--release', '--lib'] if private else ['-p', 'nazo-state-server', '--test', 'lua_runtime']
        require_command(output, 'build', cargo + ['test', *options, *selectors,
                         '--no-run', '--message-format=json-render-diagnostics'], source, env)
        artifacts = [json.loads(line) for line in (output / 'build/stdout').read_text().splitlines()
                     if line.startswith('{')]
        artifacts = [item for item in artifacts if item.get('reason') == 'compiler-artifact']
        write_json(output / 'cargo-artifacts.json', artifacts)
        for name in ('omnilua', 'lua-stdlib'):
            found = [item for item in artifacts if names.get(item['package_id']) == name]
            if not found or any(set(item['features']) != {'coroutine', 'debug'} for item in found):
                raise RuntimeError(f'actual compiler artifact features mismatch: {name}')
        expected_target = 'omnilua' if private else 'lua_runtime'
        tests = [item for item in artifacts if item.get('executable')
                 and item['target']['name'] == expected_target and item['profile']['test']]
        if len(tests) != 1:
            raise RuntimeError(f'expected one test executable, got {len(tests)}')
        artifact = tests[0]
        profile = artifact['profile']
        if str(profile['opt_level']) != ('3' if private else '0') or profile['debug_assertions'] != (not private):
            raise RuntimeError(f'actual test profile differs from the protocol: {profile}')
        if not private:
            features = set(tomllib.loads((source / 'crates/nazo-state-server/Cargo.toml').read_text())['features'])
            if set(artifact['features']) != features:
                raise RuntimeError(f'incomplete service feature set: {artifact["features"]}')
        binary = Path(artifact['executable'])
        binary_sha = digest(binary)
        receipt.update(test_artifact=artifact, binary_sha256=binary_sha, tests=[])
        for ordinal, test in enumerate(receipt['expected_tests']):
            name = f'test-{ordinal + 1}'
            result = command(output, name, [binary, test, '--exact', '--nocapture',
                              '--test-threads=1', '--color=never'], source, env, timeout=180)
            text = (output / name / 'stdout').read_text()
            results = re.findall(r'^test (.+?) \.\.\. (ok|FAILED|ignored)\s*$', text, re.MULTILINE)
            passed = (result['exit_code'] == 0 and Counter(item[0] for item in results) == Counter([test])
                      and all(item[1] == 'ok' for item in results)
                      and len(re.findall(r'^test result: ok\. 1 passed; 0 failed; 0 ignored;', text, re.MULTILINE)) == 1
                      and digest(binary) == binary_sha)
            receipt['tests'].append(dict(name=test, passed=passed, observed=results,
                                         command=name, binary_unchanged=digest(binary) == binary_sha))
            write_json(output / 'receipt.json', receipt)
        if not all(item['passed'] for item in receipt['tests']):
            raise RuntimeError('one or more exact named tests did not pass')
        if any(digest(source / name) != item['sha256'] for name, item in retained.items()):
            raise RuntimeError('original source changed during the gate')
        receipt.update(passed=True, source_unchanged=True)
        return receipt
    except BaseException as error:
        receipt['error'] = repr(error)
        raise
    finally:
        receipt['finished'] = now()
        write_json(output / 'receipt.json', receipt)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--repository', type=Path, required=True)
    parser.add_argument('--parent', required=True)
    parser.add_argument('--candidate', required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    def interrupted(signum, _frame):
        raise InterruptedError(f'interrupted by signal {signum}')
    signal.signal(signal.SIGTERM, interrupted)
    repository, output = args.repository.resolve(), args.output.resolve()
    output.mkdir(parents=True, exist_ok=False)
    manifest = dict(schema='pr158.lua-borrowed-gates.v1', started=now(), passed=False,
                    parent=args.parent, candidate=args.candidate, stages=[],
                    public_tests=PUBLIC, private_tests=PRIVATE,
                    scope='paired full-capability service O0; candidate original runtime O3; correctness only')
    env = os.environ.copy()
    here = Path(__file__).resolve().parent
    write_json(output / 'manifest.json', manifest)
    try:
        for sha in (args.parent, args.candidate):
            if re.fullmatch(r'[0-9a-f]{40}', sha) is None:
                raise RuntimeError(f'expected a full commit SHA, got {sha!r}')
        require_command(output, 'candidate-head', ['git', 'rev-parse', 'HEAD'], repository, env, timeout=30)
        if (output / 'candidate-head/stdout').read_text().strip() != args.candidate:
            raise RuntimeError('candidate checkout differs from the requested identity')
        require_command(output, 'parent-tree', ['git', 'rev-parse', args.parent + '^{tree}'], repository, env, timeout=30)
        require_command(output, 'candidate-tree', ['git', 'rev-parse', args.candidate + '^{tree}'], repository, env, timeout=30)
        require_command(output, 'candidate-diff', ['git', 'diff', args.parent, args.candidate], repository, env, timeout=30)
        require_command(output, 'rustc-version', ['rustc', '+1.100.0', '-vV'], repository, env, timeout=30)
        require_command(output, 'cargo-version', ['cargo', '+1.100.0', '-vV'], repository, env, timeout=30)
        parent = output.parent / 'lua-borrowed-parent-source'
        require_command(output, 'parent-worktree', ['git', 'worktree', 'add', '--detach', str(parent), args.parent], repository, env, timeout=120)
        for role, source in [('parent', parent), ('candidate', repository)]:
            if digest(source / TEST_SOURCE) != TEST_SHA256:
                raise RuntimeError(f'{role} public oracle differs from its frozen source')
            result = build_and_test(source, output / (role + '-public'),
                                    output.parent / ('lua-borrowed-' + role + '-target'), source / 'Cargo.toml')
            manifest['stages'].append(dict(name=role + '-public', passed=result['passed']))
            write_json(output / 'manifest.json', manifest)
        if digest(repository / 'crates/nazo-lua-runtime/src/string_view_tests.rs') != STRING_TEST_SHA256:
            raise RuntimeError('the original private string-view tests changed')
        mini = output / 'runtime-fixture'
        mini.mkdir()
        template = (here / 'lua_runtime_oracle.toml.in').read_text()
        (mini / 'Cargo.toml').write_text(template.replace('@SOURCE@', json.dumps(str(repository))[1:-1]))
        shutil.copyfile(here / 'lua_runtime_oracle.lock', mini / 'Cargo.lock')
        product = tomllib.loads((repository / 'Cargo.lock').read_text())
        fixture = tomllib.loads((mini / 'Cargo.lock').read_text())
        locked = {(p['name'], p['version'], p.get('source'), p.get('checksum')) for p in product['package']}
        for package in fixture['package']:
            identity = (package['name'], package['version'], package.get('source'), package.get('checksum'))
            if package.get('source') and identity not in locked:
                raise RuntimeError(f'fixture dependency absent from the product lock: {identity}')
        manifest['fixture'] = dict(template_sha256=digest(here / 'lua_runtime_oracle.toml.in'),
                                   lock_sha256=digest(mini / 'Cargo.lock'), product_lock_sha256=digest(repository / 'Cargo.lock'))
        result = build_and_test(repository, output / 'candidate-runtime',
                                output.parent / 'lua-borrowed-runtime-target', mini / 'Cargo.toml', private=True)
        manifest['stages'].append(dict(name='candidate-runtime', passed=result['passed']))
        manifest['passed'] = True
        return 0
    except BaseException as error:
        manifest['error'] = repr(error)
        raise
    finally:
        manifest['finished'] = now()
        write_json(output / 'manifest.json', manifest)
        inventory = {str(path.relative_to(output)): dict(sha256=digest(path), bytes=path.stat().st_size)
                     for path in sorted(output.rglob('*')) if path.is_file() and path.name != 'evidence-sha256.json'}
        write_json(output / 'evidence-sha256.json', inventory)


if __name__ == '__main__':
    raise SystemExit(main())
