#!/usr/bin/env python3
"""Execute exact eager Lua capability gates; never run a benchmark."""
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
import tomllib


BASE = '1267f6822fb2c9bfd1eaec2fa6718b7966be413a'
SERVER = 'nazo-state-server'
DENIED = {'omnilua', 'lua-parse', 'lua-gc', 'lua-types', 'lua-vm',
          'lua-stdlib', 'lua-lex', 'lua-code', 'nazo-lua-libraries'}
COMMON = {
    'nazo_state_server': [
        'commands::metadata::tests::compact_metadata_preserves_compiled_catalogs',
        'pipeline::tests::mixed_commands_see_prior_results_and_reopen_in_order',
        'replication::effects::tests::active_effect_scopes_restore_context_before_publication_and_after_all_exits',
        'client::pause::tests::maintenance_expires_producers_during_pause_but_never_crosses_script_admission',
        'client::monitor::tests::monitor_observes_nested_commands_and_leaves_on_reset',
    ],
    'tcp': [
        'protocol::lua_capability::lua_capability_discovery_and_configuration_match_compiled_commands',
        'protocol::lua_capability::lua_capability_public_dispatch_preserves_atomic_ordinary_commands',
        'protocol::lua_capability::lua_capability_embedded_memory_write_and_sync_keep_native_ownership',
    ],
    'diagnostics_families': [
        'family_counters_survive_unknown_subcommands_and_parent_arity_errors',
        'top_level_counters_use_registered_names_and_case_insensitive_lookup',
    ],
    'lua_cfg_closure': [
        'memory_pressure_preserves_ordinary_and_exec_admission_after_lua_cfg_closure',
    ],
}
WORKERS = [
    'script::work::tests::panicking_worker_disconnects_before_releasing_its_claim',
    'script::work::tests::failed_dispatch_keeps_reactor_connections_alive',
    'script::work::tests::failed_claimed_dispatch_releases_waiters_and_permits_without_fake_completions',
]
LUA_ERRORS = 'nested_lua_error_provenance_keeps_ignored_errors_out_of_errorstats'
MIXED_EMBEDDED = [
    'embedded::memory_tests::logical_access_and_reclamation_are_safe_inside_scripts_and_exec',
    'embedded::search_tests::legacy_add_reuses_the_transaction_and_script_storage_scope',
    'embedded::patch_tests::list_script_and_exec_commit_bounded_redo_without_losing_later_changes',
]
EXPIRY_ACCESS = [
    'embedded::memory_tests::memory_expiration_and_ttl_reads_preserve_frequency',
    'embedded::memory_tests::ordinary_expiration_reads_preserve_frequency_in_memory_write_and_sync',
    MIXED_EMBEDDED[0],
]
GENERATED_COMMAND_FILES = {'command_metadata.rs', 'command_catalog.json', 'command_documentation.json'}


def now():
    return datetime.now(timezone.utc).isoformat()


def digest(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def save(path, value):
    Path(path).write_text(json.dumps(value, indent=2, sort_keys=True) + '\n')


def command(output, name, argv, source, env, timeout=1800):
    directory = output / name
    directory.mkdir(parents=True, exist_ok=False)
    record = dict(argv=[str(x) for x in argv], cwd=str(source), started=now(),
                  timeout_seconds=timeout, timed_out=False, exit_code=None)
    save(directory / 'command.json', record)
    process = None
    try:
        with (directory / 'stdout').open('w') as out, (directory / 'stderr').open('w') as err:
            process = subprocess.Popen(record['argv'], cwd=source, env=env,
                                       stdout=out, stderr=err, start_new_session=True)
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
        save(directory / 'command.json', record)
    return record


def require_command(*args, **kwargs):
    result = command(*args, **kwargs)
    if result['exit_code'] != 0:
        raise RuntimeError(f"exit {result['exit_code']}: {result['argv']}")
    return result


def environment(target):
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
                    RUST_BACKTRACE='1', RUSTFLAGS='-Dwarnings -Clto=off -Ccodegen-units=128')
    for profile in ('DEV', 'TEST'):
        prefix = 'CARGO_PROFILE_' + profile + '_'
        settings.update({prefix + 'OPT_LEVEL': '0', prefix + 'LTO': 'off',
                         prefix + 'DEBUG': '1', prefix + 'CODEGEN_UNITS': '128',
                         prefix + 'DEBUG_ASSERTIONS': 'true',
                         prefix + 'OVERFLOW_CHECKS': 'true'})
    env.update(settings)
    return env, settings, sorted(removed)


