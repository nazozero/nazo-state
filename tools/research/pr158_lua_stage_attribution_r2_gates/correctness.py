#!/usr/bin/env python3
"""Fresh full-default U6/D8 correctness; diagnostic cfg is explicit and separate."""
import sys
sys.dont_write_bytecode = True
import argparse
import json
from pathlib import Path
import re
import shlex
from cargo_messages import parse_cargo_output
from contract import (CORE_FEATURES, CORE_PACKAGES, LUA_PACKAGES, O0_PROFILE,
                      SERVER_FEATURES, DIAGNOSTIC_CFG, RUNTIME_INVENTORY,
                      arm_contract, configure_o0, helper_check, identity,
                      local_package, lock_registry, source_check)
from evidence import Evidence
from owned import require, save

CORE_SOURCE = 'src/lib.rs'
SERVER_SOURCE = 'crates/nazo-state-server/src/lib.rs'
BIN_SOURCE = 'crates/nazo-state-server/src/main.rs'


def rustc_contract(path, repo, primary, role):
    expected = {}
    for item in primary:
        row = item['artifact']
        key = (row['target']['name'].replace('-', '_'), item['relative_source'], row['profile']['test'])
        require(key not in expected, 'duplicate primary Cargo producer')
        expected[key] = item
    found = {}
    names = '|'.join(re.escape(key[0]) for key in sorted(expected))
    for raw in path.read_text().splitlines():
        line = raw.strip()
        if not (line.startswith('Running `') and line.endswith('`')):
            continue
        # Dependency build environments can contain multiline quoted values.
        # Select exact primary crate tokens before interpreting shell quoting;
        # every dependency still belongs to the complete Cargo JSON closure.
        if re.search(r'\s--crate-name (?:' + names + r')(?:\s|$)', line) is None:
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
                    and p.relative_to(repo).as_posix() in {x[1] for x in expected}]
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
        diagnostic_cfg = [value for value in cfg if value.startswith('nazo_research_')]
        require(diagnostic_cfg == ([DIAGNOSTIC_CFG] if role == 'native' else []),
                'actual compiler diagnostic cfg differs from U/D contract')
        check_cfg = []
        for i, word in enumerate(argv):
            if word == '--check-cfg':
                require(i + 1 < len(argv), 'rustc --check-cfg lacks its argument')
                check_cfg.append(argv[i + 1])
            elif word.startswith('--check-cfg='):
                check_cfg.append(word[len('--check-cfg='):])
        diagnostic_check = [value for value in check_cfg if DIAGNOSTIC_CFG in value]
        require(diagnostic_check == (['cfg(' + DIAGNOSTIC_CFG + ')'] if role == 'native' else []),
                'actual compiler diagnostic declaration differs')
        found[key] = {'name': name, 'relative_source': relative, 'test': is_test, 'kind': kind,
                      'argv': argv, 'codegen_options': options, 'actual_cfg': cfg, 'actual_features': features,
                      'actual_check_cfg': check_cfg, 'diagnostic_cfg': diagnostic_cfg}
    require(set(found) == set(expected), 'missing actual fresh primary rustc invocation')
    return sorted(found.values(), key=lambda row: (row['relative_source'], row['test']))


