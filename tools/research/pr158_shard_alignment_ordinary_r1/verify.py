#!/usr/bin/env python3
"""Independently reparse the ordinary paired raw logs and four actual ELF bodies.

No compiler or product process is started. Every accepted test must exit zero;
layout growth, absent output, timeouts and incomplete owners remain failures.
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


def require(value, message):
    if not value:
        raise ValueError(message)


def load(path):
    return json.loads(path.read_text())


def pin(path):
    with path.open('rb') as source:
        return {'bytes': path.stat().st_size, 'sha256': hashlib.file_digest(source, 'sha256').hexdigest()}


def version_identity(text, program):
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


def check_handoff(directory, config, frozen_pin):
    safe, execution = [load(directory / name) for name in ['upload-manifest.json', 'execution.json']]
    require(safe['schema'] == 'pr158-shard-alignment-safe-upload/v1' and safe['config'] == config
            and safe['quiescent'] is True and safe['scope'] == 'full'
            and safe['source_outputs_enumerated'] is True and safe['manifest_excludes_itself'], 'not a stable full handoff')
    require(not any(path.is_symlink() for path in directory.rglob('*')), 'unexpected evidence symlink')
    files = sorted(str(path.relative_to(directory)) for path in directory.rglob('*')
                   if path.is_file() and path.name != 'upload-manifest.json')
    require(files == sorted(item['path'] for item in safe['files']), 'safe handoff inventory differs')
    for item in safe['files']:
        path = Path(item['path'])
        require(not path.is_absolute() and '..' not in path.parts, 'invalid handoff path')
        require(pin(directory / path) == {key: item[key] for key in ['bytes', 'sha256']}, 'retained raw file differs')
    require(execution['schema'] == 'pr158-shard-alignment-ordinary-owned/v1' and execution['config'] == config
            and execution['complete'] is True and execution['failure'] is None and not execution['performance_accepted'], 'incomplete owner')
    require(execution['frozen'] == frozen_pin and execution['runner_source'] == pin(HERE / 'run.py')
            and execution['owned_source'] == pin(HERE / 'owned.py'), 'different owner source')
    owner = execution['runner']
    require(owner['complete'] and owner['exit_code'] == 0 and owner['waited'] and owner['quiescent']
            and not owner['timed_out'] and owner['interruption'] is None and not owner['signals'], 'owner did not end cleanly')
    require(execution['target_cleanup'] == {'owned': True, 'removed': True, 'after_quiescence': True}, 'owned target cleanup incomplete')
    return execution, len(files)


def check_cell(directory, role, config, execution, result):
    name = role + '-' + config
    cell = load(directory / 'cell.json')
    source, contract = FROZEN['roles'][role], FROZEN['configs'][config]
    require(cell['cell'] == name and cell['role'] == role and cell['config'] == config
            and cell['complete'] is True and cell['phase'] == 'complete' and cell['failure'] is None, 'incomplete cell')
    require(cell['target_created'] and cell['target_was_absent'], 'not a new owned target')
    require(cell['performance_executions'] == 0 and cell['normal_profile_build'] is False, 'unexpected execution scope')
    require(cell['frozen'] == result['frozen'] and cell['helper'] == execution['runner_source']
            and cell['owned_helper'] == execution['owned_source'], 'cell helper source differs')
    require(Path(cell['target']).name == role and Path(cell['target']).is_absolute(), 'wrong per-role target')
    for key, value in FROZEN['environment'].items():
        require(cell['environment']['set'].get(key) == value, ('wrong compile environment', key))
    require(cell['environment']['set']['CARGO_TARGET_DIR'] == cell['target'], 'compile target differs')
    snap = cell['source_before']
    require(snap == cell['source_after_layout'] == cell['source_after'], 'source changed during gates')
    require(snap['head'] == source['checkout_head'] and snap['index_tree'] == source['index_tree'], 'wrong compiled source')
    require(snap['whole_manifest']['passed'] and snap['whole_manifest']['files'] == source['manifest_files']
            and not snap['whole_manifest']['failures'], 'full source manifest failed')
    require(snap['root_lock'] == FROZEN['root_lock'] and snap['root_manifest'] == FROZEN['root_manifest'], 'root build inputs changed')
    require(set(snap['files']) == set(source['changed_files']), 'unexpected source input inventory')
    for path, expected in source['changed_files'].items():
        require(snap['files'][path] == {key: expected[key] for key in ['bytes', 'sha256', 'git_blob']}, ('wrong source body', path))
    commands = {command['name']: command for command in cell['commands']}
    require(len(commands) == len(cell['commands']), 'ambiguous command names')
    expected_stages = set(FROZEN['command_stages'])
    for number in range(len(source['patches'])):
        expected_stages |= {f'patch-{number:02d}-check', f'patch-{number:02d}-apply'}
    require(set(commands) == expected_stages, ('unexpected/missing command stages', sorted(set(commands) ^ expected_stages)))
    for stage, command in commands.items():
        require(command['exit_code'] == 0 and command['waited'] and not command['new_session']
                and command['ended_unix'] >= command['started_unix'], ('failed/incomplete command', name, stage))
        require(command['cwd'] == cell['source'], 'command used another source directory')
        for stream in ['stdout', 'stderr']:
            require(pin(directory / (stage + '.' + stream + '.log')) == command[stream], ('raw log changed', stage, stream))
    text = lambda stage, stream='stdout': (directory / (stage + '.' + stream + '.log')).read_text()
    require(text('initial-head').strip() == source['checkout_head'] and text('initial-tree').strip() == source['checkout_tree'], 'actual clean checkout differs')
    require(text('initial-parent').strip() == FROZEN['base_parent'] and not text('initial-status'), 'actual base parent/status differs')
    initial_manifest = json.loads(text('initial-manifest'))
    require(initial_manifest['passed'] and initial_manifest['files'] == source['manifest_files'] and not initial_manifest['failures'], 'initial full manifest failed')
    require(commands['source-diff']['argv'] == ['git', 'diff', '--cached', '--binary', '--full-index', '--no-color', '--no-ext-diff', '--no-textconv', FROZEN['base']], 'different source diff command')
    require(pin(directory / 'source-diff.stdout.log') == source['source_diff'], 'actual staged source patch differs')
    for tag in ['source-before', 'layout-source', 'source-after']:
        require(text(tag + '-head').strip() == source['checkout_head'] and text(tag + '-tree').strip() == source['index_tree'], 'actual staged source identity differs')
        require(not text(tag + '-unstaged') and not text(tag + '-untracked'), 'unfrozen source files present')
        require(sorted(text(tag + '-changed').splitlines()) == sorted(source['changed_files']), 'raw changed-path inventory differs')
        require(json.loads(text(tag + '-manifest')) == snap['whole_manifest'], 'actual source manifest receipt differs')
    identities, reports = {}, {}
    for program, stage in [('rustc', 'rust-version'), ('cargo', 'cargo-version')]:
        require(commands[stage]['argv'] == [program, '+' + FROZEN['toolchain'], '-Vv'], 'different version argv')
        identities[program], reports[program] = version_identity(text(stage), program)
    require(commands['build']['argv'] == contract['build_argv'], 'different O0 build recipe')
    messages, annotations = [], []
    for number, line in enumerate(text('build').splitlines(), 1):
        if not line.strip():
            continue
        try:
            message = json.loads(line)
        except json.JSONDecodeError:
            match = re.fullmatch(r'\[([A-Za-z0-9_-]+) ([0-9][^\]\r\n]*)\] (.*)', line)
            require(match, ('unrecognized raw Cargo output', number))
            annotations.append({'line': number, 'package': match[1], 'version': match[2],
                                'text': line, 'sha256': hashlib.sha256(line.encode()).hexdigest()})
            continue
        require(isinstance(message, dict) and isinstance(message.get('reason'), str), 'malformed Cargo message')
        messages.append(message)
    require(messages == load(directory / 'cargo-records.json'), 'actual Cargo messages differ')
    require(annotations == load(directory / 'build-script-output.json'), 'actual verbose build-script output differs')
    require(any(message.get('reason') == 'build-finished' and message.get('success') is True for message in messages), 'build did not succeed')
    artifacts = [message for message in messages if message.get('reason') == 'compiler-artifact']
    require(artifacts and all(artifact['fresh'] is False for artifact in artifacts), 'reused/stale compiler artifact')
    primary = [artifact for artifact in artifacts if artifact.get('executable')
               and artifact['target']['name'] == 'nazo_state' and artifact['profile']['test']]
    require(len(primary) == 1, 'ambiguous actual root libtest producer')
    primary = primary[0]
    require(primary == cell['artifact'] and primary['features'] == sorted(contract['expected_features']), 'root feature closure differs')
    profile = primary['profile']
    require(profile['opt_level'] == '0' and profile['debuginfo'] == 0 and profile['debug_assertions']
            and profile['overflow_checks'] and profile['test'], 'wrong checked O0 profile')
    require(Path(primary['executable']).is_relative_to(cell['target'])
            and primary['executable'] == cell['elf']['path'], 'ELF is outside fresh owned target')
    local = [artifact for artifact in artifacts if Path(artifact['target']['src_path']).is_relative_to(cell['source'])]
    require(local and local == cell['first_party_artifacts'], 'actual first-party producer differs')
    require(all(Path(artifact['target']['src_path']).is_relative_to(cell['source'])
                for artifact in artifacts if artifact['package_id'].startswith('path+')), 'local producer outside frozen source')
    rustc = []
    for line in text('build', 'stderr').splitlines():
        if 'Running `' not in line or '--crate-name ' not in line:
            continue
        command_text = line.split('Running `', 1)[1].removesuffix('`')
        if not re.search(r'(?<!\S)--crate-name\s+nazo_state(?=\s|$)', command_text):
            continue
        argv = shlex.split(command_text)
        if argv[argv.index('--crate-name') + 1] != 'nazo_state' or '--test' not in argv:
            continue
        values = [argv[index + 1] for index, token in enumerate(argv[:-1]) if token == '--cfg' and argv[index + 1].startswith('feature="')]
        features = sorted(re.fullmatch(r'feature="([^"]+)"', value)[1] for value in values)
        codes = [argv[index + 1] for index, token in enumerate(argv[:-1]) if token == '-C']
        require(all(not option.startswith('opt-level=') or option == 'opt-level=0' for option in codes), 'actual rustc changed optimization')
        require(all(option not in ['debug-assertions=off', 'overflow-checks=off'] and not option.startswith('incremental=') for option in codes), 'actual rustc disabled checks/reused incremental state')
        rustc.append({'raw': line, 'features': features, 'codegen': codes})
    require(len(rustc) == 1 and rustc[0]['features'] == sorted(contract['expected_features']), 'missing actual fresh checked root rustc invocation')
    listed = sorted(line[:-6] for line in text('list').splitlines() if line.endswith(': test'))
    require(listed == cell['listed_names'] and len(listed) == len(set(listed))
            and set(contract['required_exact']) <= set(listed), 'actual libtest inventory differs')
    expected_phases = [('test-layout', FROZEN['layout_tests']),
                       ('test-ordinary', sorted(set(contract['required_exact']) - set(FROZEN['layout_tests'])))]
    tests, shard_layout, accounting_layout = [], None, None
    for stage, names in expected_phases:
        command = commands[stage]
        require(command['argv'] == [primary['executable'], *names, '--exact', '--test-threads=1', '--show-output'], 'different ordinary test argv')
        stdout = text(stage)
        parsed = re.findall(r'^test ([^\s]+) \.\.\. (ok|FAILED|ignored)(?:[^\n]*)$', stdout, re.M)
        require(sorted(parsed) == sorted((name, 'ok') for name in names), 'raw test names/status differ')
        summaries = re.findall(r'^test result: (ok|FAILED)\. (\d+) passed; (\d+) failed; (\d+) ignored; (\d+) measured; (\d+) filtered out;', stdout, re.M)
        require(len(summaries) == 1, 'ambiguous actual libtest summary')
        status, passed, failed, ignored, measured, filtered = summaries[0]
        require(status == 'ok' and int(passed) == len(names) and int(failed) == int(ignored) == int(measured) == 0, 'raw ordinary count differs')
        tests.append({'stage': stage, 'names': names, 'exit_code': command['exit_code'],
                      'raw_passed': int(passed), 'raw_failed': int(failed), 'raw_filtered': int(filtered)})
        if stage == 'test-layout':
            layouts = {}
            for prefix in ['SHARD_LAYOUT', 'ACCOUNTING_LAYOUT']:
                rows = re.findall(r'^' + prefix + r' (\{[^\n]+\})$', stdout, re.M)
                require(len(rows) == 1, 'missing/ambiguous ' + prefix)
                layouts[prefix] = json.loads(rows[0])
            shard_layout, accounting_layout = layouts['SHARD_LAYOUT'], layouts['ACCOUNTING_LAYOUT']
    require(len(cell['tests']) == 2 and [row['stage'] for row in cell['tests']] == [row['stage'] for row in tests], 'runner phase claims differ')
    require(shard_layout == cell['shard_layout'] and accounting_layout == cell['accounting_layout'], 'runner layout claim differs')
    require(sorted(shard_layout) == sorted(FROZEN['layout_fields']), 'unexpected absolute layout fields')
    require(all(type(shard_layout[key]) is int and shard_layout[key] > 0 for key in FROZEN['layout_size_fields']), 'invalid absolute size/alignment')
    require(all(type(shard_layout[key]) is int and shard_layout[key] >= 0 for key in FROZEN['layout_offset_fields']), 'invalid reported offset')
    require(all(type(shard_layout[key]) is bool and shard_layout[key] == value for key, value in contract['layout_flags'].items()), 'layout capability flags differ')
    require(all(shard_layout[key] == value for key, value in FROZEN['fixed_owner_alignment'].items()), 'actual owner alignment changed')
    require(sorted(accounting_layout) == sorted(FROZEN['accounting_fields'])
            and all(type(value) is int and value > 0 for value in accounting_layout.values()), 'invalid original accounting layout')
    require(all(shard_layout[key] == accounting_layout[key] for key in FROZEN['shared_layout_fields']), 'actual layout records disagree')
    require(shard_layout['four_shards_owned'] == shard_layout['one_shard_owned'] + 3 * shard_layout['shard']
            and accounting_layout['many_shards_owned'] == shard_layout['one_shard_owned'] + 1023 * shard_layout['shard'], 'owned base differs from actual shard stride')
    archive = directory / 'test.elf.gz'
    require(pin(archive) == {key: cell['elf_archive'][key] for key in ['bytes', 'sha256']}, 'retained ELF archive differs')
    digest, size, magic = hashlib.sha256(), 0, b''
    with gzip.open(archive, 'rb') as body:
        while chunk := body.read(1024 * 1024):
            if not magic:
                magic = chunk[:4]
            digest.update(chunk)
            size += len(chunk)
    elf = {'bytes': size, 'sha256': digest.hexdigest()}
    require(magic == b'\x7fELF' and elf == {key: cell['elf'][key] for key in ['bytes', 'sha256']}, 'actual ELF body differs')
    dependencies = sorted([{'package': artifact['package_id'].replace(cell['source'], '${SOURCE}'),
                            'target': artifact['target']['name'], 'kind': artifact['target']['kind'],
                            'crate_types': artifact['target']['crate_types'], 'features': artifact['features'], 'profile': artifact['profile']}
                           for artifact in artifacts if artifact is not primary], key=lambda row: (row['package'], row['target'], row['kind']))
    require(dependencies == cell['dependency_contract'], 'dependency contract claim differs')
    return {'complete': True, 'source_head': snap['head'], 'source_tree': snap['index_tree'],
            'source': cell['source'], 'target': cell['target'], 'exact_tests': tests,
            'root_features': primary['features'], 'root_profile': profile, 'root_lock': snap['root_lock'],
            'toolchain_identity': identities, 'raw_verbose_versions': reports, 'dependency_contract': dependencies,
            'shard_layout': shard_layout, 'accounting_layout': accounting_layout, 'actual_elf_body': elf,
            'actual_root_rustc': rustc, 'fresh_cargo_producers': len(artifacts), 'fresh_first_party_producers': len(local),
            'raw_commands_verified': len(commands), 'command_times': {stage: {'start': command['started_unix'], 'end': command['ended_unix']}
                                                                  for stage, command in commands.items()}}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--root', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    result = {'schema': 'pr158-shard-alignment-ordinary-verified/v1', 'complete': False, 'failure': None,
              'frozen': pin(HERE / 'frozen.json'), 'verifier': pin(Path(__file__)), 'cells': {}, 'pairs': {},
              'performance_accepted': False, 'full_correctness_accepted': False, 'scope': FROZEN['scope']}
    def save():
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(json.dumps(result, indent=2, sort_keys=True) + '\n')
    save()
    try:
        for path, expected in FROZEN['frozen_files'].items():
            require(pin(HERE / path) == expected, ('verifier helper packet differs', path))
        located = {}
        for path in args.root.rglob('upload-manifest.json'):
            config = load(path).get('config')
            require(config in FROZEN['configs'] and config not in located, 'unexpected/duplicate pair artifact')
            located[config] = path.parent
        require(set(located) == set(FROZEN['configs']), 'missing exact pair artifacts')
        for config, directory in sorted(located.items()):
            execution, files = check_handoff(directory, config, result['frozen'])
            pair = load(directory / 'pair.json')
            require(pair['config'] == config and pair['complete'] and pair['failure'] is None
                    and pair['performance_executions'] == 0, 'ordinary pair incomplete')
            require(sorted(path.parent.name for path in directory.rglob('cell.json')) == ['candidate', 'common'], 'unexpected cell artifacts')
            values = {}
            for role in ['common', 'candidate']:
                values[role] = check_cell(directory / role, role, config, execution, result)
                result['cells'][role + '-' + config] = values[role]
                save()
            common, candidate = values['common'], values['candidate']
            require(common['source'] != candidate['source'] and common['target'] != candidate['target'], 'shared source/target between roles')
            require(Path(common['target']).parent == Path(candidate['target']).parent, 'different owned target roots')
            for key in ['toolchain_identity', 'root_features', 'root_profile', 'root_lock', 'dependency_contract']:
                require(common[key] == candidate[key], ('actual paired compiler/dependency contract differs', config, key))
            require([row['names'] for row in common['exact_tests']] == [row['names'] for row in candidate['exact_tests']], 'different paired ordinary tests')
            require(pair['layouts'] == {role: values[role]['shard_layout'] for role in ['common', 'candidate']}, 'raw pair layouts differ')
            growth = {key: {'common': common['shard_layout'][key], 'candidate': candidate['shard_layout'][key]}
                      for key in FROZEN['layout_no_growth_fields'] if candidate['shard_layout'][key] > common['shard_layout'][key]}
            comparison = pair['layout_comparison']
            require(not growth and comparison['growth'] == growth and comparison['no_growth'], 'actual layout grew')
            legacy = {key: {role: values[role]['accounting_layout'][key] for role in ['common', 'candidate']}
                      for key in FROZEN['legacy_reference_equal_fields']
                      if candidate['accounting_layout'][key] != common['accounting_layout'][key]}
            require(not legacy and comparison['legacy_reference_mismatch'] == legacy, 'actual historical aligned reference changed')
            boundary = comparison['completed_unix']
            for role in ['common', 'candidate']:
                times = values[role]['command_times']
                require(times['test-layout']['end'] <= boundary <= times['test-ordinary']['start'], 'ordinary tests preceded completed paired layout comparison')
            require(common['command_times']['layout-source-manifest']['end'] <= candidate['command_times']['initial-head']['start'], 'pair builds were not sequential')
            result['pairs'][config] = {'complete': True, 'same_actual_compiler_and_dependency_contract': True,
                                      'same_ordinary_names': True, 'no_absolute_layout_growth': True,
                                      'layouts_checked_before_other_tests': True, 'owned_quiescent': True,
                                      'same_historical_aligned_reference': True, 'fixed_owner_alignments': True,
                                      'retained_raw_files': files, 'executions_per_arm': 9}
            save()
        total = sum(row['raw_passed'] for cell in result['cells'].values() for row in cell['exact_tests'])
        require(total == FROZEN['planned_executions'] == 36 and len(result['cells']) == 4, 'wrong actual ordinary execution total')
        layout_total = sum(row['raw_passed'] for cell in result['cells'].values() for row in cell['exact_tests'] if row['stage'] == 'test-layout')
        require(layout_total == 8 and total - layout_total == 28, 'wrong actual layout/ordinary split')
        result['actual_layout_tests'] = layout_total
        result['actual_existing_normal_tests'] = total - layout_total
        result['actual_passed_tests'] = total
        result['actual_elf_bodies'] = len(result['cells'])
        result['complete'] = True
        save()
        print(json.dumps({'complete': True, 'actual_passed_tests': total, 'actual_elf_bodies': 4,
                          'full_correctness_accepted': False, 'performance_accepted': False}, sort_keys=True))
    except BaseException as error:
        result['failure'] = {'type': type(error).__name__, 'message': str(error)}
        save()
        raise


if __name__ == '__main__':
    require(sys.flags.optimize == 0, 'Python optimization must be disabled')
    main()
