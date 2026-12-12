#!/usr/bin/env python3
"""Reparse retained raw gate evidence, including every actual ELF gzip body.

This verifier does not import run.py and does not accept a runner's recorded test
counts as evidence. No product process or compiler is launched by this file.
"""
import argparse
import gzip
import hashlib
import json
from pathlib import Path
import re
import shlex
import sys

HERE = Path(__file__).resolve().parent
FROZEN = json.loads((HERE / 'frozen.json').read_text())


def require(ok, why):
    if not ok:
        raise ValueError(why)


def load(path):
    return json.loads(path.read_text())


def pin(path):
    with path.open('rb') as source:
        return {'bytes': path.stat().st_size, 'sha256': hashlib.file_digest(source, 'sha256').hexdigest()}



def version_identity(text, program):
    """Parse the real -Vv stdout, retaining full reports separately from identity."""
    lines = text.splitlines()
    require(lines and re.fullmatch(re.escape(program) + r' ' + re.escape(FROZEN['toolchain']) + r'(?: \([^\r\n]+\))?', lines[0]), 'unexpected ' + program + ' version banner')
    fields = {}
    for line in lines[1:]:
        if not line.strip():
            continue
        key, separator, value = line.partition(':')
        require(separator and key not in fields and value.strip(), 'malformed/duplicate ' + program + ' verbose version field')
        fields[key] = value.strip()
    require(fields.get('release') == FROZEN['toolchain'] and fields.get('host') == FROZEN['host'], 'wrong ' + program + ' release/host')
    keys = ['release', 'host', 'commit-hash', 'commit-date']
    if program == 'rustc':
        require(fields.get('binary') == 'rustc', 'wrong rustc binary label')
        keys += ['binary', 'LLVM version']
    require(all(fields.get(key) for key in keys), 'incomplete ' + program + ' compiler identity')
    return {'banner': lines[0], **{key: fields[key] for key in keys}}, fields


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--root', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    result = {'schema': 'pr158-native-service-bridge-semantic-paired/v1', 'complete': False,
              'frozen': pin(HERE / 'frozen.json'), 'verifier': pin(Path(__file__)), 'cells': {}, 'pairs': {},
              'performance_accepted': False, 'normal_service_validated': False, 'failure': None}
    def save():
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(json.dumps(result, indent=2, sort_keys=True) + '\n')
    save()
    try:
        located = {}
        for path in args.root.rglob('cell.json'):
            cell = load(path)
            require(cell['cell'] not in located, 'duplicate cell artifact: ' + cell['cell'])
            located[cell['cell']] = (path.parent, cell)
        require(set(located) == set(FROZEN['cells']), ('missing/unexpected cell artifacts', sorted(located)))
        for name, (directory, cell) in sorted(located.items()):
            spec = FROZEN['cells'][name]
            role, config = spec['role'], spec['config']
            source, contract = FROZEN['roles'][role], FROZEN['configs'][config]
            execution = load(directory / 'execution.json')
            safe = load(directory / 'upload-manifest.json')
            require(safe['schema'] == 'pr158-native-service-bridge-safe-upload/v1' and safe['cell'] == name and safe['quiescent'] is True
                    and safe['scope'] == 'full' and safe['source_outputs_enumerated'] is True and safe['manifest_excludes_itself'], 'not a quiescent full evidence handoff')
            actual_files = sorted(str(p.relative_to(directory)) for p in directory.rglob('*') if p.is_file() and p.name != 'upload-manifest.json')
            require(actual_files == sorted(v['path'] for v in safe['files']), 'safe handoff inventory mismatch')
            for item in safe['files']:
                relative = Path(item['path'])
                require(not relative.is_absolute() and '..' not in relative.parts, 'invalid handoff path')
                require(pin(directory / relative) == {k: item[k] for k in ('bytes', 'sha256')}, 'safe handoff body mismatch')
            require(execution['complete'] and execution['failure'] is None and not execution['performance_accepted'], ('incomplete owner', name))
            owner = execution['runner']
            require(owner['complete'] and owner['exit_code'] == 0 and owner['waited'] and owner['quiescent']
                    and not owner['timed_out'] and owner['interruption'] is None and not owner['signals'], ('owner lifecycle', name))
            require(execution['target_cleanup'] == {'owned': True, 'removed': True, 'after_quiescence': True}, 'target not cleaned after quiescence')
            require(cell['complete'] and cell['failure'] is None and cell['target_created'] and cell['target_was_absent'], ('incomplete/freshness', name))
            require(cell['frozen'] == result['frozen'] and execution['frozen'] == result['frozen'], 'wrong frozen input')
            require(cell['helper'] == pin(HERE / 'run.py') == execution['runner_source'], 'runner source mismatch')
            require(cell['owned_helper'] == pin(HERE / 'owned.py') == execution['owned_source'], 'owned helper mismatch')
            require(cell['source_before'] == cell['source_after'], 'source changed')
            snap = cell['source_before']
            require(snap['head'] == source['checkout_head'] and snap['index_tree'] == source['index_tree'], 'wrong compiled source')
            require(snap['whole_manifest']['passed'] and snap['whole_manifest']['files'] == source['manifest_files'] and not snap['whole_manifest']['failures'], 'whole-source check failed')
            for rel, expected in source['changed_files'].items():
                require(snap['files'][rel] == {k: expected[k] for k in ('bytes', 'sha256', 'git_blob')}, ('compiled source pin', rel))
            commands = {c['name']: c for c in cell['commands']}
            require(len(commands) == len(cell['commands']), 'ambiguous command stages')
            for stage, c in commands.items():
                require(c['waited'] and not c['new_session'] and c['ended_unix'] >= c['started_unix'], 'incomplete command')
                require(pin(directory / (stage + '.stdout.log')) == c['stdout'] and pin(directory / (stage + '.stderr.log')) == c['stderr'], ('raw log pin', name, stage))
                require(c['exit_code'] == (101 if spec.get('negative') and stage.startswith('test-') else 0), ('unexpected actual exit', name, stage))
            text = lambda stage, stream='stdout': (directory / (stage + '.' + stream + '.log')).read_text()
            require(text('initial-head').strip() == source['checkout_head'] and text('initial-tree').strip() == source['checkout_tree'], 'raw source checkout identity')
            require(text('initial-parent').strip() == FROZEN['base'] and not text('initial-status'), 'raw source parent/status')
            for tag in ['source-before', 'source-after']:
                require(text(tag + '-tree').strip() == source['index_tree'] and text(tag + '-head').strip() == source['checkout_head'], 'raw staged tree/head identity')
                require(not text(tag + '-unstaged') and not text(tag + '-untracked'), 'unfrozen source modifications')
                checked = json.loads(text(tag + '-manifest'))
                require(checked == snap['whole_manifest'], 'raw manifest receipt differs')
            toolchain_identity, version_reports = {}, {}
            for program, stage in [('rustc', 'rust-version'), ('cargo', 'cargo-version')]:
                require(commands[stage]['argv'] == [program, '+' + FROZEN['toolchain'], '-Vv'], 'different actual version command')
                toolchain_identity[program], version_reports[program] = version_identity(text(stage), program)
            feature_args = contract['feature_args']
            expected_build = ['cargo', '+' + FROZEN['toolchain'], 'test', '--locked', '--offline', '-p', 'nazo-state-server', '--lib',
                              *feature_args, '--no-run', '--message-format=json', '-vv']
            require(commands['build']['argv'] == expected_build, 'different build recipe')
            messages, annotations = [], []
            for number, line in enumerate(text('build').splitlines(), 1):
                if not line.strip():
                    continue
                try:
                    message = json.loads(line)
                except json.JSONDecodeError:
                    require(re.fullmatch(r'\[[A-Za-z0-9_-]+ [0-9][^\]\r\n]*\] .*', line), ('unrecognized raw Cargo stdout', number))
                    annotations.append(line)
                    continue
                require(isinstance(message, dict) and isinstance(message.get('reason'), str), 'malformed Cargo message')
                messages.append(message)
            require(messages == load(directory / 'cargo-records.json'), 'parsed Cargo records mismatch')
            require(any(m.get('reason') == 'build-finished' and m.get('success') is True for m in messages), 'build never succeeded')
            artifacts = [m for m in messages if m.get('reason') == 'compiler-artifact']
            require(artifacts and all(m['fresh'] is False for m in artifacts), 'stale Cargo artifact')
            primary = [m for m in artifacts if m.get('executable') and m['target']['name'] == 'nazo_state_server' and m['profile']['test']]
            require(len(primary) == 1, 'ambiguous primary ELF producer')
            primary = primary[0]
            require(primary == cell['artifact'] and primary['features'] == sorted(contract['expected_features']), 'wrong primary features/producer')
            require(primary['profile']['opt_level'] == '0' and primary['profile']['debuginfo'] == 0 and primary['profile']['debug_assertions'] and primary['profile']['overflow_checks'], 'wrong semantic profile')
            require(Path(primary['target']['src_path']).resolve() == (Path(cell['source']) / 'crates/nazo-state-server/src/lib.rs').resolve(), 'wrong server source path')
            core = [m for m in artifacts if m['target']['name'] == 'nazo_state' and 'lib' in m['target']['kind'] and not m['profile']['test']]
            require(len(core) == 1, 'ambiguous actual core dependency')
            core = core[0]
            require(core == cell['core_dependency_artifact'] and core['features'] == sorted(contract['expected_core_features']), 'wrong core dependency features/producer')
            require(Path(core['target']['src_path']).resolve() == (Path(cell['source']) / 'src/lib.rs').resolve(), 'wrong core source path')
            require(core['profile']['opt_level'] == '0' and core['profile']['debuginfo'] == 0 and core['profile']['debug_assertions'] and core['profile']['overflow_checks'], 'wrong core semantic profile')
            rustc = []
            for line in text('build', 'stderr').splitlines():
                if 'Running ' + chr(96) not in line or '--crate-name ' not in line:
                    continue
                argv = shlex.split(line.split('Running ' + chr(96), 1)[1].removesuffix(chr(96)))
                crate = argv[argv.index('--crate-name') + 1]
                if crate not in ('nazo_state_server', 'nazo_state'):
                    continue
                actual = [argv[i+1] for i, token in enumerate(argv[:-1]) if token == '--cfg' and argv[i+1].startswith('feature="')]
                features = sorted(re.fullmatch(r'feature="([^"]+)"', value)[1] for value in actual)
                codes = [argv[i+1] for i, token in enumerate(argv[:-1]) if token == '-C']
                rustc.append({'name': crate, 'raw': line, 'features': features, 'codegen': codes, 'test': '--test' in argv})
            server_invocations = [r for r in rustc if r['name'] == 'nazo_state_server' and r['test']]
            core_invocations = [r for r in rustc if r['name'] == 'nazo_state' and not r['test']]
            require(len(server_invocations) == 1 and server_invocations[0]['features'] == sorted(contract['expected_features']), 'no fresh server rustc command')
            require(len(core_invocations) == 1 and core_invocations[0]['features'] == sorted(contract['expected_core_features']), 'no fresh core rustc command')
            for invocation in server_invocations + core_invocations:
                require(all(not code.startswith('opt-level=') or code == 'opt-level=0' for code in invocation['codegen']), 'non-O0 actual compiler invocation')
                require(not {'debug-assertions=off', 'overflow-checks=off'} & set(invocation['codegen']), 'unchecked actual compiler invocation')
            listed = sorted(line[:-6] for line in text('list').splitlines() if line.endswith(': test'))
            require(listed == cell['listed_names'] and len(listed) == len(set(listed)), 'raw libtest inventory')
            require(set(contract['required_exact']) <= set(listed), 'missing required exact names')
            require(sorted(n for n in listed if n.startswith('memory::tests::service_put_') or n == FROZEN['new_primary_test']) == sorted(contract['bridge_exact']), 'service bridge inventory')
            if spec.get('negative'):
                expected_tests = [[v['name']] for v in FROZEN['negative_controls'][role]['oracles']]
            else:
                selected = set(contract['required_exact'])
                for prefix in contract['prefixes']:
                    matches = {n for n in listed if n.startswith(prefix)}
                    require(matches, 'empty expected prefix')
                    selected |= matches
                expected_tests = [sorted(selected)]
            actual_tests = []
            for index, expected in enumerate(expected_tests):
                stage = f'test-{index:02d}'
                command = commands[stage]
                require(command['argv'] == [primary['executable'], *expected, '--exact', '--test-threads=1', '--show-output'], 'different exact libtest argv')
                stdout, stderr = text(stage), text(stage, 'stderr')
                parsed = re.findall(r'^test ([^\s]+) \.\.\. (ok|FAILED|ignored)(?:[^\n]*)$', stdout, re.M)
                desired = 'FAILED' if spec.get('negative') else 'ok'
                require(sorted(parsed) == sorted((n, desired) for n in expected), ('actual exact tests differ', name))
                summaries = re.findall(r'^test result: (ok|FAILED)\. (\d+) passed; (\d+) failed; (\d+) ignored; (\d+) measured; (\d+) filtered out;', stdout, re.M)
                require(len(summaries) == 1, 'missing actual libtest summary')
                state, passed, failed, ignored, measured, filtered = summaries[0]
                require(state == desired and int(passed) == (0 if spec.get('negative') else len(expected)) and int(failed) == (len(expected) if spec.get('negative') else 0)
                        and int(ignored) == int(measured) == 0, 'wrong raw test summary')
                observation = {'names': expected, 'status': desired, 'exit': command['exit_code'], 'raw_passed': int(passed), 'raw_failed': int(failed)}
                if spec.get('negative'):
                    oracle = FROZEN['negative_controls'][role]['oracles'][index]
                    panics = [(m[0], int(m[1]), m[3]) for m in re.findall(r'panicked at ([^\n]+?):(\d+):(\d+):\n([^\n]*)', stdout + '\n' + stderr)]
                    hits = [p for p in panics if oracle['panic_contains'] in p[2] and any(p[0].endswith(s['file']) and p[1] == s['line'] for s in oracle['assertion_sites'])]
                    require(hits, 'negative failure outside frozen target assertion')
                    observation['target_assertion_hits'] = hits
                actual_tests.append(observation)
            require(len(cell['tests']) == len(actual_tests), 'runner test claims differ')
            archive = directory / 'test.elf.gz'
            require(pin(archive) == {k: cell['elf_archive'][k] for k in ('bytes', 'sha256')}, 'archive body pin mismatch')
            digest, length, magic = hashlib.sha256(), 0, b''
            with gzip.open(archive, 'rb') as source_body:
                while data := source_body.read(1024*1024):
                    if not magic:
                        magic = data[:4]
                    digest.update(data)
                    length += len(data)
            require(magic == b'\x7fELF' and {'bytes': length, 'sha256': digest.hexdigest()} == {k: cell['elf'][k] for k in ('bytes', 'sha256')}, 'actual ELF body mismatch')
            deps = sorted([{'package': m['package_id'].replace(cell['source'], '${SOURCE}'), 'target': m['target']['name'], 'kind': m['target']['kind'],
                            'crate_types': m['target']['crate_types'], 'features': m['features'], 'profile': m['profile']}
                           for m in artifacts if m is not primary], key=lambda v: (v['package'], v['target'], v['kind']))
            require(deps == cell['dependency_contract'], 'actual dependency contract mismatch')
            result['cells'][name] = {'complete': True, 'source_head': snap['head'], 'source_tree': snap['index_tree'], 'actual_tests': actual_tests,
                 'root_features': primary['features'], 'root_profile': primary['profile'], 'core_features': core['features'], 'core_profile': core['profile'], 'dependency_contract': deps, 'root_lock': snap['root_lock'],
                 'toolchain_identity': toolchain_identity, 'raw_verbose_version_fields': version_reports,
                 'safe_upload_scope': safe['scope'], 'safe_upload_files_verified': len(safe['files']),
                 'elf_body': {'bytes': length, 'sha256': digest.hexdigest()}, 'cargo_producers': len(artifacts),
                 'actual_fresh_rustc': rustc, 'raw_commands_verified': len(commands), 'runner_exit': owner['exit_code'], 'quiescent': owner['quiescent']}
            save()
        for config in FROZEN['configs']:
            common, candidate = [result['cells'][role + '-' + config] for role in ['common', 'candidate']]
            for key in ['toolchain_identity', 'root_features', 'root_profile', 'dependency_contract', 'root_lock', 'core_features', 'core_profile']:
                require(common[key] == candidate[key], ('paired contract differs', config, key))
            cn = [v['names'] for v in common['actual_tests']]
            require(cn == [v['names'] for v in candidate['actual_tests']], 'paired exact test coverage differs')
            result['pairs'][config] = {'equivalent_compiler_dependency_contract': True, 'raw_rustc_cargo_identity_equal': True, 'same_exact_test_names': True,
                                      'executions_per_arm': sum(len(n) for n in cn), 'same_actual_core_feature_profile': True}
        for role, control in FROZEN['negative_controls'].items():
            names = {v['name'] for v in control['oracles']}
            config = control['config']
            for arm in ['common-' + config, 'candidate-' + config]:
                passed = {n for t in result['cells'][arm]['actual_tests'] for n in t['names'] if t['status'] == 'ok'}
                require(names <= passed, 'negative oracle lacks both passing unmutated controls')
            mutant = result['cells'][role + '-' + config]
            reference = result['cells']['candidate-' + config]
            for key in ['toolchain_identity', 'root_features', 'root_profile', 'core_features', 'core_profile', 'dependency_contract']:
                require(mutant[key] == reference[key], 'mutant compiler/dependency contract differs')
        result['complete'] = True
        result['scope'] = FROZEN['scope']
        save()
        print(json.dumps({'complete': True, 'cells': len(result['cells']), 'pairs': result['pairs'], 'actual_negative_assertions': sum(len(v['oracles']) for v in FROZEN['negative_controls'].values())}, sort_keys=True))
    except BaseException as error:
        result['failure'] = {'type': type(error).__name__, 'message': str(error)}
        save()
        raise


if __name__ == '__main__':
    require(sys.flags.optimize == 0, 'Python optimization must be disabled')
    main()
