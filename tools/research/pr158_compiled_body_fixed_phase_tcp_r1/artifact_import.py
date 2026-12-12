"""Exact compiled-body R2 normal artifacts for a separate fixed-phase TCP diagnostic."""
import copy
import hashlib
import json
import os
import re
from pathlib import Path, PurePosixPath
import shutil
import sys
import tarfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE / 'builder'))
import common as builder_common
import build as builder_build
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



def cargo_rows(path):
    """Strict Cargo JSON plus explicitly identified -vv build-script forwarding."""
    def reject_constant(value):
        raise ValueError('non-JSON numeric constant: ' + value)

    def unique_object(pairs):
        result = {}
        for key, value in pairs:
            require(key not in result, 'duplicate JSON object key: ' + key)
            result[key] = value
        return result

    forwarded = re.compile(r'\[(?P<crate>[A-Za-z0-9_-]+) (?P<version>[0-9]+\.[0-9]+\.[0-9]+(?:-[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]+)?)\] cargo::?[^\r\n]+')
    data = Path(path).read_bytes()
    lines = data.splitlines(keepends=True)
    records, forwarded_lines, line_numbers, prefixes = [], [], [], {}
    for number, raw in enumerate(lines, 1):
        line = raw.decode('utf-8')
        try:
            record = json.loads(line, parse_constant=reject_constant, object_pairs_hook=unique_object)
        except json.JSONDecodeError:
            match = forwarded.fullmatch(line.rstrip('\r\n'))
            require(match is not None, 'unknown non-JSON Cargo stdout at line ' + str(number))
            forwarded_lines.append(raw)
            line_numbers.append(number)
            prefix = match.group('crate') + ' ' + match.group('version')
            prefixes[prefix] = prefixes.get(prefix, 0) + 1
        else:
            require(isinstance(record, dict), 'Cargo JSON record is not an object at line ' + str(number))
            records.append(record)
    finished = [row for row in records if row.get('reason') == 'build-finished']
    require(len(finished) == 1 and finished[0]['success'] is True,
            'retained Cargo stream did not finish successfully')
    return dict(artifacts=[row for row in records if row.get('reason') == 'compiler-artifact'],
                receipt=dict(total_lines=len(lines), json_records=len(records),
                    forwarded_lines=len(forwarded_lines), forwarded_line_numbers=line_numbers,
                    forwarded_prefix_counts=prefixes,
                    forwarded_bytes=sum(map(len, forwarded_lines)),
                    forwarded_sha256=hashlib.sha256(b''.join(forwarded_lines)).hexdigest(),
                    full_stream_sha256=hashlib.sha256(data).hexdigest(),
                    accepted_non_json='Only [crate semver] cargo:... or cargo::...; raw stream is retained unchanged'))



def selected(rows, name, kind, features, fresh):
    values = [row for row in rows if row['target']['name'] == name and row['target']['kind'] == kind]
    require(len(values) == 1 and values[0]['profile'] == PROFILE
            and sorted(values[0]['features']) == features and values[0]['fresh'] is fresh,
            'normal source/feature/profile/freshness mismatch for ' + name)
    return values[0]



def link_profiles(ordinary, expected_count):
    commands = [command for command in ordinary['commands'] if Path(command[0]).name == 'rustc']
    require(len(commands) == expected_count, 'ordinary driver link command count differs')
    for command in commands:
        options = [command[i + 1] for i, token in enumerate(command[:-1]) if token == '-C']
        require(options == ['opt-level=3', 'codegen-units=1', 'lto=thin', 'debuginfo=1']
                and '--edition=2024' in command
                and not any('target-cpu' in token or 'target-feature' in token for token in command),
                'ordinary Rust driver optimization or CPU contract differs')



def products_with_pins(path):
    path = Path(path).resolve()
    require(path == (HERE / 'artifact-pins.json').resolve(), 'artifact binding must be the separately published exact input')
    pins = read(path)
    fixed = read(HERE / 'products.json')
    require(set(pins) == {'schema', 'complete', 'source_pins_sha256', 'products'}
            and pins['schema'] == 'pr158-compiled-body-fixed-phase-artifact-pins-r1'
            and pins['complete'] is True
            and pins['source_pins_sha256'] == sha(HERE / 'source-pins.json')
            and set(pins['products']) == set(fixed), 'incomplete or incompatible source/artifact binding')
    fields = {'artifact_id', 'archive_sha256', 'archive_bytes', 'manifest_sha256',
              'ordinary_manifest_sha256', 'zip_sha256', 'zip_bytes'}
    for label, values in pins['products'].items():
        require(set(values) == fields, 'artifact payload pin fields differ')
        for key, value in values.items():
            if key in ('artifact_id', 'archive_bytes', 'zip_bytes'):
                require(type(value) is int and value > 0, 'unresolved artifact integer: ' + label + '/' + key)
            else:
                require(isinstance(value, str) and len(value) == 64
                        and all(c in '0123456789abcdef' for c in value), 'unresolved artifact digest: ' + label + '/' + key)
        fixed[label].update(values)
    return fixed


