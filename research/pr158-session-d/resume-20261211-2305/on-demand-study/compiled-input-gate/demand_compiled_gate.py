#!/usr/bin/env python3
"""Independently verify retained inputs of the failed native demand study.

This gate executes no product, compiler, test, benchmark or producer validator.
Its success means immutable compiled inputs verified, never the source study passed.
"""
import argparse
import ast
from contextlib import contextmanager
from datetime import datetime, timezone
import hashlib
import json
from pathlib import Path, PurePosixPath
import re
import stat
import subprocess
import tomllib
import traceback
import zipfile

from demand_source import (InvalidEvidence, NATIVE_PROFILE, SOURCE_PAIR, STUDY_HEAD,
    PROTOCOL_SHA256, PROTOCOL_CANONICAL_SHA256, cargo_messages, file_identity,
    match_invocation, native_codegen, one_option, require, rustc_codegen)

SOURCE_RUN = 48839008374
ARTIFACT_ID = 16555642139
ARCHIVE_BYTES = 545493354
ARCHIVE_SHA256 = '97b70c83dc6267452716157bbf935b303e826b9f10c95d99dbb2953f2929c365'
MANIFEST_SHA256 = '882b2168fb53caf93a1bccc842fcae7c1bf6e4f25ac8a257a5b467ede8884a9c'
INVENTORY_SHA256 = 'cc8e968dd5d2cd280613f7939b2b6049e0bf1a724026d58cd48d8ce681c999e0'
PRIVATE_SHA256 = 'feb44f2c01d0d6fb1949f7381dc7dc61c027fce853d14a07e6b9c33949b95fba'
PRIVATE_AUDIT_SHA256 = '1959091c0b4ca6e78017b5ff1d072a9503cd043b1b1d472901f13b2bf507fd4f'
BASE = '7b434a55b2d6718453ed5857234efed7c9eda8cb'
BASE_TREE = 'a3c943e2e5a95b24196718f14f611f824f8caddf'
PREFIX = 'demand-performance-evidence/'
OLD_ROOT = '/home/runner/work/_temp/' + PREFIX
MAX_MEMBERS = 30000
MAX_EXPANDED = 12 * 1024**3
MAX_READ = 32 * 1024**2
EXACTS = {
    'lua_runtime': 'cache_contract::public_cache_contract_is_shared_by_embedded_connections_and_native_storage',
    'tcp': 'protocol::script_cache_contract::public_cache_contract_is_shared_by_tcp_and_native_storage',
}
ORACLE_FILES = ['crates/nazo-state-server/tests/' + name for name in (
    'lua_runtime.rs', 'protocol/mod.rs', 'protocol/script_cache_contract.rs',
    'support/cache_contract.rs', 'support/cache_embedded.rs', 'support/directory.rs', 'tcp.rs')]
PRODUCTION = {'crates/nazo-state-server/src/' + name for name in (
    'lib.rs', 'reactor.rs', 'script.rs', 'script/library.rs', 'script/work.rs', 'shutdown.rs')}
PRIVATE_FILES = {'crates/nazo-state-server/src/' + name for name in (
    'script/library_resource_tests.rs', 'script/work/resource_tests.rs', 'script/work_tests.rs')}
EXTERNS = {'nazo_state', 'nazo_state_server', 'serde_json', 'sha1', 'libc'}


def write(path, value):
    Path(path).write_text(json.dumps(value, sort_keys=True, indent=2) + '\n')


def safe_relative(name):
    require(isinstance(name, str) and name and not name.endswith('/'), 'invalid file reference')
    path = PurePosixPath(name)
    require(not path.is_absolute() and '..' not in path.parts and '\\' not in name
        and '\x00' not in name and str(path) == name, 'unsafe archive/evidence path')
    return name