def source_files(source):
    raw = subprocess.check_output(['git', 'ls-files', '-z'], cwd=source)
    paths = []
    for value in raw.split(b'\0'):
        if not value:
            continue
        path = Path(value.decode())
        if str(path) in {'Cargo.toml', 'Cargo.lock', 'docs/convergence/source-manifest.json'} or (
            path.parts[0] in {'src', 'crates'} and path.suffix in {'.rs', '.toml', '.json'}
        ) or str(path).startswith(('tools/redis_compat/eager_lua_gate/',
                                  'research/pr158-session-d-eager-modules/')):
            paths.append(path)
    return sorted(paths)


def retain_sources(source, output):
    retained = {}
    for relative in source_files(source):
        path = source / relative
        copy = output / 'original-source' / relative
        copy.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(path, copy)
        retained[str(relative)] = dict(sha256=digest(path), bytes=path.stat().st_size)
        if digest(copy) != retained[str(relative)]['sha256']:
            raise RuntimeError(f'source copy mismatch: {relative}')
    save(output / 'sources.json', retained)
    return retained


def check_eager_sources(source, output, env):
    path = source / 'research/pr158-session-d-eager-modules/source-equivalence.json'
    record = json.loads(path.read_text())
    if record['base'] != BASE:
        raise RuntimeError('eager base changed')
    checks = []
    for ordinal, item in enumerate(record['protected_eager_sources']):
        path = item['path']
        require_command(output, f'eager-source-{ordinal}', ['git', 'show', BASE + ':' + path],
                        source, env, timeout=60)
        original = (output / f'eager-source-{ordinal}' / 'stdout').read_bytes()
        current = (source / path).read_bytes()
        if hashlib.sha256(original).hexdigest() != item['base_sha256'] or digest(source / path) != item['candidate_sha256']:
            raise RuntimeError(f'eager source identity differs: {path}')
        projected = current
        if path.endswith('/reactor.rs') or path.endswith('/replication/follower.rs'):
            projected = b''.join(line for line in current.splitlines(keepends=True)
                                 if line.strip() != b'#[cfg(feature = "lua")]')
        if path.endswith('/replication/follower.rs'):
            projected = projected.replace(b'crate::commands::script_entry(args.at(0))',
                                          b'crate::script::entry(args.at(0))')
        if projected != original:
            raise RuntimeError(f'eager behavior source changed: {path}')
        checks.append(item)
    for item in record['shared_ported_sources'] + record.get('additional_no_lua_closure', []):
        expected = item.get('candidate_sha256', item.get('sha256'))
        if digest(source / item['path']) != expected:
            raise RuntimeError(f'ported source changed: {item["path"]}')
    save(output / 'eager-source-checks.json', checks)


def read_artifacts(path):
    messages = [json.loads(line) for line in path.read_text().splitlines() if line.startswith('{')]
    return [item for item in messages if item.get('reason') == 'compiler-artifact']


def check_codegen(stderr, output):
    commands = []
    for line in stderr.read_text().splitlines():
        if 'Running `' not in line or '--crate-name nazo_state_server ' not in line:
            continue
        raw = line.split('Running `', 1)[1].rsplit('`', 1)[0]
        words = shlex.split(raw)
        if '-Clto=off' not in words or '-Ccodegen-units=128' not in words or '-Dwarnings' not in words:
            raise RuntimeError('actual server rustc command lacks the frozen codegen/warning flags')
        commands.append(words)
    if not commands:
        raise RuntimeError('no actual server rustc invocation was recorded')
    save(output / 'actual-server-rustc-commands.json', commands)