def release_contract(base, contract):
    require(base.get('complete') is True
            and base['source']['head'] == contract['source']
            and base['source']['head_tree'] == contract['tree']
            and base['source']['dirty'] is False and not base['source']['untracked']
            and base['builder_kind'] == builder_common.CURRENT_BUILDER
            and base['profile'] == 'release' and base['native_only'] is False
            and base['checked_in_release_profile'] == {'debug': 1, 'lto': 'thin', 'codegen-units': 1}
            and base['service_codegen_units'] == 1 and base['service_codegen_override_applied'] is False
            and base['wrapper_sha256'] is None and base['driver_source_sha256'] == DRIVER_SHA
            and 'release: 1.100.0\n' in base['rustc'] and RUSTC_COMMIT in base['rustc'],
            'exact default-CGU1 normal source/profile/compiler contract differs')
    environment = base['environment']
    require(not any(k in environment for k in ('RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS',
                                              'RUSTC_WRAPPER', 'RUSTC_WORKSPACE_WRAPPER', 'RUSTC_BOOTSTRAP'))
            and not any(k.startswith('CARGO_PROFILE_RELEASE_') for k in environment),
            'unexpected compiler/profile overrides')


def import_product(label, contract, artifacts, private):
    """Inventory-check the exact archive; preserve original manifests without rewriting."""
    role = contract['archive_role']
    container = artifacts / label
    packed = container / ('artifact-' + role + '.tar.gz')
    archive_record = read(container / ('artifact-' + role + '.archive.json'))
    require(archive_record.get('complete') is True and archive_record['role'] == role
            and archive_record['archive_policy'] == 'quiescent_build_and_logs',
            'artifact is not a complete, quiescent service build')
    require(archive_record['sha256'] == sha(packed) == contract['archive_sha256']
            and archive_record['bytes'] == packed.stat().st_size == contract['archive_bytes'],
            'downloaded archive is not the exact bound artifact')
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
    require(ci['schema'] == 'pr158-ci-lua-compiled-body-r2-default-service-build-r1' and ci['role'] == role
            and ci['actual_head'] == ci['expected_head'] == contract['source']
            and ci['actual_tree'] == contract['tree'] and ci['harness_head'] == contract['harness']
            and ci['ci_wrapper_sha256'] == contract['ci_wrapper_sha256']
            and ci['original_builder_sha256'] == ORIGINAL_BUILDER_SHA
            and ci.get('complete') is True and ci['exit_code'] == 0 and not ci['timed_out']
            and ci['error'] is None and ci['build_artifacts_quiescent'] is True
            and ci['product_benchmarks_executed'] is False and RUSTC_COMMIT in ci['compiler']
            and '2.39' in ci['system_runtime']['glibc'].splitlines()[0]
            and 'VERSION_ID="24.04"' in ci['system_runtime']['os_release'],
            'original CI source/compiler/completion contract differs')
    manifest_path = build / 'manifest.json'
    require(sha(manifest_path) == ci['manifest_sha256'] == contract['manifest_sha256'],
            'manifest is not the bound original')
    top = read(manifest_path)
    builder_sources = read(HERE / 'builder-sources.json')
    require(builder_sources == builder_common.hashes()
            and top.get('complete') is True and top['builder_kind'] == contract['builder_kind']
            and top['source_hashes'] == builder_sources
            and ci['service_builder_sha256'] == builder_sources['build.py']
            and top['normal_libraries'] == top['linked_artifact_identities_after'],
            'normal helper or captured dependency/link completion differs')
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
    parsed_cargo = cargo_rows(build / 'normal.jsonl')
    require(set(normal['artifacts']) == {'normal'} and parsed_cargo['artifacts'] == rows
            and sha(build / 'normal.jsonl') == normal['normal_stream_sha256']
            and sha(build / 'normal.stderr') == normal['normal_stderr_sha256']
            and all(row['profile']['test'] is False for row in rows), 'retained single normal Cargo stream differs')
    for name, kind, features in (('nazo_state', ['lib'], contract['native_features']),
                                ('nazo_linux_io', ['lib'], []),
                                ('nazo_state_server', ['lib'], contract['server_features']),
                                ('nazo-state-server', ['bin'], contract['server_features'])):
        selected(rows, name, kind, features, False)
    require(normal['normal_command'][1:] == ['build', '--release', '--offline', '--locked',
            '--message-format=json-render-diagnostics', '-p', 'nazo-state-server', '--lib',
            '--bin', 'nazo-state-server', '-vv'], 'actual normal Cargo invocation is not default release')
    rustc_proof = read(build / 'normal-rustc-contract.json')
    require(sha(build / 'normal-rustc-contract.json') == normal['normal_rustc_contract_sha256']
            and rustc_proof['complete'] is True and rustc_proof['source'] == normal['source']
            and rustc_proof['checked_in_release_profile'] == normal['checked_in_release_profile']
            and rustc_proof['service_codegen_override_applied'] is False
            and rustc_proof['stderr_sha256'] == sha(build / 'normal.stderr')
            and rustc_proof['commands'] == normal['normal_rustc_contract']
                == builder_build.normal_rustc_contract(build / 'normal.stderr'),
            'actual fresh core/library/server rustc flags differ from checked-in CGU1')
    normal_features = builder_common.comparison_contract(top)
    ordinary_path = build / Path(top['controls_manifest_path']).name
    ordinary = read(ordinary_path)
    require(ordinary['complete'] is True and ordinary['artifacts'] == normal['artifacts']
            and ordinary['source'] == normal['source']
            and ordinary['normal_libraries'] == normal['normal_libraries']
            and set(ordinary['binaries']) == {'native-driver', 'wire-driver', 'commands-driver', 'server'}
            and set(top['binaries']) == {'wire-driver', 'commands-driver', 'server'},
            'Lua and ordinary drivers are not from the same full normal closure')
    release_contract(ordinary, contract)
    link_profiles(ordinary, 3)
    link_profiles(top, 5)
    require(top['commands'][:3] == ordinary['commands'], 'ordinary links differ from normal five-driver stream')
    require(sha(ordinary_path) == contract['ordinary_manifest_sha256'], 'ordinary manifest is not bound')
    for record in (ordinary, top):
        for name, entry in record['binaries'].items():
            binary = build / Path(entry['path']).name
            require(sha(binary) == entry['sha256']
                    and binary.stat().st_size == expected[role + '/build/' + binary.name]['bytes']
                    and entry.get('bytes', binary.stat().st_size) == binary.stat().st_size
                    and os.access(binary, os.X_OK), 'executable identity changed: ' + name)
            with binary.open('rb') as source:
                require(source.read(4) == b'\x7fELF', 'measured executable is not an ELF')
    return dict(label=label, contract=contract, base=str(base_dir), ci=ci,
                manifest=identity(manifest_path), ordinary_manifest=identity(ordinary_path),
                archive=identity(packed), inventory=identity(base_dir / 'inventory.json'),
                files_verified=len(expected), feature_contract=normal_features,
                cargo_stdout_parse=parsed_cargo['receipt'],
                unpacked_bytes=sum(row['bytes'] for row in expected.values()),
                normal_dependency_scope='Real normal build/link before-and-after identities are preserved. Dependency rlibs absent from the archive are not rehashed in this measurement job.',
                source_path_scope='Original same source-directory spelling and clean normal builds are retained; no claimed identity with historical CGU128 artifacts.')