class OriginalEvidence:
    def __init__(self, *, archive=None, directory=None):
        self.archive = Path(archive) if archive else None
        self.directory = Path(directory).resolve() if directory else None
        self.zip = None
        self.members, self.hashes, self.prefixes = {}, {}, {}
        self.archive_identity = None
        if self.archive:
            self.archive_identity = file_identity(self.archive)
            require(self.archive_identity == {'bytes': ARCHIVE_BYTES, 'sha256': ARCHIVE_SHA256},
                'original ZIP bytes or SHA-256 differ from the independently inspected failure')
            self.zip = zipfile.ZipFile(self.archive)
            all_members = self.zip.infolist()
            require(len(all_members) <= MAX_MEMBERS and sum(item.file_size for item in all_members) <= MAX_EXPANDED,
                'original archive exceeds 30000-member / 12-GiB bound')
            seen = set()
            for item in all_members:
                name = item.filename.rstrip('/') if item.is_dir() else item.filename
                safe_relative(name)
                require(name not in seen and not item.flag_bits & 1, 'duplicate/encrypted original member')
                seen.add(name)
                mode = item.external_attr >> 16
                require(stat.S_IFMT(mode) in (0, stat.S_IFREG, stat.S_IFDIR), 'nonregular original member')
                if not item.is_dir() and item.filename.startswith(PREFIX):
                    self.members[item.filename[len(PREFIX):]] = item
        else:
            require(self.directory is not None and self.directory.is_dir(), 'original evidence directory absent')
            size = 0
            for path in self.directory.rglob('*'):
                require(not path.is_symlink(), 'original evidence directory contains a symlink')
                if path.is_file():
                    name = str(path.relative_to(self.directory)); safe_relative(name)
                    self.members[name] = path
                    size += path.stat().st_size
            require(len(self.members) <= MAX_MEMBERS and size <= MAX_EXPANDED, 'directory exceeds original evidence bound')

    def close(self):
        if self.zip:
            self.zip.close()

    @contextmanager
    def open(self, name):
        safe_relative(name)
        require(name in self.members, 'original raw evidence absent: ' + name)
        if self.zip:
            stream = self.zip.open(self.members[name])
        else:
            path = self.members[name]
            require(path.resolve().is_relative_to(self.directory) and not path.is_symlink(), 'raw path escaped evidence root')
            stream = path.open('rb')
        with stream:
            yield stream

    def identity(self, name):
        if name not in self.hashes:
            digest = hashlib.sha256(); count = 0; prefix = b''
            with self.open(name) as stream:
                for block in iter(lambda: stream.read(1024 * 1024), b''):
                    if not count:
                        prefix = block[:8]
                    count += len(block); digest.update(block)
            expected_size = self.members[name].file_size if self.zip else self.members[name].stat().st_size
            require(count == expected_size, 'actual member length differs: ' + name)
            self.hashes[name] = {'bytes': count, 'sha256': digest.hexdigest()}
            self.prefixes[name] = prefix
        return self.hashes[name]

    def raw(self, name):
        expected = self.identity(name)
        require(expected['bytes'] <= MAX_READ, 'bounded raw JSON/log/source reader exceeded: ' + name)
        with self.open(name) as stream:
            raw = stream.read(MAX_READ + 1)
        require({'bytes': len(raw), 'sha256': hashlib.sha256(raw).hexdigest()} == expected,
            'raw original member changed between reads: ' + name)
        return raw

    def obj(self, name):
        value = json.loads(self.raw(name))
        require(isinstance(value, dict), 'original JSON object required: ' + name)
        return value

    def body(self, name, expected, kind):
        actual = self.identity(name)
        require(actual == {key: expected[key] for key in actual}, 'actual retained compiler-output bytes differ: ' + name)
        prefix = self.prefixes[name]
        require(prefix.startswith(b'\x7fELF') if kind == 'elf' else prefix == b'!<arch>\n',
            'actual retained ELF/ar magic differs: ' + name)
        return {'member': PREFIX + name, **actual, 'kind': kind, 'magic_checked': True, 'body_rehashed': True}


def parse_lines(raw):
    rows = []
    for line in raw.splitlines():
        if not line.strip():
            continue
        row = json.loads(line)
        require(isinstance(row, dict), 'raw JSONL contains a non-object')
        rows.append(row)
    return rows


def exact_stdout(raw, exact, listing_raw):
    listing = listing_raw.decode('utf-8').splitlines()
    names = [line[:-6] for line in listing if line.endswith(': test')]
    require(names and len(names) == len(set(names)) and names.count(exact) == 1, 'raw exact listing absent or duplicated')
    text = raw.decode('utf-8')
    require(re.findall(r'^running (\d+) tests?$', text, re.M) == ['1'], 'raw public oracle did not run exactly one test')
    named = re.findall(r'^test (.+) \.\.\. (ok|FAILED|ignored)$', text, re.M)
    require(named == [(exact, 'ok')], 'raw named public exact was not the unique passed test')
    summaries = re.findall(r'^test result: (ok|FAILED)\. (\d+) passed; (\d+) failed; (\d+) ignored; (\d+) measured; (\d+) filtered out;', text, re.M)
    require(summaries == [('ok', '1', '0', '0', '0', str(len(names) - 1))], 'raw exact summary differs from actual listing')
    require(not re.search(r'^failures:|panicked at|thread .* panicked|^error:', text, re.M), 'public oracle output contains a failure')
    return {'exact': exact, 'listed_tests': len(names), 'passed': 1, 'failed': 0,
        'stdout_sha256': hashlib.sha256(raw).hexdigest(), 'listing_sha256': hashlib.sha256(listing_raw).hexdigest()}


def profile(row, expected_features, *, test):
    wanted = {'opt_level': '3', 'debuginfo': 1, 'debug_assertions': False, 'overflow_checks': False, 'test': test}
    require(row.get('profile') == wanted, 'actual Cargo native profile differs')
    require(row.get('features') == sorted(expected_features), 'actual Cargo features differ')
    return {'features': row['features'], 'profile': row['profile']}


def library_row(rows, crate, path=None):
    found = []
    for row in rows:
        target = row['target']
        if target['name'].replace('-', '_') != crate.replace('-', '_') or target['kind'] != ['lib']:
            continue
        libs = [name for name in row['filenames'] if name.endswith('.rlib') and (path is None or name == path)]
        for filename in libs:
            found.append((row, filename))
    require(len(found) == 1, 'actual Cargo runtime library is missing or ambiguous: ' + crate)
    return found[0]


def cfg_features(argv):
    values = []
    for n, item in enumerate(argv):
        if item == '--cfg':
            require(n + 1 < len(argv), 'truncated rustc cfg')
            match = re.fullmatch(r'feature="([^"]+)"', argv[n + 1])
            if match:
                values.append(match[1])
    require(len(values) == len(set(values)), 'duplicate rustc feature cfg')
    return sorted(values)


