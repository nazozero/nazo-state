"""Exact existing O3 service artifacts; three distinct provenance schemas stay distinct."""
import copy
import hashlib
import json
import os
from pathlib import Path, PurePosixPath
import shutil
import tarfile

HERE = Path(__file__).resolve().parent
DRIVER_SHA = '3be5ffcced64ad4b5386924b9023aabd701e679c8fb6e98f8ebab8a545e478c6'
RUSTC_COMMIT = '0ef1bc386059596dada8fb65b50425aab2ea637a'
ORIGINAL_BUILDER_SHA = '21816fbe1904027e83638501e376e941291fa3e62acb310d796f9e7b94d6921b'
PROFILE = dict(opt_level='3', debuginfo=1, debug_assertions=False,
               overflow_checks=False, test=False)


def require(value, message):
    if not value:
        raise ValueError(message)


def sha(path):
    with Path(path).open('rb') as source:
        return hashlib.file_digest(source, 'sha256').hexdigest()


def identity(path):
    path = Path(path).resolve()
    return dict(path=str(path), bytes=path.stat().st_size, sha256=sha(path))


def read(path):
    return json.loads(Path(path).read_text())


def save(path, value):
    path = Path(path)
    pending = path.with_name(path.name + '.pending')
    pending.write_text(json.dumps(value, indent=2, sort_keys=True) + '\n')
    pending.replace(path)


def products_with_current_pins(path):
    products = read(HERE / 'products.json')
    pins = read(path)
    fixed = products['current']
    identity_keys = ('source', 'tree', 'harness', 'run_id', 'artifact')
    payload_keys = ('archive_sha256', 'archive_bytes', 'manifest_sha256', 'ordinary_manifest_sha256')
    require(set(pins) == {'schema', *identity_keys, *payload_keys}
            and pins['schema'] == 'pr158-current-ordinary-artifact-pins-r1'
            and all(pins[key] == fixed[key] for key in identity_keys),
            'current artifact pin document identifies another source or CI run')
    for key in payload_keys:
        value = pins[key]
        if key == 'archive_bytes':
            require(type(value) is int and value > 0, 'current archive size is unresolved')
        else:
            require(isinstance(value, str) and len(value) == 64
                    and all(c in '0123456789abcdef' for c in value),
                    'current artifact digest is unresolved: ' + key)
        fixed[key] = value
    return products


def cargo_rows(path):
    rows = [json.loads(line) for line in Path(path).read_text().splitlines()]
    finished = [row for row in rows if row.get('reason') == 'build-finished']
    require(len(finished) == 1 and finished[0]['success'] is True,
            'retained Cargo stream did not finish successfully')
    return [row for row in rows if row.get('reason') == 'compiler-artifact']


def selected(rows, name, kind, features, fresh):
    values = [row for row in rows if row['target']['name'] == name and row['target']['kind'] == kind]
    require(len(values) == 1 and values[0]['profile'] == PROFILE
            and sorted(values[0]['features']) == features and values[0]['fresh'] is fresh,
            'normal source/feature/profile/freshness mismatch for ' + name)
    return values[0]


def release_contract(base, contract):
    require(base.get('complete') is True
            and base['source']['head'] == contract['source']
            and base['source']['head_tree'] == contract['tree']
            and base['source']['dirty'] is False and not base['source']['untracked']
            and base['profile'] == 'ci-release' and base['native_only'] is False
            and base['checked_in_release_profile'] == {'debug': 1, 'lto': 'thin', 'codegen-units': 1}
            and base['service_codegen_units'] == 128
            and base['wrapper_sha256'] is None
            and base['driver_source_sha256'] == DRIVER_SHA
            and 'release: 1.100.0\n' in base['rustc'] and RUSTC_COMMIT in base['rustc'],
            'source/tree/O3 ThinLTO debug1/core CGU1/service CGU128 contract differs')
    environment = base['environment']
    require(not any(k in environment for k in ('RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS',
                                              'RUSTC_WRAPPER', 'RUSTC_WORKSPACE_WRAPPER'))
            and not any(k.startswith('CARGO_PROFILE_RELEASE_') for k in environment),
            'unexpected compiler/profile overrides')


def link_profiles(ordinary, expected_count):
    commands = [command for command in ordinary['commands'] if Path(command[0]).name == 'rustc']
    require(len(commands) == expected_count, 'ordinary driver link command count differs')
    for command in commands:
        options = [command[i + 1] for i, token in enumerate(command[:-1]) if token == '-C']
        require(options == ['opt-level=3', 'codegen-units=1', 'lto=thin', 'debuginfo=1']
                and '--edition=2024' in command
                and not any('target-cpu' in token or 'target-feature' in token for token in command),
                'ordinary Rust driver optimization or CPU contract differs')


