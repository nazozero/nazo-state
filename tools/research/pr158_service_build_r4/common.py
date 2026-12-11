"""Shared source/manifest checks for the explicitly versioned Lua experiment."""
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

CURRENT_BUILDER = 'single-normal-cargo-recovery-r4'
LEGACY_BUILDER = 'single-normal-cargo-recovery-r3'
COMPATIBILITY_POLICY = 'r3-r4-full-server-lua-marker-only-v1'
LEGACY_SOURCE_HASHES = {
    "PLAN.md": "85a8a15d20f8872ef317d05d86da6ac9c16f2a23d0da526c956ff69de5047514",
    "build.py": "203c3290de5cc55c40402ebd462500829ebe7cb84d3d7475dd4d46346d9122b6",
    "common.py": "9bb0cb71d0f7b3edff544199f27630cb97dec1409ed448b5fd5d6a2017697d41",
    "compute.lua": "574d564043dfe4318acf0a4046ab5c6ae6bfb936aa7371f4743ae2c922de4c26",
    "driver.rs": "9ec8f36dd7d9a2afc2b126ee5a8bb0745189a5ec392c2033f5c82e7afbb93f66",
    "frozen-originals.json": "1c48d2983e560c7e0b81089d1408b405fd8ad6ecb873af0be7ced930b9fb7298",
    "library.lua": "bc3fcd03ff47cb35bf6f281053f80f72c7760b5f2fc63fa4cb4fe02075d83a80",
    "panel.json": "9b98ade57fd70cfb6e63ceb1a2af533675d6c9e9210c2151212cc07416a8d0f0",
    "read.lua": "df06c9bfe6a9e68f1b25beeb80b1a8650adf8eea12b24bd900621fb8501e3e0e",
    "run.py": "3af1d9acc392d10231b6d0ba64748ba254ff49a6ce01eecf7d2c035fe482c36b",
    "set_value.lua": "aab08b2f45a69b09210e37bd28b0ae5d6ca9f0fab92ac91945a73e7e7e78c7b1",
    "smoke.json": "946b5407be73c68b48f9409f539e11d766fafb5979978498d70d95cd80cad7aa",
    "summary.py": "80c7b74c00dcd8c556954db928c9a6874ae40ee34db4c809d84122ed2d1ff79c",
    "write_read.lua": "04bd5b82851859fedd021d95c193074629f7bb2446b71134201c1fd5d9eb7c46"
}
LEGACY_PRODUCTS = {
    'ff77e624151ad976ce7ef4440fe2a95b3e96c507': '82962894fa8e6c5352cd4571bdc129732144ab45',
    'b4778fa5ef1e56a2c4c827c92e63573709d945a0': '4d3c2dd9b72d7322c34f849c5098226a4846e5ee',
}
SERVER_FEATURES = ['default', 'json', 'probabilistic', 'sentinel', 'timeseries', 'vector']
NATIVE_FEATURES = ['fixed-clock', 'json', 'key-watch', 'persistence',
                   'probabilistic', 'search', 'timeseries', 'vector']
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
    if kind == LEGACY_BUILDER:
        expected = LEGACY_SOURCE_HASHES
        source = manifest['base']['source']
        if LEGACY_PRODUCTS.get(source['head']) != source['head_tree']:
            raise ValueError('legacy reuse is limited to the two frozen product sources')
        server_features = SERVER_FEATURES
    elif kind == CURRENT_BUILDER:
        expected = hashes()
        server_features = sorted(SERVER_FEATURES + ['lua'])
    else:
        raise ValueError('unrecognized Lua builder revision')
    if manifest['source_hashes'] != expected:
        raise ValueError('unrecognized or changed exact Lua helper source set')
    base = manifest['base']
    if (base.get('builder_kind') != kind or base.get('complete') is not True
            or base['source']['dirty'] is not False or base['source']['untracked']
            or base['profile'] != 'ci-release' or base['native_only'] is not False
            or base['checked_in_release_profile'] != {'debug': 1, 'lto': 'thin', 'codegen-units': 1}
            or base['service_codegen_units'] != 128):
        raise ValueError('normal full build identity/profile contract differs')
    return kind, server_features


def comparison_contract(manifest):
    """Preserve every artifact/profile; normalize only a proved server marker."""
    kind, server_features = source_contract(manifest)
    base = manifest['base']
    if (set(base['artifacts']) != {'normal'}
            or manifest['feature_contract'] != feature_contract(base)):
        raise ValueError('stored raw feature union differs from actual normal artifacts')
    repo = PurePosixPath(base['repository'])
    if not repo.is_absolute() or '..' in repo.parts:
        raise ValueError('normal repository identity is not an absolute canonical path')
    rows = base['artifacts']['normal']
    selected = {}
    for name, relative, expected in (
            ('nazo_state', 'src/lib.rs', NATIVE_FEATURES),
            ('nazo_state_server', 'crates/nazo-state-server/src/lib.rs', server_features)):
        matches = [row for row in rows
                   if row['target']['name'] == name and row['target']['kind'] == ['lib']]
        if len(matches) != 1:
            raise ValueError('normal first-party library roster differs: ' + name)
        row = matches[0]
        if (row['target']['src_path'] != str(repo / relative)
                or sorted(row['features']) != expected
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
            if kind == CURRENT_BUILDER:
                actual_features.remove('lua')
        features.add(json.dumps([target['name'], target['kind'], actual_features]))
        records.append(json.dumps(dict(package=normalized_package, target=target,
                                       features=actual_features, profile=row['profile']), sort_keys=True))
    if local_rows != base['local_producer_artifacts']:
        raise ValueError('captured first-party producer list differs from the normal stream')
    expected_targets = [
        (('custom-build',), 'build-script-build', 'crates/nazo-state-server/build.rs'),
        (('lib',), 'nazo_state_server', 'crates/nazo-state-server/src/lib.rs'),
        (('bin',), 'nazo-state-server', 'crates/nazo-state-server/src/main.rs'),
    ]
    if sorted(server_targets) != sorted(expected_targets):
        raise ValueError('full service build-script/lib/bin roster differs')
    # Keep multiplicity: equally named/profiled Cargo dependency variants must
    # not be collapsed into one presumed producer. Output/cache paths differ.
    return dict(policy=COMPATIBILITY_POLICY, feature_union={'normal': sorted(features)},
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
    source_contract(manifest)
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
