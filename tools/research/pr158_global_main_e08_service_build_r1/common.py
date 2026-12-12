"""Exact per-source normal-build contracts; historical main has no Commands API."""
import hashlib
import importlib.util
import json
from pathlib import Path, PurePosixPath
from urllib.parse import unquote

VERSION = 'pr158-lua-recovery-r1'
HERE = Path(__file__).resolve().parent
SOURCES = ('PLAN.md', 'frozen-originals.json', 'common.py', 'build.py', 'run.py',
           'summary.py', 'driver.rs', 'read.lua', 'write_read.lua', 'set_value.lua', 'compute.lua', 'library.lua',
           'panel.json', 'smoke.json')

CURRENT_BUILDER = 'single-normal-cargo-global-main-e08-default-r1'
SOURCE_CONTRACTS = {"6b95449d493b72690265a5ec23ec0c7dcad1bf8e":{"tree":"6892a9461443f7a5b9253d6e0a927e259284e4df","role":"main","core_features":["default","fixed-clock","persistence"],"server_features":[],"commands":False,"server_build_script":False},"e08ec3a4984c6d04eddd08bce13f3b87a95b2f20":{"tree":"882c9214b327023a414b7ddd898910a3977a2c79","role":"e08","core_features":["fixed-clock","json","key-watch","persistence","probabilistic","replication","search","timeseries","vector"],"server_features":["cluster","default","json","lua","probabilistic","replication","search","sentinel","timeseries","vector"],"commands":True,"server_build_script":True}}
COMPATIBILITY_POLICY = 'exact-main-e08-role-contracts-intentionally-different-full-default-closures-r1'
NORMAL_PROFILE = dict(opt_level='3', debuginfo=1, debug_assertions=False,
                      overflow_checks=False, test=False)


def digest(path):
    with Path(path).open('rb') as source:
        return hashlib.file_digest(source, 'sha256').hexdigest()


def hashes():
    return {name: digest(HERE / name) for name in SOURCES}


def frozen(directory, module):
    directory = Path(directory).resolve()
    expected = json.loads((HERE / 'frozen-originals.json').read_text())
    for name, value in expected.items():
        if digest(directory / name) != value:
            raise ValueError('immutable original harness changed: ' + name)
    spec = importlib.util.spec_from_file_location('pr158_original_' + module,
                                                directory / (module + '.py'))
    value = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(value)
    return value


def write_json(path, value):
    path = Path(path)
    temporary = path.with_name(path.name + '.pending')
    temporary.write_text(json.dumps(value, indent=2, sort_keys=True) + '\n')
    temporary.replace(path)


def feature_contract(manifest):
    # Paths differ across worktrees; actual target names/kinds/features do not.
    return {label: sorted({json.dumps([row['target']['name'], row['target']['kind'],
                                     sorted(row.get('features', []))])
                           for row in rows})
            for label, rows in manifest['artifacts'].items()}


def source_contract(manifest):
    kind = manifest.get('builder_kind')
    if kind != CURRENT_BUILDER:
        raise ValueError('only this exact main/e08 normal builder is accepted')
    if manifest['source_hashes'] != hashes():
        raise ValueError('unrecognized or changed exact helper source set')
    base = manifest['base']
    source = base['source']
    expected = SOURCE_CONTRACTS.get(source['head'])
    if (expected is None or source['head_tree'] != expected['tree']
            or base.get('builder_kind') != kind or base.get('complete') is not True
            or source['dirty'] is not False or source['untracked']
            or base['source_role'] != expected['role']
            or base['profile'] != 'release' or base['native_only'] is not False
            or base['checked_in_release_profile'] != {'debug': 1, 'lto': 'thin', 'codegen-units': 1}
            or base['service_codegen_units'] != 1
            or base['service_codegen_override_applied'] is not False):
        raise ValueError('exact main/e08 normal build identity/profile contract differs')
    return kind, expected