def dependency_flags(argv):
    result = {}
    for n, item in enumerate(argv):
        if item == '--extern':
            require(n + 1 < len(argv), 'truncated rustc extern')
            key, sep, value = argv[n + 1].partition('=')
            require(sep and key not in result, 'missing or duplicated rustc extern')
            result[key] = value
    return result


def recorded_codegen_matches(recorded, actual):
    """Bind original argv, allowing only the producer's documented bare-flag spelling.

    Independent native profile validation uses actual raw argv first. The
    original producer records a bare `-C linker-plugin-lto` value as `yes`,
    whereas the raw parser preserves its absent value. Explicit `=...` values
    (including an explicit empty value) remain exact, with the actual order.
    """
    argv = actual['argv']
    expected, index = {}, 0
    while index < len(argv):
        token = argv[index]
        if token == '-C':
            index += 1
            require(index < len(argv), 'truncated original codegen option')
            token = argv[index]
        elif token.startswith('-C') and len(token) > 2:
            token = token[2:]
        else:
            index += 1
            continue
        key, separator, value = token.partition('=')
        expected[key] = value if separator else 'yes'
        index += 1
    return recorded.get('argv') == argv and recorded.get('resolved_codegen') == expected


def artifact_signature(rows):
    signatures = {}
    for row in rows:
        target = row['target']
        # Product trees share the same source directory in the original builder;
        # host and target builds of the same package can legitimately have
        # different feature/profile signatures. Keep the complete multiset.
        key = json.dumps({'package': row['package_id'], 'target': target['name'],
            'kind': target['kind'], 'crate_types': target['crate_types'],
            'features': row['features'], 'profile': row['profile']}, sort_keys=True, separators=(',', ':'))
        signatures[key] = signatures.get(key, 0) + 1
    return signatures


def bind_command(evidence, commands, name, expected_argv=None, expected_exit=0):
    require(name in commands, 'actual original command receipt absent: ' + name)
    command = commands[name]
    require(command.get('exit_code') == expected_exit and not command.get('timed_out', False)
        and 'error' not in command, 'actual original command failed/timed out: ' + name)
    require(isinstance(command.get('started_ns'), int) and isinstance(command.get('finished_ns'), int)
        and command['finished_ns'] >= command['started_ns'], 'original command monotonic interval differs: ' + name)
    if expected_argv is not None:
        require(command['command'] == expected_argv, 'actual original command argv differs: ' + name)
    for stream in ('stdout', 'stderr'):
        recorded = command[stream]
        require(recorded['path'] == OLD_ROOT + name + '.' + stream, 'original command raw path differs: ' + name)
        require(evidence.identity(name + '.' + stream) == {key: recorded[key] for key in ('bytes', 'sha256')},
            'original command raw byte binding differs: ' + name + '.' + stream)
    return command


def original_command_order(commands, started_ns, finished_ns):
    require(isinstance(started_ns, int) and isinstance(finished_ns, int) and 0 < started_ns <= finished_ns,
        'original host study clock interval differs')
    previous = started_ns
    for item in commands:
        start, end = item.get('started_ns'), item.get('finished_ns')
        require(isinstance(start, int) and isinstance(end, int) and previous <= start <= end <= finished_ns,
            'original-host command order or interval differs: ' + str(item.get('name')))
        previous = end
    return {'commands': len(commands), 'original_started_ns': started_ns,
        'original_finished_ns': finished_ns, 'scope': 'Original host monotonic clock only; never compared to a later execution host.'}


def verify_private(evidence, protocol):
    raw = evidence.raw('private-correctness-receipt.json')
    independent_raw = evidence.raw('private-independent-audit.json')
    require(hashlib.sha256(raw).hexdigest() == PRIVATE_SHA256 == protocol['required_correctness_gate']['receipt_sha256'],
        'original private correctness bytes differ from previously independently audited anchor')
    require(hashlib.sha256(independent_raw).hexdigest() == PRIVATE_AUDIT_SHA256
        == protocol['required_correctness_gate']['audit_receipt_sha256'], 'original independent private audit bytes differ')
    producer, audit = json.loads(raw), json.loads(independent_raw)
    expected = protocol['required_correctness_gate']
    require(producer['schema'] == 'pr158.on-demand-resource-correctness.v1' and producer['status'] == 'complete'
        and producer['source_sha'] == SOURCE_PAIR['candidate'][0] and producer['source_tree'] == SOURCE_PAIR['candidate'][1],
        'private correctness source/status differs')
    require(audit['schema'] == 'pr158.independent-on-demand-resource-audit.v1' and audit['status'] == 'verified'
        and audit['findings'] == [] and audit['checks'] == 857 and audit['producer_receipt_sha256'] == PRIVATE_SHA256,
        'frozen independent private audit chain differs')
    names = [row['exact'] for row in producer['positive_results']]
    require(len(names) == len(set(names)) == 11 and names == expected['positive_exacts'] == producer['exacts']
        and sorted(names) == sorted(audit['metrics']['passed_exacts'])
        and all(row.get('passed') is True and 'error' not in row for row in producer['positive_results']),
        'eleven private positive exacts do not agree across the fixed chain')
    negative = producer['negative_source']
    require(negative['path'] == 'crates/nazo-state-server/src/shutdown.rs'
        and negative['normal']['bytes'] - negative['negative']['bytes'] == 98
        and producer['negative_result']['expected_failure'] is True
        and producer['negative_result']['marker'] == expected['negative_marker']
        and producer['negative_result']['panic'][0] == expected['negative_exact']
        and all(producer[name] is True for name in ('source_inputs_match_after_normal_build',
            'restored_inputs_match', 'final_inputs_match', 'shutdown_source_restored')),
        'fixed private negative/restoration chain differs')
    for which, original in [('normal', 'normal_binary'), ('without-stopped-check', 'negative_binary')]:
        measured, verified = producer[original], audit['metrics']['builds'][which]
        require(all(measured[key] == verified[key] for key in ('bytes', 'sha256'))
            and measured['actual_codegen']['flags'] == verified['actual_codegen'], 'private ELF audit cross-binding differs')
        require(all(verified['actual_codegen'].get(k) == v for k, v in
            {'opt-level': '3', 'lto': 'thin', 'debuginfo': '1', 'codegen-units': '1'}.items()), 'private original native profile differs')
    return {'producer': {'bytes': len(raw), 'sha256': PRIVATE_SHA256},
        'independent': {'bytes': len(independent_raw), 'sha256': PRIVATE_AUDIT_SHA256},
        'prior_independent_checks': audit['checks'], 'positive_exacts': names, 'negative_removed_bytes': 98,
        'scope': 'Pinned original independently verified evidence chain; private product tests were not re-executed by this gate.'}


