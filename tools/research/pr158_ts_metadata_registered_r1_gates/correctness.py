#!/usr/bin/env python3
"""Fresh registered-metadata libtest/TCP/embedded producers; exactly 62 positive gates."""
import sys
sys.dont_write_bytecode = True
import argparse
import json
from pathlib import Path
import re
import shlex
from cargo_messages import parse_cargo_output
from contract import (CORE_PACKAGES, LUA_PACKAGES, O0_PROFILE, PROFILES, configure_o0,
                      helper_check, identity, local_package, lock_registry, source_check)
from evidence import Evidence
from owned import require, save

CORE_SOURCE = 'src/lib.rs'
SERVER_SOURCE = 'crates/nazo-state-server/src/lib.rs'
TCP_SOURCE = 'crates/nazo-state-server/tests/tcp.rs'
EMBEDDED_SOURCE = 'crates/nazo-state-server/tests/embedded_commands.rs'
BIN_SOURCE = 'crates/nazo-state-server/src/main.rs'
REQUIRED_PRIMARY = {
    (CORE_SOURCE, 'lib', False), (SERVER_SOURCE, 'lib', False),
    (SERVER_SOURCE, 'lib', True), (TCP_SOURCE, 'test', True),
    (EMBEDDED_SOURCE, 'test', True), (BIN_SOURCE, 'bin', False),
}
# The TCP integration tests launch this exact Cargo-built server binary.
ALLOWED_PRIMARY = REQUIRED_PRIMARY


def rustc_contract(path, repo, primary):
    expected = {}
    for item in primary:
        row = item['artifact']
        key = (row['target']['name'].replace('-', '_'), item['relative_source'], row['profile']['test'])
        require(key not in expected, 'duplicate primary Cargo producer')
        expected[key] = item
    found = {}
    for raw in path.read_text().splitlines():
        line = raw.strip()
        if not (line.startswith('Running `') and line.endswith('`')):
            continue
        # Dependency build environments can contain multiline quoted values.
        # Select exact primary crate tokens before interpreting shell quoting;
        # every dependency still belongs to the complete Cargo JSON closure.
        if re.search(r'\s--crate-name (?:nazo_state|nazo_state_server|tcp|embedded_commands)(?:\s|$)', line) is None:
            continue
        words = shlex.split(line[len('Running `'):-1])
        starts = [i for i, word in enumerate(words) if '=' not in word and Path(word).name == 'rustc']
        if len(starts) != 1:
            continue
        argv = words[starts[0]:]
        if '--crate-name' not in argv:
            continue
        name = argv[argv.index('--crate-name') + 1]
        source_args = [(repo / word).resolve() for word in argv if word.endswith('.rs')]
        selected = [p for p in source_args if p.is_relative_to(repo)
                    and p.relative_to(repo).as_posix() in {x[0] for x in ALLOWED_PRIMARY}]
        if not selected:
            continue
        require(len(source_args) == 1 and len(selected) == 1, 'ambiguous primary rustc source')
        relative = selected[0].relative_to(repo).as_posix()
        is_test = '--test' in argv
        key = (name, relative, is_test)
        require(key in expected and key not in found, 'unexpected or duplicate actual primary rustc command')
        item = expected[key]
        kind = 'test' if is_test else (argv[argv.index('--crate-type') + 1] if '--crate-type' in argv else 'bin')
        require(kind == ('test' if is_test else item['kind']), 'actual rustc crate kind differs from Cargo')
        options = {}
        for i, word in enumerate(argv):
            option = argv[i + 1] if word == '-C' else word[2:] if word.startswith('-C') else None
            if option:
                option_key, _, value = option.partition('=')
                options.setdefault(option_key, []).append(value or True)
        for option_key, value in [('codegen-units', '256'), ('lto', 'off')]:
            require(options.get(option_key) == [value], 'O0 rustc contract differs: ' + option_key)
        for option_key in ['opt-level', 'debuginfo']:
            require(options.get(option_key, ['0']) == ['0'], 'unexpected optimization/debug profile')
        for option_key in ['debug-assertions', 'overflow-checks']:
            require(option_key not in options or options[option_key] in (['on'], ['yes'], ['true']), 'checks disabled')
        require(not {'target-cpu', 'target-feature'}.intersection(options), 'CPU specialization is not allowed')
        require(options.get('panic', ['unwind']) == ['unwind'], 'unwind contract changed')
        cfg = []
        for i, word in enumerate(argv):
            if word == '--cfg':
                require(i + 1 < len(argv), 'rustc --cfg lacks its argument')
                cfg.append(argv[i + 1])
            elif word.startswith('--cfg='):
                cfg.append(word[len('--cfg='):])
        features = []
        for value in cfg:
            if value.startswith('feature='):
                match = re.fullmatch(r'feature="([^"\\]+)"', value)
                require(match is not None, 'unrecognized actual feature cfg')
                features.append(match[1])
        features.sort()
        require(features == item['features'] == sorted(item['artifact']['features']),
                'actual rustc cfg differs from exact profile/Cargo feature closure')
        found[key] = {'name': name, 'relative_source': relative, 'test': is_test, 'kind': kind,
                      'argv': argv, 'codegen_options': options, 'actual_cfg': cfg, 'actual_features': features}
    require(set(found) == set(expected), 'missing actual fresh primary rustc invocation')
    return sorted(found.values(), key=lambda row: (row['relative_source'], row['test']))