def tests_for(lua, scope='capability'):
    if scope == 'expiry-access':
        return {'nazo_state_server': list(EXPIRY_ACCESS)}
    if scope == 'mixed-embedded':
        return {'nazo_state_server': list(MIXED_EMBEDDED)}
    tests = {name: list(names) for name, names in COMMON.items()}
    prefix = 'replication::rdb::function_snapshot_tests::'
    tests['nazo_state_server'].append(prefix + (
        'function_snapshot_validation_never_partially_replaces_the_live_catalog' if lua else
        'unsupported_function_snapshot_keeps_live_native_rows'))
    if lua:
        tests['nazo_state_server'].extend(WORKERS)
        tests['lua_cfg_closure'].append(LUA_ERRORS)
    return tests


def retain_generated_sources(output, target, require_complete):
    """Follow Cargo's actual OUT_DIR; do not guess a version-specific layout."""
    package_ids = set()
    metadata_path = output / 'metadata/stdout'
    if metadata_path.exists():
        metadata = json.loads(metadata_path.read_text())
        package_ids = {p['id'] for p in metadata['packages'] if p['name'] == SERVER}
    out_dirs = set()
    for command_name in ('clippy', 'build'):
        path = output / command_name / 'stdout'
        if not path.exists():
            continue
        for line in path.read_text().splitlines():
            if not line.startswith('{'):
                continue
            item = json.loads(line)
            if item.get('reason') == 'build-script-executed' and item.get('package_id') in package_ids:
                out_dirs.add(Path(item['out_dir']).resolve())
    if require_complete and not out_dirs:
        raise RuntimeError('no actual server build-script OUT_DIR was recorded')
    generated = {}
    for directory in sorted(out_dirs):
        # An unexpected path is an evidence error, never an instruction to copy
        # arbitrary files outside this configuration's isolated target tree.
        directory.relative_to(target.resolve())
        present = {name for name in GENERATED_COMMAND_FILES if (directory / name).is_file()}
        if require_complete and present != GENERATED_COMMAND_FILES:
            raise RuntimeError(f'missing generated command sources in {directory}: {sorted(GENERATED_COMMAND_FILES - present)}')
        for name in sorted(present):
            path = directory / name
            relative = path.relative_to(target.resolve())
            destination = output / 'generated-source' / relative
            destination.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(path, destination)
            if digest(path) != digest(destination):
                raise RuntimeError(f'generated source copy differs: {relative}')
            generated[str(relative)] = dict(sha256=digest(path), bytes=path.stat().st_size)
    return generated, [str(path) for path in sorted(out_dirs)]