def import_product(label, contract, artifacts, private, builder_sources):
    """Verify the original tar inventory before creating path-only ordinary views."""
    role = contract['archive_role']
    container = artifacts / label
    packed = container / ('artifact-' + role + '.tar.gz')
    archive_record = read(container / ('artifact-' + role + '.archive.json'))
    require(archive_record.get('complete') is True and archive_record['role'] == role
            and archive_record['archive_policy'] == 'quiescent_build_and_logs',
            'artifact is not a complete, quiescent service build')
    require(archive_record['sha256'] == sha(packed) == contract['archive_sha256']
            and archive_record['bytes'] == packed.stat().st_size == contract['archive_bytes'],
            'downloaded archive is not the exact planned artifact')
    destination = private / 'imports' / label
    destination.mkdir(parents=True, exist_ok=False)
    inventory_member = role + '/inventory.json'
    with tarfile.open(packed, 'r:gz') as archive:
        members = archive.getmembers()
        names = [member.name for member in members]
        require(len(names) == len(set(names)), 'duplicate archive members')
        inventory = json.loads(archive.extractfile(inventory_member).read())
        expected = {role + '/' + row['path']: row for row in inventory['files']}
        require(inventory.get('complete') is True and inventory['role'] == role
                and inventory['archive_policy'] == 'quiescent_build_and_logs'
                and len(expected) == len(inventory['files'])
                and set(names) == set(expected) | {inventory_member},
                'archive inventory is incomplete or differs from members')
        for member in members:
            name = PurePosixPath(member.name)
            require(member.isfile() and not name.is_absolute() and '..' not in name.parts,
                    'archive member is not a safe regular file')
            target = destination / member.name
            require(target.resolve().is_relative_to(destination.resolve()), 'archive path escapes destination')
            target.parent.mkdir(parents=True, exist_ok=True)
            with archive.extractfile(member) as source, target.open('xb') as sink:
                shutil.copyfileobj(source, sink)
            if member.name in expected:
                row = expected[member.name]
                require(row['bytes'] == target.stat().st_size and row['sha256'] == sha(target),
                        'archive member differs from its original inventory')
            target.chmod(0o755 if member.mode & 0o111 else 0o644)
    base_dir = destination / role
    build = base_dir / 'build'
    ci = read(base_dir / 'ci-execution.json')
    require(ci == read(container / ('artifact-' + role) / 'ci-execution.json'),
            'inner/outer CI records differ')
    require(ci['schema'] == contract['ci_schema'] and ci['role'] == role
            and ci['actual_head'] == ci['expected_head'] == contract['source']
            and ci['harness_head'] == contract['harness']
            and ci['ci_wrapper_sha256'] == contract['ci_wrapper_sha256']
            and ci['original_builder_sha256'] == ORIGINAL_BUILDER_SHA
            and ci.get('complete') is True and ci['exit_code'] == 0 and not ci['timed_out']
            and ci['error'] is None and ci['build_artifacts_quiescent'] is True
            and ci['product_benchmarks_executed'] is False
            and RUSTC_COMMIT in ci['compiler']
            and '2.39' in ci['system_runtime']['glibc'].splitlines()[0]
            and 'VERSION_ID="24.04"' in ci['system_runtime']['os_release'],
            'original CI source/compiler/completion contract differs')
    manifest_path = build / 'manifest.json'
    require(sha(manifest_path) == ci['manifest_sha256'] == contract['manifest_sha256'],
            'manifest is not the pinned original')
    top = read(manifest_path)
    if label == 'main':
        require('builder_kind' not in top and set(top['artifacts']) == {'native', 'server'},
                'main is not the original independent-native/server builder')
        normal = ordinary = top
        ordinary_path = manifest_path
        release_contract(normal, contract)
        for phase in ('native', 'server'):
            require(cargo_rows(build / (phase + '.jsonl')) == normal['artifacts'][phase],
                    'main actual Cargo stream differs from its manifest')
            selected(normal['artifacts'][phase], 'nazo_state', ['lib'], contract['native_features'], phase == 'server')
            selected(normal['artifacts'][phase], 'nazo_linux_io', ['lib'], [], phase == 'server')
        selected(normal['artifacts']['server'], 'nazo_state_server', ['lib'], [], False)
        selected(normal['artifacts']['server'], 'nazo-state-server', ['bin'], [], False)
        require(set(ordinary['binaries']) == {'native-driver', 'wire-driver', 'server'},
                'main ordinary surface set changed')
        link_profiles(ordinary, 2)
        normal_features = {phase: [dict(name=row['target']['name'], kind=row['target']['kind'],
                                      features=row['features'], fresh=row['fresh'])
                            for row in normal['artifacts'][phase]] for phase in ('native', 'server')}
    else:
        require(top.get('complete') is True and top['builder_kind'] == contract['builder_kind']
                and top['source_hashes'] == builder_sources[label]
                and ci['service_builder_sha256'] == builder_sources[label]['build.py']
                and top['normal_libraries'] == top['linked_artifact_identities_after'],
                'normal helper or dependency/link completion differs')
        for key in ('base_manifest', 'preclean_receipt', 'controls_manifest'):
            companion = build / Path(top[key + '_path']).name
            require(sha(companion) == top[key + '_sha256'], 'original companion record changed')
        normal = read(build / Path(top['base_manifest_path']).name)
        require(normal == top['base'] and normal['builder_kind'] == contract['builder_kind'],
                'inline normal record differs from its retained file')
        release_contract(normal, contract)
        preclean = read(build / Path(top['preclean_receipt_path']).name)
        require(preclean['complete'] is True and preclean['source'] == normal['source'],
                'normal preclean receipt source differs')
        rows = normal['artifacts']['normal']
        require(set(normal['artifacts']) == {'normal'}
                and cargo_rows(build / 'normal.jsonl') == rows
                and sha(build / 'normal.jsonl') == normal['normal_stream_sha256']
                and all(row['profile']['test'] is False for row in rows),
                'retained single normal Cargo stream differs')
        for name, kind, features in (('nazo_state', ['lib'], contract['native_features']),
                                    ('nazo_linux_io', ['lib'], []),
                                    ('nazo_state_server', ['lib'], contract['server_features']),
                                    ('nazo-state-server', ['bin'], contract['server_features'])):
            selected(rows, name, kind, features, False)
        require(normal['normal_command'][1:] == ['build', '--release', '--offline', '--locked',
                '--message-format=json-render-diagnostics', '-p', 'nazo-state-server', '--lib',
                '--bin', 'nazo-state-server', '--config',
                'profile.release.package.nazo-state-server.codegen-units=128'],
                'actual full-service normal Cargo invocation differs')
        ordinary_path = build / Path(top['controls_manifest_path']).name
        ordinary = read(ordinary_path)
        require(ordinary['complete'] is True and ordinary['artifacts'] == normal['artifacts']
                and ordinary['source'] == normal['source']
                and ordinary['normal_libraries'] == normal['normal_libraries']
                and set(ordinary['binaries']) == {'native-driver', 'wire-driver', 'commands-driver', 'server'},
                'ordinary driver bundle is not from the same normal service closure')
        release_contract(ordinary, contract)
        link_profiles(ordinary, 3)
        normal_features = copy.deepcopy(top['feature_contract'])
    require(sha(ordinary_path) == contract['ordinary_manifest_sha256'],
            'ordinary driver manifest is not the exact planned artifact')
    for name, entry in ordinary['binaries'].items():
        binary = build / Path(entry['path']).name
        require(sha(binary) == entry['sha256']
                and binary.stat().st_size == expected[role + '/build/' + binary.name]['bytes']
                and entry.get('bytes', binary.stat().st_size) == binary.stat().st_size
                and os.access(binary, os.X_OK), 'ordinary executable identity changed: ' + name)
        with binary.open('rb') as source:
            require(source.read(4) == b'\x7fELF', 'ordinary executable is not an ELF')
    return dict(label=label, contract=contract, base=str(base_dir), ci=ci,
                manifest=identity(manifest_path), ordinary_manifest=identity(ordinary_path),
                archive=identity(packed), inventory=identity(base_dir / 'inventory.json'),
                files_verified=len(expected), feature_contract=normal_features,
                normal_dependency_scope='Retained actual build/link before-and-after identities; dependency rlibs are not rehashed locally if absent from the original archive.',
                source_path_scope='Historical source/build paths preserved; this is not a fresh same-path paired build.')


def localize_role(role, product, private, public):
    """Only binary paths change; source, profiles, features and histories stay exact."""
    original = Path(product['ordinary_manifest']['path'])
    manifest = copy.deepcopy(read(original))
    target = private / 'roles' / role
    target.mkdir(parents=True, exist_ok=False)
    changes = []
    for name, entry in manifest['binaries'].items():
        source = original.parent / Path(entry['path']).name
        destination = target / name
        require(sha(source) == entry['sha256'] and os.access(source, os.X_OK),
                'source executable changed before role localization')
        os.link(source, destination)
        require(sha(destination) == entry['sha256'], 'role hardlink differs')
        old = entry['path']
        entry['path'] = str(destination)
        changes.append(dict(field='binaries.' + name + '.path', old=old, new=str(destination)))
    path = public / ('ordinary-' + role + '.json')
    save(path, manifest)
    reversed_view = copy.deepcopy(manifest)
    for name, entry in reversed_view['binaries'].items():
        entry['path'] = read(original)['binaries'][name]['path']
    require(reversed_view == read(original), 'localization changed a field other than an executable path')
    return dict(role=role, product=product['label'], original=identity(original), localized=identity(path),
                binaries=manifest['binaries'], changes=changes)
