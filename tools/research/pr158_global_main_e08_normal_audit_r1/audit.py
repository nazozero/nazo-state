#!/usr/bin/env python3
"""Read fixed normal-build artifacts; no build, ELF execution, or timing workload."""
import argparse
import hashlib
import importlib.util
import json
from pathlib import Path, PurePosixPath
import shutil
import sys
import time
import urllib.error
import urllib.parse
import urllib.request

from contracts import (DRIVER_SHA, ORIGINAL_BUILDER_SHA, RUSTC_COMMIT,
                       expected_source, cargo_rows,
                       comparison_contract, link_profiles, normal_rustc_contract,
                       release_contract, require, save, selected, sha)
from stream_archive import ELFS, MAIN_ELFS, verify_zip

HERE = Path(__file__).resolve().parent
DOWNLOAD_SHA = 'ca35e00bf90e935ba1914e083afadd26dfc9ae6f51c29d642537b50d00b39aa9'
SCHEMA = 'pr158-main-e08-normal-artifact-readonly-audit-r1'
PIN_SHA = '39a841a375b96bee6886238ecf5f3f4eedf9878d41e8833e42965d91b60f9d07'


def strict_json(data):
    def pairs(items):
        result = {}
        for key, value in items:
            require(key not in result, 'duplicate JSON object key')
            result[key] = value
        return result

    def constant(_value):
        raise ValueError('nonfinite JSON number')
    return json.loads(data, object_pairs_hook=pairs, parse_constant=constant)


def read(path):
    return strict_json(Path(path).read_bytes())


def identity(path):
    path = Path(path)
    return dict(bytes=path.stat().st_size, sha256=sha(path))


def digest_shape(value):
    return (isinstance(value, str) and len(value) == 64
            and all(c in '0123456789abcdef' for c in value))


def absolute(value):
    result = PurePosixPath(value)
    require(result.is_absolute() and '..' not in result.parts and str(result) == value,
            'producer path is not absolute and canonical')
    return result


def acquire(contract, directory, zip_root):
    """Reuse the exact published API helper; signed storage requests have no auth."""
    require(sha(HERE / 'download.py') == DOWNLOAD_SHA, 'published API transport changed')
    spec = importlib.util.spec_from_file_location('normal_readonly_transport', HERE / 'download.py')
    transport = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(transport)  # only definitions/imports; never its main().
    record = dict(schema='pr158-normal-artifact-readonly-acquisition-r1', complete=False,
                  artifact_id=contract['artifact_id'], run_id=contract['run_id'],
                  head=contract['harness'], expected_zip=dict(bytes=contract['zip_bytes'],
                  sha256=contract['zip_sha256']), product_executions=0, compiler_executions=0)
    save(directory / 'acquisition.json', record)
    with transport.get_api(transport.API + str(contract['artifact_id'])) as response:
        metadata = strict_json(response.read())
    require(metadata['id'] == contract['artifact_id']
            and metadata['name'] == contract['name']
            and metadata['size_in_bytes'] == contract['zip_bytes']
            and metadata['digest'] == 'sha256:' + contract['zip_sha256']
            and metadata['expired'] is False
            and metadata['workflow_run']['id'] == contract['run_id']
            and metadata['workflow_run']['head_sha'] == contract['harness'],
            'live artifact metadata differs from the fixed published identity')
    run_url = 'https://api.github.com/repos/nazozero/nazo-state/actions/runs/' + str(contract['run_id'])
    with transport.get_api(run_url) as response:
        run = strict_json(response.read())
    require(run['id'] == contract['run_id'] and run['head_sha'] == contract['harness']
            and run['status'] == 'completed' and run['conclusion'] == 'success',
            'fixed normal build workflow has not completed successfully')
    record['workflow_run'] = {k: run[k] for k in ('id', 'head_sha', 'status', 'conclusion', 'run_attempt')}
    record['metadata'] = {k: metadata[k] for k in (
        'id', 'name', 'size_in_bytes', 'digest', 'created_at', 'expires_at', 'workflow_run')}
    size = contract['zip_bytes']
    require(type(size) is int and 0 < size <= 512 * 1024 * 1024
            and digest_shape(contract['zip_sha256']), 'invalid fixed ZIP budget or digest')
    if zip_root is None:
        try:
            response = transport.get_api(transport.API + str(contract['artifact_id']) + '/zip')
            response.close()
            raise ValueError('expected an explicit API-to-storage redirect')
        except urllib.error.HTTPError as redirect:
            require(redirect.code in (301, 302, 303, 307, 308), 'artifact redirect rejected')
            location = redirect.headers['Location']
            redirect.close()
        parsed = urllib.parse.urlsplit(location)
        require(parsed.scheme == 'https' and parsed.hostname and not parsed.username
                and not parsed.password, 'invalid storage redirect')
        path = directory / 'original.zip'
        request = urllib.request.Request(location, headers={
            'User-Agent': 'pr158-normal-readonly-audit'})
        h, count = hashlib.sha256(), 0
        with urllib.request.urlopen(request, timeout=60) as response, path.open('xb') as sink:
            for chunk in iter(lambda: response.read(1024 * 1024), b''):
                count += len(chunk)
                require(count <= size, 'download exceeded fixed ZIP size')
                h.update(chunk)
                sink.write(chunk)
        actual = dict(bytes=count, sha256=h.hexdigest())
        record['downloaded_by_this_run'] = True
    else:
        path = zip_root / (contract['group'] + '-' + contract['role'] + '.zip')
        require(path.is_file() and not path.is_symlink(), 'fixed local ZIP is not a regular file')
        actual = identity(path)
        record['downloaded_by_this_run'] = False
    require(actual == record['expected_zip'], 'full ZIP body identity differs')
    record.update(complete=True, actual_zip=actual, storage_redirect_not_retained=True,
                  scope='Complete fixed ZIP body; every nested body is checked separately.')
    save(directory / 'acquisition.json', record)
    return path, record