def run_configuration(source, output, target, lua, scope='capability'):
    output.mkdir(parents=True, exist_ok=False)
    tests = tests_for(lua, scope)
    env, settings, removed = environment(target)
    receipt = dict(started=now(), passed=False, tests=[], expected_tests=tests,
                   environment=settings, removed_environment_names=removed,
                   selection=scope,
                   scope='correctness and feature closure; no performance or ThinLTO claim')
    save(output / 'receipt.json', receipt)
    try:
        options = ['--manifest-path', str(source / 'crates/nazo-state-server/Cargo.toml'),
                   '-p', SERVER, '--locked']
        options += ['--all-features'] if lua else [
            '--no-default-features', '--features', 'sentinel,vector,timeseries,probabilistic']
        cargo = ['cargo', '+1.100.0']
        require_command(output, 'tree', cargo + ['tree', *options, '--edges', 'normal',
                        '--prefix', 'none', '--format', '{p}'], source, env)
        dependency_names = {line.split()[0] for line in (output / 'tree/stdout').read_text().splitlines() if line.split()}
        receipt['normal_dependency_names'] = sorted(dependency_names)
        if not lua and dependency_names & DENIED:
            raise RuntimeError(f'Lua dependencies in no-Lua tree: {sorted(dependency_names & DENIED)}')
        # Metadata supplies package-id/name identity only. The selected normal
        # tree and actual compiler artifacts below establish active features.
        require_command(output, 'metadata', cargo + ['metadata', '--manifest-path',
                        str(source / 'Cargo.toml'), '--locked', '--format-version', '1',
                        '--all-features'], source, env)
        receipt['metadata_scope'] = 'workspace package identity; not evidence of compiled features'
        metadata = json.loads((output / 'metadata/stdout').read_text())
        names = {package['id']: package['name'] for package in metadata['packages']}
        selectors = ['--lib', '--test', 'tcp', '--test', 'diagnostics_families', '--test', 'lua_cfg_closure']
        if not lua:
            require_command(output, 'clippy', cargo + ['clippy', *options, *selectors,
                            '--bin', SERVER, '--message-format=json-render-diagnostics',
                            '--', '-D', 'warnings'], source, env)
            save(output / 'clippy-artifacts.json', read_artifacts(output / 'clippy/stdout'))
        require_command(output, 'build', cargo + ['test', *options, *selectors,
                        '--no-run', '--message-format=json-render-diagnostics', '-vv'], source, env)
        artifacts = read_artifacts(output / 'build/stdout')
        save(output / 'cargo-artifacts.json', artifacts)
        expected = set(tomllib.loads((source / 'crates/nazo-state-server/Cargo.toml').read_text())['features']) if lua else {
            'sentinel', 'vector', 'timeseries', 'probabilistic'}
        server = [item for item in artifacts if names.get(item['package_id']) == SERVER]
        if not server or any(set(item['features']) != expected for item in server):
            raise RuntimeError('actual server artifact feature set differs from the frozen configuration')
        for item in server:
            if 'custom-build' in item['target']['kind']:
                continue
            profile = item['profile']
            if (str(profile['opt_level']) != '0' or not profile['debug_assertions']
                    or not profile['overflow_checks'] or str(profile['debuginfo']) != '1'):
                raise RuntimeError(f'actual server artifact profile differs: {profile}')
        if not any(not item['profile']['test'] and 'lib' in item['target']['kind'] for item in server):
            raise RuntimeError('ordinary server library artifact missing; libtest cannot substitute')
        if not lua and any(names.get(item['package_id']) in DENIED for item in artifacts):
            raise RuntimeError('actual no-Lua compiler artifacts include a Lua dependency')
        if lua:
            for name in ('omnilua', 'lua-stdlib'):
                found = [item for item in artifacts if names.get(item['package_id']) == name]
                if not found or any(set(item['features']) != {'coroutine', 'debug'} for item in found):
                    raise RuntimeError(f'actual {name} features differ from coroutine/debug')
        check_codegen(output / 'build/stderr', output)
        receipt['actual_server_artifacts'] = server
        for ordinal, (name, selected) in enumerate(tests.items()):
            found = [item for item in server if item.get('executable')
                     and item['target']['name'] == name and item['profile']['test']]
            if len(found) != 1:
                raise RuntimeError(f'expected one test ELF for {name}, got {len(found)}')
            artifact = found[0]
            binary = Path(artifact['executable'])
            binary_sha = digest(binary)
            require_command(output, f'list-{ordinal}', [binary, '--list', '--format', 'terse'], source, env, timeout=60)
            listed = [(line[:-6]) for line in (output / f'list-{ordinal}/stdout').read_text().splitlines()
                      if line.endswith(': test')]
            if any(listed.count(test) != 1 for test in selected):
                raise RuntimeError(f'missing or duplicate exact test in {name}')
            if not lua and any(test.startswith('script::') or test == LUA_ERRORS for test in listed):
                raise RuntimeError('Lua-only test compiled into the no-Lua configuration')
            for test in selected:
                label = f'test-{len(receipt["tests"]) + 1:02d}'
                result = command(output, label, [binary, test, '--exact', '--nocapture',
                                 '--test-threads=1', '--color=never'], source, env, timeout=90)
                text = (output / label / 'stdout').read_text()
                named = re.findall(r'^test (.+?) \.\.\. (ok|FAILED|ignored)\s*$', text, re.MULTILINE)
                summaries = re.findall(r'^test result: ok\. 1 passed; 0 failed; 0 ignored;.*$', text, re.MULTILINE)
                passed = result['exit_code'] == 0 and named == [(test, 'ok')] and len(summaries) == 1
                if digest(binary) != binary_sha:
                    raise RuntimeError(f'test ELF changed while running {name}')
                receipt['tests'].append(dict(name=test, target=name, passed=passed,
                                             command=label, binary_sha256=binary_sha,
                                             artifact=artifact))
                save(output / 'receipt.json', receipt)
        receipt['passed'] = all(test['passed'] for test in receipt['tests']) and len(receipt['tests']) == sum(map(len, tests.values()))
    except Exception as error:
        receipt['error'] = repr(error)
        if isinstance(error, InterruptedError):
            raise
    finally:
        receipt['finished'] = now()
        try:
            generated, out_dirs = retain_generated_sources(output, target, receipt['passed'])
            receipt['generated_sources'] = generated
            receipt['generated_out_dirs'] = out_dirs
        except Exception as error:
            receipt['generated_source_error'] = repr(error)
            receipt['passed'] = False
        save(output / 'receipt.json', receipt)
    return receipt


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--candidate', required=True)
    parser.add_argument('--scope', choices=['capability', 'mixed-embedded', 'expiry-access'], default='capability')
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--target', type=Path, required=True)
    args = parser.parse_args()
    source = Path(__file__).resolve().parents[3]
    output, target = args.out.resolve(), args.target.resolve()
    output.mkdir(parents=True, exist_ok=False)
    if target.exists():
        raise RuntimeError('target must be new so actual compiler invocations are retained')
    manifest = dict(started=now(), passed=False, candidate=args.candidate, base=BASE,
                    selection=args.scope, configurations=[])
    save(output / 'manifest.json', manifest)
    env, _, _ = environment(target)
    retained = None
    try:
        require_command(output, 'identity', ['git', 'rev-parse', 'HEAD'], source, env, timeout=60)
        if (output / 'identity/stdout').read_text().strip() != args.candidate:
            raise RuntimeError('checkout HEAD is not the requested candidate')
        require_command(output, 'source-manifest', ['python3', 'tools/source_manifest.py', 'check'], source, env, timeout=60)
        require_command(output, 'tree', ['git', 'show', '-s', '--format=%H %T %P', 'HEAD'], source, env, timeout=60)
        require_command(output, 'rustc', ['rustc', '+1.100.0', '-vV'], source, env, timeout=60)
        require_command(output, 'cargo', ['cargo', '+1.100.0', '-Vv'], source, env, timeout=60)
        retained = retain_sources(source, output)
        check_eager_sources(source, output, env)
        for name, lua in [('no-lua', False), ('all-features', True)]:
            result = run_configuration(source, output / name, target / name, lua, args.scope)
            manifest['configurations'].append(dict(name=name, passed=result['passed']))
            save(output / 'manifest.json', manifest)
        if any(digest(source / path) != value['sha256'] for path, value in retained.items()):
            raise RuntimeError('source changed while executing gates')
        manifest['passed'] = all(item['passed'] for item in manifest['configurations'])
    except BaseException as error:
        manifest['error'] = repr(error)
        raise
    finally:
        manifest['finished'] = now()
        save(output / 'manifest.json', manifest)
        inventory = {str(path.relative_to(output)): dict(sha256=digest(path), bytes=path.stat().st_size)
                     for path in sorted(output.rglob('*')) if path.is_file() and path != output / 'inventory.json'}
        save(output / 'inventory.json', inventory)
    if not manifest['passed']:
        raise SystemExit(1)


if __name__ == '__main__':
    def terminate(_signum, _frame):
        raise InterruptedError('runner terminated; preserve evidence and reap process group')
    signal.signal(signal.SIGTERM, terminate)
    main()