def localize_role(role, product, private, public):
    """One equal-length role directory; explicit paths-only views of both driver families."""
    build = Path(product['base']) / 'build'
    top_path = build / 'manifest.json'
    ordinary_path = build / 'controls-manifest.json'
    original_top, original_ordinary = read(top_path), read(ordinary_path)
    top, ordinary = copy.deepcopy(original_top), copy.deepcopy(original_ordinary)
    target = private / 'roles' / role
    target.mkdir(parents=True, exist_ok=False)
    changes = []
    for record, prefix in ((top, 'lua-'), (ordinary, 'ordinary-')):
        for name, entry in record['binaries'].items():
            old = entry['path']
            source = build / Path(old).name
            destination = target / (prefix + name)
            require(sha(source) == entry['sha256'] and os.access(source, os.X_OK), 'source ELF changed before localization')
            os.link(source, destination)
            require(sha(destination) == entry['sha256'], 'role hardlink differs')
            entry['path'] = str(destination)
            changes.append(dict(family=prefix, field='binaries.' + name + '.path', old=old, new=str(destination)))
    local_ordinary = public / ('ordinary-' + role + '.json')
    save(local_ordinary, ordinary)
    for key in ('base_manifest', 'preclean_receipt', 'controls_manifest'):
        old = top[key + '_path']
        destination = local_ordinary if key == 'controls_manifest' else public / (key + '-' + role + '.json')
        if key != 'controls_manifest':
            shutil.copy2(build / Path(old).name, destination)
        top[key + '_path'] = str(destination)
        changes.append(dict(family='lua', field=key + '_path', old=old, new=str(destination)))
    top['controls_manifest_sha256'] = sha(local_ordinary)
    local_top = public / ('lua-' + role + '.json')
    save(local_top, top)
    builder_common.check_manifest(local_top)
    reverse_ordinary = copy.deepcopy(ordinary)
    reverse_top = copy.deepcopy(top)
    for name in reverse_ordinary['binaries']:
        reverse_ordinary['binaries'][name]['path'] = original_ordinary['binaries'][name]['path']
    for name in reverse_top['binaries']:
        reverse_top['binaries'][name]['path'] = original_top['binaries'][name]['path']
    for key in ('base_manifest_path', 'preclean_receipt_path', 'controls_manifest_path', 'controls_manifest_sha256'):
        reverse_top[key] = original_top[key]
    require(reverse_top == original_top and reverse_ordinary == original_ordinary,
            'localization changed a field other than declared paths and the localized companion hash')
    return dict(role=role, product=product['label'], directory=str(target),
                originals=dict(lua=identity(top_path), ordinary=identity(ordinary_path)),
                manifests=dict(lua=identity(local_top), ordinary=identity(local_ordinary)),
                binaries=dict(lua=top['binaries'], ordinary=ordinary['binaries']), changes=changes)