def cargo_contract(directory, repo, target, profile_name):
    profile = PROFILES[profile_name]
    messages, annotations = parse_cargo_output((directory / 'runner.stdout.log').read_text())
    save(directory / 'parsed-cargo.json', {'messages': messages, 'build_script_annotations': annotations})
    finished = [row for row in messages if row['reason'] == 'build-finished']
    require(len(finished) == 1 and finished[0].get('success') is True, 'Cargo did not succeed exactly once')
    artifacts = [row for row in messages if row['reason'] == 'compiler-artifact']
    require(artifacts, 'no actual Cargo artifacts')
    local, normalized, primary, manifests = [], [], [], {}
    for row in artifacts:
        source = Path(row['target']['src_path']).resolve()
        if source.is_relative_to(repo):
            package, manifest = local_package(repo, source)
            require(row['fresh'] is False, 'stale local producer: ' + package)
            manifests[str(manifest.relative_to(repo))] = identity(manifest)
            local.append({'package': package, 'artifact': row})
            if package in {'nazo-state', 'nazo-state-server'} and row['target']['kind'] != ['custom-build']:
                require(len(row['target']['kind']) == 1, 'unexpected primary target kind')
                relative = source.relative_to(repo).as_posix()
                kind = row['target']['kind'][0]
                key = (relative, kind, row['profile']['test'])
                require(key in ALLOWED_PRIMARY, 'unrequested primary producer: ' + repr(key))
                features = profile['expected_core_features'] if package == 'nazo-state' else profile['expected_server_features']
                require(sorted(row['features']) == features, 'Cargo feature closure differs from selected profile')
                require(all(row['profile'][k] == v for k, v in O0_PROFILE.items()), 'Cargo O0 profile differs')
                if row.get('executable'):
                    require(Path(row['executable']).resolve(strict=True).is_relative_to(target), 'foreign primary executable')
                primary.append({'package': package, 'relative_source': relative, 'kind': kind,
                                'features': features, 'artifact': row})
        else:
            require(not row['package_id'].startswith('path+'), 'unfrozen external path dependency')
        normalized.append({'package_id': row['package_id'].replace(str(repo), '${SOURCE}'),
                           'target': {key: row['target'][key] for key in ['name', 'kind', 'crate_types']},
                           'features': sorted(row['features']), 'profile': row['profile']})
    packages = {row['package'] for row in local}
    require(packages == CORE_PACKAGES | (LUA_PACKAGES if 'lua' in profile['expected_server_features'] else set()),
            'actual repository dependency closure differs: ' + repr(sorted(packages)))
    keys = [(x['relative_source'], x['kind'], x['artifact']['profile']['test']) for x in primary]
    require(len(set(keys)) == len(keys) and REQUIRED_PRIMARY <= set(keys) <= ALLOWED_PRIMARY,
            'missing/duplicate primary lib/test producers')
    tests = {}
    for label, relative in [('server-lib-test', SERVER_SOURCE), ('tcp-integration', TCP_SOURCE),
                            ('embedded-commands-integration', EMBEDDED_SOURCE)]:
        rows = [x['artifact'] for x in primary if x['relative_source'] == relative and x['artifact']['profile']['test']]
        require(len(rows) == 1 and rows[0].get('executable'), 'missing actual test ELF producer: ' + label)
        tests[label] = rows[0]
    servers = [x['artifact'] for x in primary if x['relative_source'] == BIN_SOURCE and x['kind'] == 'bin']
    require(len(servers) == 1 and servers[0].get('executable'), 'missing actual TCP server producer')
    tests['server-bin'] = servers[0]
    commands = rustc_contract(directory / 'runner.stderr.log', repo, primary)
    return {'actual_artifacts': artifacts, 'local_producers': local, 'local_manifests': manifests,
            'primary_producers': primary, 'rustc_commands': commands,
            'normalized_closure': sorted(normalized, key=lambda row: json.dumps(row, sort_keys=True)),
            'test_executables': tests, 'fresh_all_local': True,
            'tcp_server_body_retained': True}