def cargo_contract(directory, repo, target, role):
    wanted = arm_contract(role)
    target_names = list(dict.fromkeys(row['target'] for row in wanted['exact_tests']))
    test_sources = {name: 'crates/nazo-state-server/tests/' + name + '.rs' for name in target_names}
    required = {(CORE_SOURCE, 'lib', False), (SERVER_SOURCE, 'lib', False)}
    required |= {(path, 'test', True) for path in test_sources.values()}
    allowed = required | {(BIN_SOURCE, 'bin', False)}
    messages, annotations = parse_cargo_output((directory / 'runner.stdout.log').read_text())
    save(directory / 'parsed-cargo.json', {'messages': messages, 'build_script_annotations': annotations})
    finished = [row for row in messages if row['reason'] == 'build-finished']
    require(len(finished) == 1 and finished[0].get('success') is True, 'Cargo did not succeed exactly once')
    artifacts = [row for row in messages if row['reason'] == 'compiler-artifact']
    require(artifacts, 'no actual Cargo artifacts')
    local, normalized, first_party, primary, manifests = [], [], [], [], {}
    for row in artifacts:
        source = Path(row['target']['src_path']).resolve()
        if source.is_relative_to(repo):
            package, manifest = local_package(repo, source)
            require(row['fresh'] is False, 'stale local producer: ' + package)
            manifests[str(manifest.relative_to(repo))] = identity(manifest)
            local.append({'package': package, 'artifact': row})
            if row['target']['kind'] != ['custom-build']:
                require(len(row['target']['kind']) == 1, 'unexpected local target kind')
                relative, kind = source.relative_to(repo).as_posix(), row['target']['kind'][0]
                features = sorted(row['features'])
                require(all(row['profile'][k] == v for k, v in O0_PROFILE.items()), 'local Cargo O0 profile differs')
                item = {'package': package, 'relative_source': relative, 'kind': kind,
                        'features': features, 'artifact': row}
                first_party.append(item)
                if package in {'nazo-state', 'nazo-state-server'}:
                    key = (relative, kind, row['profile']['test'])
                    require(key in allowed, 'unrequested primary producer: ' + repr(key))
                    expected = CORE_FEATURES if package == 'nazo-state' else SERVER_FEATURES
                    require(features == expected, 'primary feature closure differs from full default')
                    if row.get('executable'):
                        require(Path(row['executable']).resolve(strict=True).is_relative_to(target), 'foreign executable')
                    primary.append(item)
                else:
                    require(kind == 'lib' and row['profile']['test'] is False,
                            'unrequested local non-product target')
        else:
            require(not row['package_id'].startswith('path+'), 'unfrozen external path dependency')
        normalized.append({'package_id': row['package_id'].replace(str(repo), '${SOURCE}'),
                           'target': {key: row['target'][key] for key in ['name', 'kind', 'crate_types']},
                           'features': sorted(row['features']), 'profile': row['profile']})
    packages = {row['package'] for row in local}
    require(packages == CORE_PACKAGES | LUA_PACKAGES,
            'actual repository dependency closure differs: ' + repr(sorted(packages)))
    keys = [(x['relative_source'], x['kind'], x['artifact']['profile']['test']) for x in primary]
    require(len(set(keys)) == len(keys) and required <= set(keys) <= allowed,
            'missing/duplicate primary library/integration producers')
    tests = {}
    for label, relative in test_sources.items():
        rows = [x['artifact'] for x in primary if x['relative_source'] == relative and x['artifact']['profile']['test']]
        require(len(rows) == 1 and rows[0].get('executable'), 'missing actual test ELF: ' + label)
        tests[label] = rows[0]
    commands = rustc_contract(directory / 'runner.stderr.log', repo, first_party, role)
    return {'actual_artifacts': artifacts, 'local_producers': local, 'local_manifests': manifests,
            'primary_producers': primary, 'first_party_producers': first_party, 'rustc_commands': commands,
            'normalized_closure': sorted(normalized, key=lambda row: json.dumps(row, sort_keys=True)),
            'test_executables': tests, 'fresh_all_local': True,
            'unexecuted_binary_body_retained': False}