def native_sources(evidence, manifest, repository):
    def git(*args):
        return subprocess.check_output(['git', '-C', str(repository), *args])

    def blob(commit, path):
        return git('show', commit + ':' + path)

    sources = {}
    require(len(manifest['common_files']) == 220, 'original common source inventory differs')
    for name, expected in manifest['common_files'].items():
        actual = evidence.identity('common/' + name)
        require(actual['sha256'] == expected, 'retained common source differs from manifest: ' + name)
        if name == 'private-correctness.json':
            raw = evidence.raw('private-correctness-receipt.json'); origin = 'original fixed private receipt'
        elif name == 'rustc-wrapper.py':
            parent = blob(STUDY_HEAD, 'tools/redis_compat/lua_remote_ci.py').decode()
            definitions = [ast.literal_eval(node.value) for node in ast.parse(parent).body
                if isinstance(node, ast.Assign) and any(isinstance(t, ast.Name) and t.id == 'RUSTC_WRAPPER' for t in node.targets)]
            require(len(definitions) == 1 and isinstance(definitions[0], str), 'native wrapper AST definition differs')
            raw = definitions[0].encode(); origin = 'tools/redis_compat/lua_remote_ci.py:RUSTC_WRAPPER'
        else:
            origin = ('crates/nazo-state-server/examples/' if name.endswith('.rs') else 'tools/redis_compat/') + name
            raw = blob(STUDY_HEAD, origin)
        require({'bytes': len(raw), 'sha256': hashlib.sha256(raw).hexdigest()} == actual,
            'actual original common member differs from native source: ' + name)
        sources['common/' + name] = {**actual, 'native_origin': origin}
    require(git('rev-parse', BASE + '^{tree}').decode().strip() == BASE_TREE, 'native production base differs')
    changed = git('diff', '--name-only', BASE, SOURCE_PAIR['parent'][0]).decode().splitlines()
    allowed = set(ORACLE_FILES) | {'docs/convergence/source-manifest.json',
        'docs/convergence/lua-on-demand-common-oracle.json', 'docs/convergence/lua-on-demand-common-oracle.md'}
    require(set(changed) <= allowed, 'common oracle introduced a product change')
    changed_candidate = git('diff', '--name-only', SOURCE_PAIR['parent'][0], SOURCE_PAIR['candidate'][0]).decode().splitlines()
    require(PRODUCTION <= set(changed_candidate), 'frozen production leaf is incomplete')
    allowed |= PRODUCTION | PRIVATE_FILES | {'.github/workflows/d-on-demand-resource-correctness.yml'}
    require(all(name in allowed or name.startswith(('docs/convergence/lua-on-demand-',
        'tools/redis_compat/on_demand_gate/')) for name in changed_candidate), 'unexpected candidate product source')
    diff = git('diff', '--binary', SOURCE_PAIR['parent'][0], SOURCE_PAIR['candidate'][0])
    require(hashlib.sha256(diff).hexdigest() == manifest['candidate_diff_sha256'], 'frozen candidate native diff differs')
    for role, (commit, tree) in SOURCE_PAIR.items():
        require(git('rev-parse', commit + '^{tree}').decode().strip() == tree, 'actual native product tree differs')
        require(tomllib.loads(blob(commit, 'Cargo.toml').decode())['profile']['release'] == NATIVE_PROFILE,
            'native source release profile differs')
        defaults = tomllib.loads(blob(commit, 'crates/nazo-state-server/Cargo.toml').decode())['features']['default']
        require(sorted(set(defaults) | {'default'}) == manifest['protocol']['build']['expected_features']['nazo-state-server'],
            'native public default feature set differs')
        actual_manifest = json.loads(blob(commit, 'docs/convergence/source-manifest.json'))
        sources[role + '/source_manifest_expected'] = {'native_commit': commit, 'files': len(actual_manifest['files'])}
    for name in ['Cargo.toml', 'Cargo.lock', 'crates/nazo-state-server/Cargo.toml', *ORACLE_FILES]:
        raw = blob(SOURCE_PAIR['parent'][0], name)
        require(raw == blob(SOURCE_PAIR['candidate'][0], name), 'public oracle or Cargo differs between arms: ' + name)
        sources['shared/' + name] = {'bytes': len(raw), 'sha256': hashlib.sha256(raw).hexdigest()}
    return sources