def preclean_and_stages(build, normal, top, ci, contract):
    preclean = read(build / 'preclean.json')
    metadata = read(build / 'cargo-metadata.json')
    execution = read(build / 'execution.json')
    repo = absolute(normal['repository'])
    target = absolute(preclean['target_dir'])
    require(not target.is_relative_to(repo) and target != repo,
            'normal target is within the measured source')
    local = [p for p in metadata['packages']
             if p['source'] is None and absolute(p['manifest_path']).is_relative_to(repo)]
    require(local, 'metadata has no repository-local producer set')
    local_projection = [{k: p[k] for k in ('id', 'name', 'manifest_path')} for p in local]
    require(preclean['complete'] is True and preclean['source'] == normal['source']
            and preclean['local_packages'] == local_projection
            and preclean['metadata_sha256'] == sha(build / 'cargo-metadata.json')
            and preclean['clean_stdout_sha256'] == sha(build / 'local-preclean.stdout')
            and preclean['clean_stderr_sha256'] == sha(build / 'local-preclean.stderr'),
            'preclean source/metadata/raw outputs differ')
    clean = [normal['normal_command'][0], 'clean', '--release', '--offline', '--locked']
    for package in sorted(local, key=lambda item: item['id']):
        clean += ['-p', package['id']]
    require(preclean['clean_command'] == clean, 'not all local packages were selected for preclean')
    local_ids = {p['id'] for p in local}
    producers = [r for r in normal['artifacts']['normal'] if r['package_id'] in local_ids]
    require(producers == normal['local_producer_artifacts']
            and producers and all(r['fresh'] is False for r in producers),
            'normal local producer freshness differs from the metadata/preclean set')
    require(execution['complete'] is True and execution['failure'] is None
            and execution['builder_kind'] == contract['builder_kind']
            and execution['source'] == normal['source']
            and execution['source_hashes'] == top['source_hashes']
            and execution['repository'] == normal['repository']
            and execution['target_dir'] == preclean['target_dir']
            and execution['original_builder_executed'] is False
            and execution['inherited_failed_build'] is False
            and execution['normal_build_count_planned'] == 1
            and execution['normal_cargo_exit0'] is True
            and execution['normal_build_finished_success'] is True
            and execution['normal_artifact_contract_validated'] is True
            and execution['normal_build_manifest_sha256'] == sha(build / 'normal-build.json')
            and execution['manifest_sha256'] == sha(build / 'manifest.json'),
            'normal helper completion or exact build count differs')
    build_path = absolute(execution['stages'][0]['stdout']).parent
    helper_path = absolute(ci['command'][1])
    require(helper_path.as_posix().endswith('/' + contract['helper_prefix'] + '/build.py')
            and ci['command'][2:] == ['--repo', normal['repository'],
                '--output', str(build_path), '--target-dir', preclean['target_dir'],
                '--frozen-harness', top['frozen_harness'], '--jobs', '1', '--timeout', '3600']
            and normal['environment'].get('CARGO_BUILD_JOBS') == '1'
            and normal['environment'].get('CARGO_INCREMENTAL') == '0'
            and normal['environment'].get('CARGO_TARGET_DIR') == preclean['target_dir'],
            'actual original normal builder argv/environment differs')
    labels = ['rustc-version', 'cargo-version', 'metadata', 'local-preclean', 'normal',
              'control-native-driver', 'control-wire-driver']
    if expected_source(contract)['commands']:
        labels += ['control-commands-driver', 'wire-driver', 'commands-driver']
    stages = execution['stages']
    require([s['label'] for s in stages] == labels, 'normal build/link stage roster differs')
    for stage in stages:
        require(stage['complete'] is True and stage['returncode'] == 0
                and stage['error'] is None and type(stage['pid']) is int and stage['pid'] > 0
                and stage['owned_process_group'] == stage['pid']
                and stage['cleanup']['waited'] is True
                and stage['cleanup']['group_absent'] is True,
                'one original build stage was not successful and reaped')
        for field in ('stdout', 'stderr'):
            name = absolute(stage[field]).name
            require((build / name).is_file(), 'stage raw log is absent')
    require(stages[0]['command'][1:] == ['-Vv']
            and stages[1]['command'] == [normal['normal_command'][0], '-V']
            and stages[2]['command'] == [normal['normal_command'][0], 'metadata',
                                        '--format-version=1', '--offline', '--locked']
            and stages[3]['command'] == clean
            and stages[4]['command'] == normal['normal_command']
            and [s['command'] for s in stages[5:]] == top['commands'],
            'retained actual stage argv differs from normal Cargo or direct links')
    require((build / 'rustc-version.stdout').read_text() == normal['rustc']
            and (build / 'cargo-version.stdout').read_text().strip() == normal['cargo'],
            'compiler/version capture differs from its raw output')
    cleanup = ci['cleanup']
    require(cleanup['helper_started'] is True and cleanup['waited'] is True
            and cleanup['nested_cleanup_proven'] is True
            and cleanup['nested_cleanup_may_need_review'] is False
            and 9 not in cleanup['signals_sent']
            and cleanup['helper_execution_sha256'] == sha(build / 'execution.json')
            and cleanup['group_absence']
            and all(v is False for v in cleanup['group_absence'].values()),
            'original build writer quiescence is not proven')
    expected_groups = {str(ci['owned_process_group'])} | {str(s['pid']) for s in stages}
    require(set(cleanup['group_absence']) == expected_groups,
            'CI quiescence proof omits an owned build process group')
    return preclean, stages