def actual_test(evidence, repo, executable, label, name):
    stage_name = label + '-' + name.rsplit('::', 1)[-1]
    row = {'name': name, 'elf_label': label, 'complete': False, 'passed': False}
    evidence.record['test_runs'].append(row)
    evidence.checkpoint()
    try:
        directory = evidence.stage(stage_name, [str(executable), name, '--exact', '--nocapture', '--test-threads=1'], repo, 120)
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
    require(not row['panic_headers'], 'these ordinary lifecycle tests permit no Rust thread panic')
    row['complete'] = True
    row['passed'] = True
    evidence.checkpoint()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ['repo', 'harness', 'target', 'output']:
        parser.add_argument('--' + name, type=Path, required=True)
    parser.add_argument('--role', choices=['parent', 'native'], required=True)
    args = parser.parse_args()
    repo, harness, target, output = (getattr(args, k).resolve() for k in ['repo', 'harness', 'target', 'output'])
    wanted = arm_contract(args.role)
    evidence = Evidence(output, args.role, 'o0-stage-correctness', 60 * 60)
    evidence.record['expected_test_count'] = wanted['actual_passes_required']
    evidence.record['planned_tests'] = wanted['exact_tests']
    try:
        for path in [harness, target, output]:
            require(path != repo and not path.is_relative_to(repo), 'source must not contain helper/target/evidence')
        require(not target.exists() and target != output and not target.is_relative_to(output)
                and not output.is_relative_to(target), 'target must be fresh and disjoint')
        target.mkdir()
        evidence.record['helper'] = helper_check(harness)
        evidence.record['source_before'] = source_check(repo, args.role)
        evidence.record['registry_lock_checksums'] = lock_registry(repo)
        evidence.record['environment'] = configure_o0(target, args.role)
        evidence.stage('manifest-before', [sys.executable, 'tools/source_manifest.py', 'check'], repo, 120)
        directory = evidence.stage('rustc-version', ['rustc', '+1.100.0', '-Vv'], repo, 60)
        rustc = (directory / 'runner.stdout.log').read_text()
        require('release: 1.100.0\n' in rustc and '0ef1bc386' in rustc
                and 'host: x86_64-unknown-linux-gnu\n' in rustc, 'unexpected actual compiler/host')
        evidence.record['rustc'] = rustc
        directory = evidence.stage('cargo-version', ['cargo', '+1.100.0', '-V'], repo, 60)
        evidence.record['cargo'] = (directory / 'runner.stdout.log').read_text()
        if wanted['format_files']:
            evidence.stage('format', ['rustfmt', '+1.100.0', '--edition', '2024', '--check',
                           '--config', 'skip_children=true', *wanted['format_files']], repo, 60)
        build_dir = evidence.stage('default-build', wanted['build_command'], repo, 45 * 60)
        build = cargo_contract(build_dir, repo, target, args.role)
        evidence.record['build'] = build
        executables = {label: evidence.keep_elf(label, row['executable'], target)
                       for label, row in build['test_executables'].items()}
        # Cargo may also emit the server binary for integration tests. Retain its
        # real producer/body, but never execute that additional binary here.
        for item in build['primary_producers']:
            if item['kind'] == 'bin':
                evidence.keep_elf('unexecuted-server-bin', item['artifact']['executable'], target)
                build['unexecuted_binary_body_retained'] = True
        evidence.record['actual_oracle_rosters'] = {}
        for label, executable in executables.items():
            filters = ['protocol::lua_bootstrap::'] if label == 'tcp' else []
            listed = evidence.stage('list-' + label, [str(executable), *filters, '--list', '--format=terse'], repo, 60)
            names = sorted(line.removesuffix(': test') for line in (listed / 'runner.stdout.log').read_text().splitlines()
                           if line.endswith(': test'))
            expected = (RUNTIME_INVENTORY if label == 'lua_runtime' else
                        [row['test'] for row in wanted['exact_tests'] if row['target'] == label])
            evidence.record['actual_oracle_rosters'][label] = names
            require(names == sorted(expected), 'actual test ELF roster differs: ' + label)
        # U finishes its six original tests before CI schedules D. The fourth
        # existing lua_runtime test is inventoried only; it is never invoked.
        for row in wanted['exact_tests']:
            label, name = row['target'], row['test']
            try:
                actual_test(evidence, repo, executables[label], label, name)
            except BaseException as error:
                evidence.failure(label + ':' + name, error)
            if evidence.interrupted or not evidence.quiescent():
                break
        require(evidence.quiescent(), 'cannot inspect ELF/source while a writer is uncertain')
        for label, body in evidence.record['elf_bodies'].items():
            require(identity(body['actual_path']) == body['body'], 'actual ELF changed after tests: ' + label)
        evidence.record['source_after'] = source_check(repo, args.role)
        require(evidence.record['source_before'] == evidence.record['source_after'], 'source changed during gate')
        evidence.stage('manifest-after', [sys.executable, 'tools/source_manifest.py', 'check'], repo, 120)
        expected_runs = [(row['target'], row['test']) for row in wanted['exact_tests']]
        actual_runs = [(row['elf_label'], row['name']) for row in evidence.record['test_runs']]
        require(actual_runs == expected_runs and all(row['complete'] for row in evidence.record['test_runs']),
                'exact execution roster is incomplete')
        evidence.record['actual_passed_tests'] = sum(row['passed'] for row in evidence.record['test_runs'])
        require(evidence.record['actual_passed_tests'] == wanted['actual_passes_required'], 'wrong actual pass count')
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