def comparison_contract(manifest):
    """Preserve every feature and artifact/profile for this exact current source."""
    kind, expected = source_contract(manifest)
    server_features = expected['server_features']
    base = manifest['base']
    if (set(base['artifacts']) != {'normal'}
            or manifest['feature_contract'] != feature_contract(base)):
        raise ValueError('stored raw feature union differs from actual normal artifacts')
    repo = PurePosixPath(base['repository'])
    if not repo.is_absolute() or '..' in repo.parts:
        raise ValueError('normal repository identity is not an absolute canonical path')
    rows = base['artifacts']['normal']
    selected = {}
    for name, relative, expected_features in (
            ('nazo_state', 'src/lib.rs', expected['core_features']),
            ('nazo_state_server', 'crates/nazo-state-server/src/lib.rs', server_features)):
        matches = [row for row in rows
                   if row['target']['name'] == name and row['target']['kind'] == ['lib']]
        if len(matches) != 1:
            raise ValueError('normal first-party library roster differs: ' + name)
        row = matches[0]
        if (row['target']['src_path'] != str(repo / relative)
                or sorted(row['features']) != expected_features
                or row['profile'] != NORMAL_PROFILE or row['fresh'] is not False):
            raise ValueError('normal first-party source/features/profile differ: ' + name)
        selected[name] = row['package_id']
    server_id = selected['nazo_state_server']
    local_rows, server_targets, records, features = [], [], [], set()
    for row in rows:
        if row['profile']['test'] is not False:
            raise ValueError('test artifact is not a normal build input')
        package = row['package_id']
        target = dict(row['target'])
        source_path = target.pop('src_path')
        normalized_package = package
        if package.startswith('path+file://'):
            location, separator, fragment = package[len('path+file://'):].partition('#')
            location = PurePosixPath(unquote(location))
            source_path = PurePosixPath(source_path)
            if (not separator or not fragment or '..' in location.parts
                    or '..' in source_path.parts or row['fresh'] is not False):
                raise ValueError('invalid or reused repository-local producer')
            relative_package = location.relative_to(repo).as_posix()
            target['src_path'] = source_path.relative_to(repo).as_posix()
            normalized_package = ['repository', relative_package, fragment]
            local_rows.append(row)
            if package == selected['nazo_state'] and relative_package != '.':
                raise ValueError('Native producer is outside the repository root')
            if package == server_id and relative_package != 'crates/nazo-state-server':
                raise ValueError('service producer is outside its first-party package')
        elif package in selected.values():
            raise ValueError('first-party library has a non-local package identity')
        actual_features = sorted(row['features'])
        if len(actual_features) != len(set(actual_features)):
            raise ValueError('duplicate feature marker in normal artifact')
        if package == server_id:
            if actual_features != server_features:
                raise ValueError('one service target has a different full feature roster')
            server_targets.append((tuple(target['kind']), target['name'], target['src_path']))
            if target['kind'] in (['lib'], ['bin']) and row['profile'] != NORMAL_PROFILE:
                raise ValueError('service library/bin release profile differs')
        features.add(json.dumps([target['name'], target['kind'], actual_features]))
        records.append(json.dumps(dict(package=normalized_package, target=target,
                                       features=actual_features, profile=row['profile']), sort_keys=True))
    if local_rows != base['local_producer_artifacts']:
        raise ValueError('captured first-party producer list differs from the normal stream')
    expected_targets = [
        (('lib',), 'nazo_state_server', 'crates/nazo-state-server/src/lib.rs'),
        (('bin',), 'nazo-state-server', 'crates/nazo-state-server/src/main.rs'),
    ]
    if expected['server_build_script']:
        expected_targets.append((('custom-build',), 'build-script-build',
                                 'crates/nazo-state-server/build.rs'))
    if sorted(server_targets) != sorted(expected_targets):
        raise ValueError('full service build-script/lib/bin roster differs')
    # Keep multiplicity: equally named/profiled Cargo dependency variants must
    # not be collapsed into one presumed producer. Output/cache paths differ.
    return dict(policy=COMPATIBILITY_POLICY, source_role=expected['role'],
                expected_core_features=expected['core_features'],
                expected_server_features=server_features, feature_union={'normal': sorted(features)},
                normal_artifacts=sorted(records))


def check_script_digests():
    # SCRIPT LOAD is checked against exact embedded expected digest bytes.
    text = (HERE / 'driver.rs').read_text()
    for name, const in (('read.lua', 'READ_SHA'), ('write_read.lua', 'WRITE_SHA'),
                        ('set_value.lua', 'SET_VALUE_SHA'), ('compute.lua', 'COMPUTE_SHA')):
        expected = hashlib.sha1((HERE / name).read_bytes()).hexdigest()
        if f'const {const}: &[u8] = b"{expected}";' not in text:
            raise ValueError('SCRIPT LOAD oracle no longer matches ' + name)


def check_manifest(path):
    path = Path(path).resolve()
    manifest = json.loads(path.read_text())
    if manifest.get('complete') is not True or manifest.get('version') != VERSION:
        raise ValueError('incomplete or incompatible Lua build manifest')
    _, expected = source_contract(manifest)
    if not expected['commands']:
        raise ValueError('main has no Lua/Commands surface; use its ordinary controls-manifest')
    if set(manifest['binaries']) != {'server', 'wire-driver', 'commands-driver'}:
        raise ValueError('unexpected Lua binary roster')
    for name, binary in manifest['binaries'].items():
        if digest(binary['path']) != binary['sha256'] or Path(binary['path']).stat().st_size != binary['bytes']:
            raise ValueError('binary changed after build: ' + name)
    if digest(manifest['base_manifest_path']) != manifest['base_manifest_sha256']:
        raise ValueError('captured normal build manifest changed after linking')
    if json.loads(Path(manifest['base_manifest_path']).read_text()) != manifest['base']:
        raise ValueError('inline normal build record differs from its retained file')
    if digest(manifest['preclean_receipt_path']) != manifest['preclean_receipt_sha256']:
        raise ValueError('local dependency preclean receipt changed after linking')
    if manifest['normal_libraries'] != manifest['linked_artifact_identities_after']:
        raise ValueError('captured dependency closure changed during direct linking')
    if digest(manifest['controls_manifest_path']) != manifest['controls_manifest_sha256']:
        raise ValueError('control executable manifest changed after linking')
    comparison_contract(manifest)
    return manifest