def link_contract(build, normal, top, ordinary, stages, contract):
    rows = normal['artifacts']['normal']
    libraries = normal['normal_libraries']
    files = sorted({f for row in rows for f in row.get('filenames', [])
                    if f.endswith(('.rlib', '.so'))})
    require(files and set(files) == set(libraries)
            and libraries == top['normal_libraries'] == top['linked_artifact_identities_after']
            == ordinary['normal_libraries'], 'captured normal dependency identities differ')
    target = absolute(read(build / 'preclean.json')['target_dir'])
    for path, entry in libraries.items():
        require(absolute(path).is_relative_to(target) and type(entry['bytes']) is int
                and entry['bytes'] > 0 and digest_shape(entry['sha256']),
                'normal dependency identity is outside the original target or incomplete')
    rlibs = {}
    for name in ('nazo_state', 'nazo_state_server'):
        selected_rows = [r for r in rows if r['target']['name'] == name
                         and r['target']['kind'] == ['lib']]
        require(len(selected_rows) == 1, 'normal direct library producer is ambiguous')
        outputs = [f for f in selected_rows[0]['filenames'] if f.endswith('.rlib')]
        require(len(outputs) == 1 and outputs[0] in libraries, 'normal direct rlib is absent')
        rlibs[name] = outputs[0]
    dependencies = sorted({str(absolute(path).parent) for path in files})
    original_source = str(absolute(top['frozen_harness']) / 'driver.rs')
    original_build_path = absolute(stages[0]['stdout']).parent
    ci = read(build.parent / 'ci-execution.json')
    helper = absolute(ci['command'][1]).parent
    helper_source = str(helper / 'driver.rs')
    flags = ['-C', 'opt-level=3', '-C', 'codegen-units=1', '-C', 'lto=thin',
             '-C', 'debuginfo=1', '--edition=2024', '--check-cfg', 'cfg(wire_only)',
             '--check-cfg', 'cfg(embedded_commands)']
    specs = [('control-native-driver', original_source, None),
             ('control-wire-driver', original_source, 'wire_only')]
    commands_available = expected_source(contract)['commands']
    if commands_available:
        specs += [('control-commands-driver', original_source, 'embedded_commands'),
                  ('wire-driver', helper_source, 'wire_only'),
                  ('commands-driver', helper_source, 'embedded_commands')]
    expected = []
    for label, source, cfg in specs:
        command = [stages[0]['command'][0], *flags]
        if cfg:
            command += ['--cfg', cfg]
        if cfg != 'wire_only':
            for directory in dependencies:
                command += ['-L', 'dependency=' + directory]
            command += ['--extern', 'nazo_state=' + rlibs['nazo_state']]
        if cfg == 'embedded_commands':
            command += ['--extern', 'nazo_state_server=' + rlibs['nazo_state_server']]
        command += [source, '-o', str(original_build_path / label)]
        expected.append(command)
    control_count = 3 if commands_available else 2
    link_profiles(ordinary, control_count)
    link_profiles(top, len(specs))
    require(top['commands'] == expected and ordinary['commands'] == expected[:control_count],
            'actual direct links do not use the exact selected-role source/normal rlib contract')
    return len(libraries)