def actual_test(evidence, repo, executable, label, name):
    stage_name = label + '-' + name.rsplit('::', 1)[-1]
    row = {'name': name, 'elf_label': label, 'complete': False, 'passed': False}
    evidence.record['test_runs'].append(row)
    evidence.checkpoint()
    try:
        directory = evidence.stage(stage_name, [str(executable), name, '--exact', '--nocapture', '--test-threads=1'], repo, 240)
    finally:
        stage = next((x for x in evidence.record['stages'] if x['name'] == stage_name), {})
        row['exit_code'] = stage.get('exit_code')
        if stage.get('quiescent'):
            directory = evidence.private / stage_name
            stdout = (directory / 'runner.stdout.log').read_text()
            stderr = (directory / 'runner.stderr.log').read_text()
            row['announced_tests'] = [int(x) for x in re.findall(r'^running ([0-9]+) tests?$', stdout, re.MULTILINE)]
            row['announced_names'] = re.findall(r'^test (' + re.escape(name) + r') \.\.\.', stdout, re.MULTILINE)
            row['actual_summary'] = re.findall(r'test result: (ok|FAILED)\. ([0-9]+) passed; ([0-9]+) failed; ([0-9]+) ignored; ([0-9]+) measured; ([0-9]+) filtered out', stdout)
            row['panic_headers'] = re.findall(r'^thread [^\n]+ panicked at[^\n]*$', stdout + '\n' + stderr, re.MULTILINE)
        evidence.checkpoint()
    require(stage.get('waited') is True and stage.get('quiescent') is True
            and stage.get('exit_code') == 0 and not stage.get('timed_out')
            and stage.get('interruption') is None and not stage.get('signals') and not evidence.interrupted,
            'test did not finish successfully in its reaped owner')
    require(row['announced_tests'] == [1] and row['announced_names'] == [name], 'exact test did not run once with its name')
    require(len(row['actual_summary']) == 1 and row['actual_summary'][0][:5] == ('ok', '1', '0', '0', '0'),
            'wrong test result, zero/ignored or failed tests')
    require(not row['panic_headers'], 'these ordinary metadata/TS tests permit no Rust thread panic')
    row['complete'] = True
    row['passed'] = True
    evidence.checkpoint()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ['repo', 'harness', 'target', 'output']:
        parser.add_argument('--' + name, type=Path, required=True)
    parser.add_argument('--role', choices=['parent', 'candidate'], required=True)
    parser.add_argument('--profile', choices=sorted(PROFILES), required=True)
    args = parser.parse_args()
    repo, harness, target, output = (getattr(args, k).resolve() for k in ['repo', 'harness', 'target', 'output'])
    profile = PROFILES[args.profile]
    evidence = Evidence(output, args.role, 'o0-ts-metadata-registered-' + args.profile, 60 * 60)
    evidence.record['profile'] = args.profile
    evidence.record['expected_test_count'] = profile['positive_tests_per_arm']
    try:
        for path in [harness, target, output]:
            require(path != repo and not path.is_relative_to(repo), 'source must not contain helper/target/evidence')
        require(not target.exists() and target != output and not target.is_relative_to(output)
                and not output.is_relative_to(target), 'target must be fresh and disjoint')
        target.mkdir()
        evidence.record['helper'] = helper_check(harness)
        evidence.record['source_before'] = source_check(repo, args.role)
        evidence.record['registry_lock_checksums'] = lock_registry(repo)
        evidence.record['environment'] = configure_o0(target)
        evidence.stage('manifest-before', [sys.executable, 'tools/source_manifest.py', 'check'], repo, 120)
        directory = evidence.stage('rustc-version', ['rustc', '+1.100.0', '-Vv'], repo, 60)
        rustc = (directory / 'runner.stdout.log').read_text()
        require('release: 1.100.0\n' in rustc and '0ef1bc386' in rustc
                and 'host: x86_64-unknown-linux-gnu\n' in rustc, 'unexpected actual compiler/host')
        evidence.record['rustc'] = rustc
        directory = evidence.stage('cargo-version', ['cargo', '+1.100.0', '-V'], repo, 60)
        evidence.record['cargo'] = (directory / 'runner.stdout.log').read_text()
        evidence.stage('format', ['rustfmt', '+1.100.0', '--edition', '2024', '--check', '--config', 'skip_children=true',
                                  'crates/nazo-state-server/src/commands/metadata.rs'], repo, 60)
        build_dir = evidence.stage('build', ['cargo', '+1.100.0', 'test', '--locked', '-p', 'nazo-state-server',
                    '--lib', '--test', 'tcp', '--test', 'embedded_commands', *profile['feature_args'], '--no-run',
                    '--message-format=json-render-diagnostics', '-vv'], repo, 45 * 60)
        build = cargo_contract(build_dir, repo, target, args.profile)
        evidence.record['build'] = build
        executables = {label: evidence.keep_elf(label, row['executable'], target)
                       for label, row in build['test_executables'].items()}
        evidence.record['actual_oracle_rosters'] = {}
        groups = [(group['label'], group['exact']) for group in profile['groups']]
        evidence.record['selected_oracle_rosters'] = {}
        for label, expected in groups:
            listed = evidence.stage('list-' + label, [str(executables[label]), '--list', '--format=terse'], repo, 60)
            names = sorted(line.removesuffix(': test') for line in (listed / 'runner.stdout.log').read_text().splitlines()
                           if line.endswith(': test'))
            evidence.record['actual_oracle_rosters'][label] = names
            require(len(names) == len(set(names)) and set(expected) <= set(names),
                    'missing or duplicate selected name in actual ELF inventory: ' + label)
            evidence.record['selected_oracle_rosters'][label] = [name for name in names if name in expected]
            require(evidence.record['selected_oracle_rosters'][label] == sorted(expected), 'selected roster differs')
        for label, names in groups:
            for name in names:
                try:
                    actual_test(evidence, repo, executables[label], label, name)
                except BaseException as error:
                    evidence.failure(label + ':' + name, error)
                if evidence.interrupted or not evidence.quiescent():
                    break
            if evidence.interrupted or not evidence.quiescent():
                break
        require(evidence.quiescent(), 'cannot inspect evidence with uncertain owned writers')
        for label, body in evidence.record['elf_bodies'].items():
            require(identity(body['actual_path']) == body['body'], 'test ELF changed after execution: ' + label)
        evidence.record['source_after'] = source_check(repo, args.role)
        require(evidence.record['source_before'] == evidence.record['source_after'], 'source changed during gate')
        evidence.stage('manifest-after', [sys.executable, 'tools/source_manifest.py', 'check'], repo, 120)
        expected_order = [(label, name) for label, names in groups for name in names]
        actual_order = [(row['elf_label'], row['name']) for row in evidence.record['test_runs']]
        require(actual_order == expected_order and all(row['complete'] and row['passed'] for row in evidence.record['test_runs']),
                'incomplete or failed exact test roster')
        evidence.record['actual_passed_tests'] = len(expected_order)
        require(len(expected_order) == profile['positive_tests_per_arm'], 'planned count differs')
        evidence.record['contracts_validated'] = True
    except BaseException as error:
        evidence.failure('gate', error)
        if evidence.quiescent():
            try:
                evidence.record['source_after_failure'] = source_check(repo, args.role)
            except BaseException as source_error:
                evidence.failure('source-after-failure', source_error)
    return evidence.finish()


if __name__ == '__main__':
    raise SystemExit(main())