def verify_role(role, evidence, manifest, commands, sources):
    identity = evidence.obj(role + '/identity.json')
    require(identity == manifest['builds'][role], 'raw identity differs from manifest copy: ' + role)
    require((identity['commit'], identity['tree']) == SOURCE_PAIR[role], 'frozen product identity differs: ' + role)
    require(identity['native_release_profile'] == NATIVE_PROFILE
        and identity['profile_environment'] == {'CARGO_INCREMENTAL': '0'}, 'recorded native build environment differs')
    expected_features = manifest['protocol']['build']['expected_features']
    checkout = bind_command(evidence, commands, role + '/checkout',
        ['git', 'checkout', '--detach', '--force', identity['commit']])
    require(checkout['cwd'] == manifest['source_directory'], 'original checkout source directory differs')
    build = bind_command(evidence, commands, role + '/cargo-build')
    require(build['cwd'] == manifest['source_directory'], 'original build cwd differs from checked-out tree')
    require(build['command'][1:] == ['build', '--locked', '--release', '--message-format=json-render-diagnostics',
        '-p', 'nazo-state-server', '--bin', 'nazo-state-server'], 'actual product Cargo command differs')
    require('/1.100.0-' in build['command'][0] and build['command'][0].endswith('/bin/cargo'), 'actual Cargo toolchain path differs')
    compiler_path = build['command'][0][:-5] + 'rustc'
    parsed = cargo_messages(evidence.raw(role + '/cargo-build.stdout'))
    rows = parsed['artifacts']
    require(json.loads(evidence.raw(role + '/cargo-artifacts.json')) == rows, 'saved Cargo artifacts differ from actual raw stdout')
    invocations = parse_lines(evidence.raw(role + '/rustc-invocations.jsonl'))
    public_build = bind_command(evidence, commands, role + '/public-oracle-build')
    require(public_build['command'][0] == build['command'][0]
        and public_build['command'][1:] == ['test', '--locked', '--release', '-p', 'nazo-state-server',
            '--no-run', '--message-format=json-render-diagnostics', '--test', 'lua_runtime', '--test', 'tcp'],
        'actual public oracle Cargo command differs')
    oracle_parse = cargo_messages(evidence.raw(role + '/public-oracle-build.stdout'))
    oracle_rows = oracle_parse['artifacts']
    measured, actual_runtime, actual_codegen = {}, {}, {}
    require(set(identity['runtime_libraries']) == set(expected_features), 'actual retained runtime package inventory differs')
    for package, features in expected_features.items():
        original = identity['runtime_libraries'][package]
        row, filename = library_row(rows, package, original['path'])
        runtime_profile = profile(row, features, test=False)
        compiled = match_invocation(row, invocations, library_path=filename)
        require(compiled['argv'][0] == compiler_path, 'actual runtime compiler differs from frozen toolchain')
        require(cfg_features(compiled['argv']) == features, 'actual rustc feature flags differ from Cargo: ' + package)
        require(recorded_codegen_matches(identity['actual_codegen'][package], compiled),
            'recorded runtime compiler flags differ from raw invocation log: ' + package)
        require(identity['full_feature_verification'][package] == runtime_profile,
            'recorded actual feature/profile differs from raw Cargo artifact: ' + package)
        relative = role + '/runtime-libraries/' + package + '.rlib'
        require(original['artifact_path'] == OLD_ROOT + relative, 'retained runtime body location differs')
        require(identity['artifact_files'][filename]['sha256'] == original['sha256']
            and identity['artifact_files'][filename]['bytes'] == original['bytes'], 'product artifact and retained runtime body differ')
        measured[package] = evidence.body(relative, original, 'rlib')
        oracle_row, oracle_filename = library_row(oracle_rows, package, filename)
        require(profile(oracle_row, features, test=False) == runtime_profile and oracle_filename == filename,
            'actual public test reused a different runtime profile/path')
        recorded_oracle = identity['public_oracles']['runtime_libraries'][package]
        require(recorded_oracle == {key: original[key] for key in ('path', 'bytes', 'sha256')},
            'recorded public-runtime body differs from independently rehashed product input')
        actual_runtime[package] = {**runtime_profile, 'path': filename, 'sha256': original['sha256'],
            'bytes': original['bytes'], 'public_cargo_fresh': oracle_row['fresh']}
        actual_codegen[package] = compiled
    servers = [row for row in rows if row['target']['name'] == 'nazo-state-server'
        and row['target']['kind'] == ['bin'] and row.get('executable')]
    require(len(servers) == 1, 'raw Cargo final server artifact absent or ambiguous')
    server = servers[0]
    profile(server, expected_features['nazo-state-server'], test=False)
    server_codegen = match_invocation(server, invocations)
    require(server_codegen['argv'][0] == compiler_path, 'actual final-server compiler path differs')
    require(recorded_codegen_matches(identity['actual_codegen']['server'], server_codegen),
        'recorded final-server flags differ from actual rustc log')
    require(cfg_features(server_codegen['argv']) == expected_features['nazo-state-server'], 'actual server feature cfg differs')
    actual_codegen['server'] = server_codegen
    require(identity['artifact_files'][server['executable']]['sha256'] == identity['executables']['server']['sha256']
        and identity['artifact_files'][server['executable']]['bytes'] == identity['executables']['server']['bytes'],
        'actual Cargo server output is not the copied measured server')
    link = bind_command(evidence, commands, role + '/link-driver', identity['driver_codegen'])
    driver_argv = link['command']
    require(driver_argv[0] == compiler_path and link['cwd'] == manifest['source_directory'],
        'actual driver compiler/cwd differs from original native build')
    require(one_option(driver_argv, '--crate-name') == 'lua_path_bench' and one_option(driver_argv, '--edition') == '2024',
        'manual driver crate or edition differs')
    driver_codegen = native_codegen(driver_argv, final_link=True)
    actual_codegen['driver'] = {**driver_codegen, 'argv': driver_argv}
    externs = dependency_flags(driver_argv)
    require(set(externs) == EXTERNS, 'manual driver dependency inventory differs')
    for name, filename in externs.items():
        row, _ = library_row(rows, name, filename)
        matched = match_invocation(row, invocations, library_path=filename)
        require(matched['argv'][0] == compiler_path, 'actual driver dependency compiler differs')
        require(identity['actual_codegen'][name]['argv'] == matched['argv'], 'driver dependency differs from raw actual compile')
        require(filename in identity['artifact_files'], 'driver uses an absent original product dependency')
        actual_codegen['driver_extern/' + name] = matched
    require(driver_argv[-3:] == [OLD_ROOT + 'common/lua_path_bench.rs', '-o', manifest['target_directory'].rsplit('/target', 1)[0] + '/driver'],
        'actual manual driver source/output path differs')
    for name, expected in identity['common_driver_sources'].items():
        require(sources['common/' + name]['sha256'] == expected, 'actual common driver source identity differs')
    executables = {}
    for kind in ('server', 'driver'):
        item = identity['executables'][kind]
        require(item['path'] == OLD_ROOT + role + '/' + kind, 'recorded measured executable path differs')
        executables[kind] = evidence.body(role + '/' + kind, item, 'elf')
    public = []
    recorded = identity['public_oracles']['executed']
    require(len(recorded) == 2 and {row['target'] for row in recorded} == set(EXACTS), 'public exact recorded inventory differs')
    for target, exact in EXACTS.items():
        selected = [row for row in oracle_rows if row['target']['kind'] == ['test']
            and row['target']['name'] == target and row.get('executable')]
        require(len(selected) == 1, 'raw public test artifact missing or ambiguous')
        row = selected[0]
        profile(row, expected_features['nazo-state-server'], test=True)
        compiled = match_invocation(row, invocations)
        require(compiled['argv'][0] == compiler_path, 'actual public test compiler differs')
        require(cfg_features(compiled['argv']) == expected_features['nazo-state-server'], 'actual public test feature cfg differs')
        listing = bind_command(evidence, commands, role + '/public-' + target + '-list',
            [row['executable'], '--list', '--format', 'terse'])
        invocation = bind_command(evidence, commands, role + '/public-' + target,
            [row['executable'], exact, '--exact', '--test-threads=1', '--nocapture', '--color', 'never'])
        parsed_exact = exact_stdout(evidence.raw(role + '/public-' + target + '.stdout'), exact,
            evidence.raw(role + '/public-' + target + '-list.stdout'))
        declared = next(item for item in recorded if item['target'] == target)
        require(declared['artifact'] == row and recorded_codegen_matches(declared['codegen'], compiled)
            and declared['stdout_sha256'] == parsed_exact['stdout_sha256'] and declared['name'] == exact,
            'recorded public test differs from original raw Cargo/log/stdout evidence')
        # Test ELF hashes are explicitly limited: those bodies were not uploaded.
        require(not any(PurePosixPath(name).name == Path(row['executable']).name for name in evidence.members),
            'public test ELF body unexpectedly retained; update evidence scope')
        public.append({**parsed_exact, 'target': target, 'actual_profile': row['profile'],
            'actual_features': row['features'], 'actual_codegen': compiled,
            'original_command': invocation, 'original_list_command': listing,
            'test_ELF_sha256_recorded': declared['sha256'], 'test_ELF_body_available': False,
            'shared_runtime_bodies_independently_rehashed': True})
    comparison = evidence.obj(role + '/public-oracle-runtime-comparison.json')
    # Its schema is retained but is not used as the primary oracle above.
    require(isinstance(comparison, dict) and comparison, 'raw public-runtime comparison absent')
    manifest_outputs = {}
    for when in ('before', 'after'):
        name = role + '/source-manifest-' + when
        command = bind_command(evidence, commands, name)
        require(command['command'][1:] == ['tools/source_manifest.py', 'check'], 'source manifest command differs')
        result = evidence.obj(name + '.stdout')
        require(result.get('passed') is True and result.get('failures') == []
            and result.get('files') == sources[role + '/source_manifest_expected']['files'], 'raw source manifest gate differs from native tree')
        manifest_outputs[when] = {'result': result, 'raw': evidence.identity(name + '.stdout'), 'original_command': command}
    require(identity['sources_unchanged'] is True, 'original source-restoration record absent')
    return {'commit': identity['commit'], 'tree': identity['tree'], 'executables': executables,
        'runtime_bodies': measured, 'actual_runtime': actual_runtime, 'actual_codegen': actual_codegen,
        'actual_cargo': {'product': {key: value for key, value in parsed.items() if key != 'artifacts'},
            'public': {key: value for key, value in oracle_parse.items() if key != 'artifacts'}},
        'public_exacts': public, 'source_manifest_outputs': manifest_outputs,
        'dependency_feature_profile_signatures': artifact_signature(rows),
        'original_checkout_command': checkout, 'original_build_command': build,
        'original_link_command': link, 'original_public_build_command': public_build}