def audit_role(contract, directory, members, outer_raw, acquisition):
    expected_role = expected_source(contract)
    elf_names = ELFS if expected_role['commands'] else MAIN_ELFS
    role = contract['role']
    records = directory / 'stream' / 'records' / role
    build = records / 'build'
    outer_archive = outer_raw['artifact-' + role + '.archive.json']
    outer_ci = outer_raw['artifact-' + role + '/ci-execution.json']
    archive = strict_json(outer_archive)
    ci = read(records / 'ci-execution.json')
    require(outer_ci == (records / 'ci-execution.json').read_bytes(),
            'inner/outer CI evidence bytes differ')
    require(archive.get('complete') is True and archive['role'] == role
            and archive['archive_policy'] == 'quiescent_build_and_logs',
            'archive is not a complete quiescent normal build')
    tar_row = next(r for r in members['outer'] if r['path'] == 'artifact-' + role + '.tar.gz')
    require(archive['sha256'] == tar_row['sha256'] and archive['bytes'] == tar_row['bytes'],
            'actual complete tar body differs from its outer archive record')
    for field in ('archive_bytes', 'archive_sha256'):
        if field in contract:
            require(archive[field.removeprefix('archive_')] == contract[field],
                    'tar identity differs from the pre-existing fixed pin')
    inventory = read(records / 'inventory.json')
    indexed = {row['path']: row for row in inventory['files']}
    actual = {row['path']: row for row in members['inner']}
    inventory_name = role + '/inventory.json'
    require(inventory['complete'] is True and inventory['role'] == role
            and inventory['archive_policy'] == 'quiescent_build_and_logs'
            and len(indexed) == len(inventory['files'])
            and set(actual) == {role + '/' + p for p in indexed} | {inventory_name},
            'full tar member roster differs from the original inventory')
    for path, expected in indexed.items():
        found = actual[role + '/' + path]
        require(found['bytes'] == expected['bytes'] and found['sha256'] == expected['sha256'],
                'complete tar body differs from original inventory: ' + path)
    require(ci['schema'] == contract['ci_schema'] and ci['role'] == role
            and ci['actual_head'] == ci['expected_head'] == contract['source']
            and ci['actual_tree'] == contract['tree'] and ci['harness_head'] == contract['harness']
            and ci['ci_wrapper_sha256'] == contract['ci_wrapper_sha256']
            and ci['source_pins_sha256'] == contract['source_pins_sha256']
            and ci['actual_source_pins'] == contract['actual_source_pins']
            and ci['original_builder_sha256'] == ORIGINAL_BUILDER_SHA
            and ci.get('complete') is True and ci['exit_code'] == 0
            and ci['timed_out'] is False and ci['error'] is None
            and ci['build_artifacts_quiescent'] is True
            and ci['product_benchmarks_executed'] is False
            and RUSTC_COMMIT in ci['compiler'] and 'release: 1.100.0\n' in ci['compiler']
            and '2.39' in ci['system_runtime']['glibc'].splitlines()[0]
            and 'VERSION_ID="24.04"' in ci['system_runtime']['os_release'],
            'original CI source/helper/compiler/completion contract differs')
    top = read(build / 'manifest.json')
    require(sha(build / 'manifest.json') == ci['manifest_sha256']
            and ci['service_builder_sha256'] == contract['builder_sources']['build.py'],
            'original CI manifest/helper identity differs')
    for key, name in (('base_manifest', 'normal-build.json'), ('preclean_receipt', 'preclean.json'),
                      ('controls_manifest', 'controls-manifest.json')):
        require(absolute(top[key + '_path']).name == name
                and sha(build / name) == top[key + '_sha256'],
                'normal companion record changed')
    normal, ordinary = read(build / 'normal-build.json'), read(build / 'controls-manifest.json')
    require(normal == top['base'], 'inline normal record differs from retained raw file')
    release_contract(normal, contract)
    require(normal['original_builder_executed'] is False, 'original baseline builder was run')
    for field, path in (('manifest_sha256', build / 'manifest.json'),
                        ('ordinary_manifest_sha256', build / 'controls-manifest.json')):
        if field in contract:
            require(sha(path) == contract[field], 'original fixed manifest pin differs')
    parsed = cargo_rows(build / 'normal.jsonl')
    rows = normal['artifacts']['normal']
    require(set(normal['artifacts']) == {'normal'} and parsed['artifacts'] == rows
            and sha(build / 'normal.jsonl') == normal['normal_stream_sha256']
            and sha(build / 'normal.stderr') == normal['normal_stderr_sha256']
            and all(r['profile']['test'] is False for r in rows),
            'raw single normal Cargo stream differs')
    for name, kind, features in (
            ('nazo_state', ['lib'], expected_role['core_features']), ('nazo_linux_io', ['lib'], []),
            ('nazo_state_server', ['lib'], expected_role['server_features']),
            ('nazo-state-server', ['bin'], expected_role['server_features'])):
        selected(rows, name, kind, features, False)
    require(normal['normal_command'][1:] == ['build', '--release', '--offline', '--locked',
            '--message-format=json-render-diagnostics', '-p', 'nazo-state-server', '--lib',
            '--bin', 'nazo-state-server', '-vv'], 'actual Cargo command is not default release')
    rustc = read(build / 'normal-rustc-contract.json')
    actual_rustc = normal_rustc_contract(build / 'normal.stderr', {
        'nazo_state': expected_role['core_features'],
        'nazo_state_server': expected_role['server_features']})
    require(sha(build / 'normal-rustc-contract.json') == normal['normal_rustc_contract_sha256']
            and rustc['complete'] is True and rustc['source'] == normal['source']
            and rustc['checked_in_release_profile'] == normal['checked_in_release_profile']
            and rustc['service_codegen_override_applied'] is False
            and rustc['stderr_sha256'] == sha(build / 'normal.stderr')
            and rustc['commands'] == normal['normal_rustc_contract'] == actual_rustc,
            'three actual fresh first-party rustc invocations differ')
    feature_contract = comparison_contract(top, contract)
    require(top['normal_comparison_contract'] == feature_contract,
            'captured exact-role normal comparison differs from full raw Cargo derivation')
    ordinary_names = {'native-driver', 'wire-driver', 'server'}
    top_names = {'server'}
    ordinary_surfaces = ['native', 'tcp', 'tcp4']
    top_surfaces = []
    if expected_role['commands']:
        ordinary_names.add('commands-driver')
        top_names |= {'wire-driver', 'commands-driver'}
        ordinary_surfaces += ['commands', 'request']
        top_surfaces = ['tcp', 'tcp4', 'commands', 'request']
    require(ordinary['available_surfaces'] == ordinary_surfaces
            and top['ordinary_available_surfaces'] == ordinary_surfaces
            and top['available_surfaces'] == top_surfaces,
            'normal source claims an unavailable API surface')
    require(ordinary['complete'] is True and ordinary['artifacts'] == normal['artifacts']
            and ordinary['source'] == normal['source']
            and set(ordinary['binaries']) == ordinary_names
            and set(top['binaries']) == top_names,
            'exact selected-role drivers do not share one normal closure')
    release_contract(ordinary, contract)
    require({key: ordinary[key] for key in normal} == normal,
            'ordinary manifest changed a captured normal-build field')
    _preclean, stages = preclean_and_stages(build, normal, top, ci, contract)
    normal_libraries = link_contract(build, normal, top, ordinary, stages, contract)
    binaries = {}
    for record in (ordinary, top):
        mapping = ({'server': 'server', 'native-driver': 'control-native-driver',
                    'wire-driver': 'control-wire-driver', 'commands-driver': 'control-commands-driver'}
                   if record is ordinary else
                   {'server': 'server', 'wire-driver': 'wire-driver', 'commands-driver': 'commands-driver'})
        for name, entry in record['binaries'].items():
            basename = absolute(entry['path']).name
            require(mapping[name] == basename, 'manifest role binds the wrong original executable')
            found = actual[role + '/build/' + basename]
            require(basename in elf_names and found['kind'] == 'ELF'
                    and found['sha256'] == entry['sha256']
                    and found['bytes'] == entry['bytes'], 'streamed ELF differs from original manifest')
            value = {k: found[k] for k in ('bytes', 'sha256', 'magic_hex')}
            if basename in binaries:
                require(binaries[basename] == value, 'shared server ELF differs between manifests')
            binaries[basename] = value
    require(set(binaries) == elf_names, 'manifests do not bind all selected-role streamed ELF bodies')
    # Small original records are byte copies, not rewritten views or localized manifests.
    (directory / 'archive.json').write_bytes(outer_archive)
    for name, origin in [('ci-execution.json', records / 'ci-execution.json'),
                         ('inventory.json', records / 'inventory.json')] + [
            (n, build / n) for n in ('manifest.json', 'controls-manifest.json', 'normal-build.json',
                                    'normal-rustc-contract.json')]:
        shutil.copyfile(origin, directory / name)
    result = dict(complete=True, directory=contract['group'] + '/' + role,
        source=contract['source'], tree=contract['tree'], harness=contract['harness'],
        run_id=contract['run_id'], artifact_id=contract['artifact_id'], name=contract['name'],
        zip=acquisition['actual_zip'], archive={k: archive[k] for k in ('bytes', 'sha256')},
        manifest=identity(directory / 'manifest.json'),
        ordinary_manifest=identity(directory / 'controls-manifest.json'),
        ci=identity(directory / 'ci-execution.json'), feature_contract=feature_contract,
        actual_rustc_commands=actual_rustc, elf_bodies=binaries,
        cargo_stdout_parse=parsed['receipt'], normal_artifacts=len(rows),
        fresh_local_producers=len(normal['local_producer_artifacts']),
        normal_libraries=normal_libraries, successful_stages=len(stages),
        normal_source_directory=normal['repository'],
        ordinary_available_surfaces=ordinary_surfaces,
        expected_ELF_roster=sorted(elf_names),
        original_ordinary_driver_sha256=normal['driver_source_sha256'],
        inventory=identity(directory / 'inventory.json'),
        member_verification=identity(directory / 'member-verification.json'),
        acquisition=identity(directory / 'acquisition.json'),
        normal_dependency_scope='Normal rlib/so before-and-after identities and exact link inputs are producer records; their unarchived bodies are not independently rehashed.',
        source_scope='Exact pinned source/tree and clean-build records, actual producer paths/features/freshness, and raw compiler argv; no rebuild or bit-for-bit reproducibility claim.',
        performance_scope='No product executed and no performance acceptance.')
    result['records'] = {name: identity(directory / name) for name in (
        'acquisition.json', 'member-verification.json', 'archive.json', 'ci-execution.json',
        'manifest.json', 'controls-manifest.json', 'normal-build.json', 'normal-rustc-contract.json')}
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--group', action='append', choices=('main_e08',))
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--zip-root', type=Path, help='optional existing GROUP-ROLE.zip; still checks live API identity')
    parser.add_argument('--retain-zip', action='store_true',
                        help='retain freshly downloaded ZIP after a complete successful role audit')
    args = parser.parse_args()
    require(sha(HERE / 'pins.json') == PIN_SHA, 'fixed public source/artifact pins changed')
    pins = read(HERE / 'pins.json')
    require(pins['schema'] == 'pr158-fixed-main-e08-normal-artifact-inputs-r1', 'input schema differs')
    selected_groups = args.group or list(pins['groups'])
    require(len(selected_groups) == len(set(selected_groups)), 'duplicate selected group')
    output = args.output.resolve()
    require(not output.exists(), 'audit output must be a new directory')
    output.mkdir(parents=True)
    review = dict(schema=SCHEMA, complete=False, selected_groups=selected_groups,
                  product_executions=0, compiler_executions=0, groups={},
                  verifier_source_hashes={n: sha(HERE / n) for n in
                    ('audit.py', 'contracts.py', 'stream_archive.py', 'download.py', 'pins.json')},
                  source_only_parent_scope='This receipt exists only after read-only runtime auditing; a source review does not constitute this execution.',
                  started_unix=time.time())
    save(output / 'review.json', review)
    for group in selected_groups:
        fixed = pins['groups'][group]
        checked = dict(complete=False, equal_normal_feature_closure=None,
                       feature_closure_equality_required=False,
                       each_exact_role_contract_passed=False, roles={})
        require(set(fixed['roles']) == {'main', 'e08'}, 'main/e08 role roster differs')
        review['groups'][group] = checked
        for role, product in fixed['roles'].items():
            directory = output / group / role
            directory.mkdir(parents=True)
            contract = dict(fixed['contract'], **product, group=group, role=role)
            phase = 'fixed-input'
            try:
                require(contract.get('artifact_id') is not None, 'artifact is not yet pinned; no fallback discovery')
                phase = 'acquisition'
                packed, acquisition = acquire(contract, directory, args.zip_root)
                phase = 'all-member-integrity'
                members, outer = verify_zip(packed, role, directory / 'stream',
                    ELFS if expected_source(contract)['commands'] else MAIN_ELFS)
                save(directory / 'member-verification.json', members)
                phase = 'normal-build-contract'
                checked['roles'][role] = audit_role(contract, directory, members, outer, acquisition)
                if args.zip_root is None and not args.retain_zip:
                    packed.unlink()  # only our fresh copy, after every body and contract succeeded
                checked['roles'][role]['fresh_zip_retained'] = args.zip_root is None and args.retain_zip
                checked['roles'][role]['zip_retention'] = (
                    'Original artifact remains at fixed API identity/expiry; successful fresh local ZIP may be omitted. All small raw evidence and every body digest are retained.')
            except BaseException as error:
                # Do not serialize arbitrary network exception text or a signed URL.
                failure = dict(complete=False, directory=group + '/' + role, phase=phase,
                               error_type=type(error).__name__)
                if isinstance(error, ValueError):
                    failure['reason'] = str(error)
                checked['roles'][role] = failure
                save(directory / 'failure.json', failure)
                if isinstance(error, (KeyboardInterrupt, SystemExit)):
                    save(output / 'review.json', review)
                    raise
            save(output / 'review.json', review)
        values = list(checked['roles'].values())
        if len(values) == 2 and all(r['complete'] for r in values):
            checked['equal_normal_feature_closure'] = values[0]['feature_contract'] == values[1]['feature_contract']
            checked['each_exact_role_contract_passed'] = True
            checked['same_normal_source_directory'] = (
                values[0]['normal_source_directory'] == values[1]['normal_source_directory'])
            checked['complete'] = checked['same_normal_source_directory']
            shared = set(values[0]['elf_bodies']) & set(values[1]['elf_bodies'])
            checked['cross_role_shared_elf_equal'] = {
                n: values[0]['elf_bodies'][n] == values[1]['elf_bodies'][n] for n in sorted(shared)}
            checked['closure_relationship'] = (
                'Exact main and exact e08 retain their own full default dependency/feature closures. '
                'Each full Cargo multiset is checked independently; equality is not imposed.')
            checked['elf_comparison_scope'] = (
                'Only actual shared ELF names are compared, after every 3/6 body is checked. '
                'Equality is reported, never presumed or a substitute for verification.')
        save(output / 'review.json', review)
    review['complete'] = all(g['complete'] for g in review['groups'].values())
    review['finished_unix'] = time.time()
    save(output / 'review.json', review)
    print('NORMAL_READONLY_AUDIT ' + json.dumps(dict(
        complete=review['complete'], groups=selected_groups, product_executions=0), sort_keys=True))
    if not review['complete']:
        raise SystemExit(1)


if __name__ == '__main__':
    main()