def run(args, output, receipt):
    evidence = OriginalEvidence(archive=args.archive, directory=args.evidence)
    try:
        if args.evidence:
            require(args.provenance is not None, 'directory mode requires verified original download provenance')
            provenance = json.loads(args.provenance.read_text())
            require(provenance.get('status') == 'verified' and provenance.get('run_id') == SOURCE_RUN
                and provenance.get('artifact_id') == ARTIFACT_ID and provenance.get('head_sha') == STUDY_HEAD
                and provenance.get('archive_bytes') == ARCHIVE_BYTES and provenance.get('archive_sha256') == ARCHIVE_SHA256,
                'directory-mode original download provenance differs')
            receipt['download_provenance'] = {'raw': file_identity(args.provenance), 'value': provenance}
        receipt['archive'] = {'bytes': ARCHIVE_BYTES, 'sha256': ARCHIVE_SHA256,
            'independently_rehashed_by_this_gate': evidence.archive is not None}
        require(evidence.identity('manifest.json')['sha256'] == MANIFEST_SHA256, 'original manifest differs from independently inspected failure')
        require(evidence.identity('evidence-sha256.jsonl')['sha256'] == INVENTORY_SHA256, 'original inventory differs from independently inspected failure')
        manifest = evidence.obj('manifest.json')
        (output / 'original-manifest.json').write_bytes(evidence.raw('manifest.json'))
        require(manifest['schema'] == 'pr158.lua-demand-ci.v1' and manifest['status'] == 'partial'
            and manifest['demand_ab_started'] is False and manifest['no_retry'] is True, 'original failure boundary differs')
        require(manifest['native_profile_overrides'] == {} and manifest['features_profiles_dependency_identity_equal'] is True,
            'original native build profile/dependency record differs')
        require(manifest['rustc'].splitlines()[0].startswith('rustc 1.100.0 ')
            and manifest['cargo'].splitlines()[0].startswith('cargo 1.100.0 '), 'original compiler version record differs')
        protocol_raw = evidence.raw('common/demand_protocol.json')
        protocol = json.loads(protocol_raw)
        require(hashlib.sha256(protocol_raw).hexdigest() == PROTOCOL_SHA256
            and hashlib.sha256(json.dumps(protocol, sort_keys=True, separators=(',', ':')).encode()).hexdigest() == PROTOCOL_CANONICAL_SHA256
            and protocol == manifest['protocol'], 'frozen protocol differs')
        receipt['protocol'] = {'bytes': len(protocol_raw), 'sha256': PROTOCOL_SHA256, 'canonical_sha256': PROTOCOL_CANONICAL_SHA256}
        originals = output / 'original-raw'; originals.mkdir(exist_ok=True)
        preserve = ['private-correctness-receipt.json', 'private-independent-audit.json', 'evidence-sha256.jsonl',
            'common/demand_protocol.json', 'demand-aa/runs.jsonl', 'demand-aa/partial.json', 'demand-aa/cell-0000/command.json',
            'demand-aa/cell-0000/driver.stdout', 'demand-aa/cell-0000/driver.stderr']
        for role in SOURCE_PAIR:
            preserve += [role + '/' + name for name in ('identity.json', 'cargo-build.stdout', 'cargo-build.stderr',
                'cargo-artifacts.json', 'rustc-invocations.jsonl', 'public-oracle-build.stdout', 'public-oracle-build.stderr',
                'public-oracle-runtime-comparison.json', 'source-manifest-before.stdout', 'source-manifest-after.stdout',
                'public-lua_runtime.stdout', 'public-lua_runtime.stderr', 'public-lua_runtime-list.stdout',
                'public-tcp.stdout', 'public-tcp.stderr', 'public-tcp-list.stdout')]
        for name in preserve:
            destination = originals / name; destination.parent.mkdir(exist_ok=True, parents=True)
            destination.write_bytes(evidence.raw(name))
        commands = {row['name']: row for row in manifest['commands']}
        require(len(commands) == len(manifest['commands']), 'original command names duplicated')
        receipt['original_command_order'] = original_command_order(manifest['commands'], manifest['started_ns'], manifest['finished_ns'])
        for name, command in commands.items():
            # Failed panel/audit receipts remain original failures. Only their
            # raw byte identities are checked here, never converted into pass.
            for stream in ('stdout', 'stderr'):
                item = command[stream]
                require(item['path'] == OLD_ROOT + name + '.' + stream
                    and evidence.identity(name + '.' + stream) == {key: item[key] for key in ('bytes', 'sha256')},
                    'original command stream binding differs: ' + name)
        observed = parse_lines(evidence.raw('demand-aa/runs.jsonl'))
        partial = evidence.obj('demand-aa/partial.json')
        require(len(observed) == 1 and observed[0]['cell'] == 0 and observed[0]['status'] == 'partial'
            and partial['failed_cell'] == 0 and partial['no_retry'] is True, 'original rejected measurement prefix differs')
        require(commands['demand-aa-panel']['exit_code'] == 1 and commands['demand-aa-partial-audit']['exit_code'] == 1,
            'original panel and original partial reader failure were not preserved')
        metadata = evidence.obj('demand-aa/metadata.json')
        require(commands['demand-aa-panel']['started_ns'] <= metadata['started_ns'] <= partial['finished_ns']
            <= commands['demand-aa-panel']['finished_ns'], 'original panel clock is not within its original command')
        require(not any(name.startswith('demand-ab/') for name in evidence.members), 'original artifact unexpectedly contains AB')
        receipt['original_prefix'] = {'observed_rows': 1, 'accepted_measurement_cells': 0,
            'row': observed[0], 'partial': partial, 'candidate_AB_executed': False}
        receipt['private_correctness_chain'] = verify_private(evidence, protocol)
        sources = native_sources(evidence, manifest, args.repository)
        write(output / 'sources.json', sources)
        results = {}
        for role in SOURCE_PAIR:
            results[role] = verify_role(role, evidence, manifest, commands, sources)
            write(output / ('compiled-' + role + '.json'), results[role])
        require(results['parent']['dependency_feature_profile_signatures'] == results['candidate']['dependency_feature_profile_signatures'],
            'actual whole product dependency feature/profile signatures differ between arms')
        inventory = parse_lines(evidence.raw('evidence-sha256.jsonl'))
        entries = {item['path']: item for item in inventory}
        require(len(entries) == len(inventory) and set(entries) == set(evidence.members) - {'evidence-sha256.jsonl'},
            'original complete evidence inventory differs from actual archive/directory')
        for name, item in entries.items():
            require(evidence.identity(name) == {key: item[key] for key in ('bytes', 'sha256')},
                'actual member differs from original inventory: ' + name)
        identities = {role: {'commit': value['commit'], 'tree': value['tree'], 'executables': value['executables'],
            'runtime_bodies': value['runtime_bodies'], 'public_exacts': [{key: exact[key] for key in
                ('target', 'exact', 'passed', 'failed', 'stdout_sha256', 'listing_sha256', 'test_ELF_body_available')}
                for exact in value['public_exacts']]} for role, value in results.items()}
        write(output / 'compiled-identities.json', identities)
        receipt.update(status='verified-compiled-inputs', original_manifest=evidence.identity('manifest.json'),
            original_inventory=evidence.identity('evidence-sha256.jsonl'), common_sources_verified=220,
            original_members_verified=len(entries), actual_ELF_bodies_verified=4, actual_runtime_rlib_bodies_verified=10,
            actual_public_exacts_verified=4, source_results=file_identity(output / 'sources.json'),
            compiled_identities=file_identity(output / 'compiled-identities.json'),
            role_results={role: file_identity(output / ('compiled-' + role + '.json')) for role in SOURCE_PAIR},
            original_compiler_host={key: manifest.get(key) for key in ('runner', 'cpu_topology', 'affinity', 'server_cpus',
                'driver_cpus', 'started', 'started_ns', 'finished_ns', 'rustc', 'cargo')},
            original_commands=manifest['commands'])
    finally:
        evidence.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    source = parser.add_mutually_exclusive_group(required=True)
    source.add_argument('--archive', type=Path)
    source.add_argument('--evidence', type=Path)
    parser.add_argument('--provenance', type=Path)
    parser.add_argument('--repository', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    output = args.output.resolve()
    if args.evidence:
        require(not output.is_relative_to(args.evidence.resolve()), 'gate output must be outside original evidence')
    output.mkdir(parents=True, exist_ok=False)
    receipt = {'schema': 'pr158.independent-demand-compiled-input-gate.v1', 'status': 'failed',
        'source_run': SOURCE_RUN, 'source_head': STUDY_HEAD, 'source_artifact_id': ARTIFACT_ID,
        'source_conclusion': 'failure', 'accepted_measurement_cells': 0, 'candidate_AB_executed': False,
        'product_executed_by_gate': False, 'private_tests_reexecuted': False, 'public_tests_reexecuted': False,
        'started_utc': datetime.now(timezone.utc).isoformat(), 'findings': [],
        'tool_sources': {name: file_identity(Path(__file__).with_name(name)) for name in ('demand_compiled_gate.py', 'demand_source.py')},
        'limits': ['This gate verifies immutable compiled inputs; the original run remains failed with zero accepted AA measurements.',
            'Original public test ELF bodies are absent; their raw Cargo/actual compile commands and named execution stdout are independently parsed, with shared runtime bodies rehashed.',
            'Original compiler host, commands and monotonic values are retained unchanged. A future host must record a separate execution envelope.',
            'No code in this artifact is executed by the gate; native Git reads are the only subprocesses.']}
    try:
        run(args, output, receipt)
    except Exception as error:
        receipt['findings'].append({'type': type(error).__name__, 'message': str(error)})
        (output / 'gate-error.traceback').write_text(traceback.format_exc())
    finally:
        receipt['finished_utc'] = datetime.now(timezone.utc).isoformat()
        write(output / 'receipt.json', receipt)
    print(json.dumps({key: receipt.get(key) for key in ('status', 'source_run', 'source_conclusion',
        'accepted_measurement_cells', 'actual_ELF_bodies_verified', 'actual_runtime_rlib_bodies_verified',
        'actual_public_exacts_verified', 'findings')}))
    return 0 if receipt['status'] == 'verified-compiled-inputs' else 1


if __name__ == '__main__':
    raise SystemExit(main())
