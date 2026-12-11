"""Strict, TCP-only adapter for the reviewed session B frozen-server receipt.

The original manifest is never rewritten. This adapter accepts committed, clean
production sources only, and verifies those sources against Git objects rather
than the current working tree. It does not synthesize Native-driver provenance.
"""
import hashlib
from pathlib import Path, PurePosixPath
import subprocess
import tomllib

PROFILE = 'o3-off-128'
REVIEWED_BUILDERS = {
    '96e160b744f50b5faf995cae34afe75e3268f50ae1be140323b8389b8670301c': 'same reviewed full-service builder with one -vv argv addition for actual compiler evidence',
    '469d231948c815094460b7116e9f48c38700d04fd18f3b52fb01248bc56e99b1': 'original full-service builder',
    'd0d59c88a354dcf9017b60fe6651a5b4b965b540e684487b84947b406455cbfd':
        'same full-service code with optional test execution and separate wire-probe blocks',
}
CORE_FEATURES = ['fixed-clock', 'json', 'key-watch', 'persistence', 'probabilistic',
                 'search', 'timeseries', 'vector']
SERVER_FEATURES = ['default', 'probabilistic', 'sentinel', 'timeseries', 'vector']
RELEASE_ENVIRONMENT = dict(CARGO_PROFILE_RELEASE_OPT_LEVEL='3', CARGO_PROFILE_RELEASE_LTO='off',
    CARGO_PROFILE_RELEASE_DEBUG='0', CARGO_PROFILE_RELEASE_CODEGEN_UNITS='128')
BUILD_ARGUMENTS = ['build', '--offline', '--locked', '--release',
    '--message-format=json-render-diagnostics', '-vv', '-p', 'nazo-state-server', '--bin', 'nazo-state-server']
ARTIFACT_PROFILE = dict(debug_assertions=False, debuginfo=0, opt_level='3', overflow_checks=False, test=False)
MISSING_HISTORICAL_FIELDS = [
    'builder source hash was not recorded by the original build',
    'compiler binary hash/path was not recorded by the original build',
    'wrapper and rustflags removal has reviewed-builder evidence, not a per-build removal receipt',
    'Cargo configuration outside the production source manifest was not captured',
]
VERIFICATION_LIMITS = [
    'frozen server to Cargo executable copy mapping relies on the reviewed builder and original manifest; Cargo artifact has no binary digest',
    'every listed frozen dependency digest is checked; closure completeness is not independently reconstructed from all Cargo artifacts',
    'receipt verification does not constitute an independent reproducible compilation',
]


def digest(path):
    with Path(path).open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def require(condition, message):
    if not condition:
        raise ValueError('session-b manifest: '+message)


def hex_digest(value, width=64):
    return isinstance(value, str) and len(value) == width and all(c in '0123456789abcdef' for c in value)


def builder_identity(path):
    path = path.resolve()
    actual = digest(path)
    require(actual in REVIEWED_BUILDERS, 'builder differs from the reviewed source contracts')
    return dict(path=str(path), sha256=actual, provenance='current reviewed builder; not an original build-time receipt',
                reviewed_variant=REVIEWED_BUILDERS[actual],
                missing_historical_fields=MISSING_HISTORICAL_FIELDS, verification_limits=VERIFICATION_LIMITS)


def production_path(path):
    return path in ('Cargo.toml', 'Cargo.lock') or path.startswith(('src/', 'crates/'))


def committed_sources(manifest):
    """Verify the complete recorded production snapshot against the frozen commit."""
    repo = Path(manifest['repo'])
    head = manifest['head']
    require(hex_digest(head, 40) and hex_digest(manifest['head_tree'], 40), 'invalid Git identity')
    require(manifest['source_diff_sha256'] == hashlib.sha256(b'').hexdigest(),
            'this adapter requires clean committed sources; a recorded dirty diff is unsupported')
    tree = subprocess.check_output(['git', '-C', str(repo), 'rev-parse', head+'^{tree}']).decode().strip()
    require(tree == manifest['head_tree'], 'head_tree differs from the recorded commit')
    raw = subprocess.check_output(['git', '-C', str(repo), 'ls-tree', '-rz', '--full-tree', head])
    tracked = {}
    for item in raw.split(b'\0'):
        if not item:
            continue
        metadata, name = item.split(b'\t', 1)
        mode, kind, oid = metadata.split()
        name = name.decode()
        if production_path(name):
            require(kind == b'blob' and mode in (b'100644', b'100755'),
                    'unsupported production entry: '+name)
            tracked[name] = oid.decode()
    sources = manifest['source_sha256']
    require(isinstance(sources, dict) and set(sources) == set(tracked),
            'recorded production file set differs from HEAD (untracked, deleted or missing source)')
    require(all(hex_digest(value) for value in sources.values()), 'invalid source digest')
    # One cat-file process avoids a subprocess for each source. Only small source
    # blobs are read; frozen binaries/dependencies are never copied.
    names = sorted(tracked)
    blobs = subprocess.check_output(['git', '-C', str(repo), 'cat-file', '--batch'],
        input=('\n'.join(tracked[name] for name in names)+'\n').encode())
    offset, root_cargo = 0, None
    for name in names:
        end = blobs.index(b'\n', offset)
        oid, kind, size = blobs[offset:end].split()
        size = int(size)
        start, offset = end+1, end+1+size
        require(oid.decode() == tracked[name] and kind == b'blob' and blobs[offset:offset+1] == b'\n',
                'Git blob response does not match '+name)
        data = blobs[start:offset]
        require(hashlib.sha256(data).hexdigest() == sources[name],
                'source differs from the frozen commit: '+name)
        if name == 'Cargo.toml':
            root_cargo = tomllib.loads(data.decode())
        offset += 1
    require(offset == len(blobs) and root_cargo is not None, 'incomplete Git source verification')
    release = root_cargo.get('profile', {}).get('release', {})
    require(not any(key in release for key in ('package', 'build-override', 'inherits')),
            'release package/build overrides require a separately reviewed profile')
    configuration = {name:value for name,value in sources.items()
                     if name in ('Cargo.toml', 'Cargo.lock') or name.endswith('/Cargo.toml')}
    return dict(head=head, head_tree=tree, production_files=len(names),
                verified_against='committed Git objects; current working tree is not used'), release, configuration


def verify_artifact(record, label):
    require(isinstance(record, dict) and hex_digest(record.get('sha256')), 'invalid artifact identity: '+label)
    require(digest(record['path']) == record['sha256'], 'frozen artifact changed: '+label)


def validate_manifest(manifest):
    require('binaries' not in manifest and 'profile' not in manifest,
            'expected the original session B schema, not a translated performance manifest')
    require(manifest.get('complete') is True and manifest.get('exit_code') == 0
            and manifest.get('sources_unchanged') is True, 'build did not complete with unchanged sources')
    command = manifest['command']
    require(isinstance(command, list) and len(command) == len(BUILD_ARGUMENTS)+1
            and isinstance(command[0], str) and Path(command[0]).name == 'cargo'
            and command[1:] == BUILD_ARGUMENTS, 'expected the exact full-service release build command')
    env = manifest['environment']
    require(set(env) == set(RELEASE_ENVIRONMENT) | {'CARGO_BUILD_JOBS', 'CARGO_INCREMENTAL', 'CARGO_TARGET_DIR'},
            'unexpected or missing compiler environment fields')
    require(all(env[key] == value for key,value in RELEASE_ENVIRONMENT.items())
            and env['CARGO_BUILD_JOBS'] == '2' and env['CARGO_INCREMENTAL'] == '0'
            and Path(env['CARGO_TARGET_DIR']).is_absolute(), 'expected O3/off/debug0/all-CGU128 environment')
    rustc = manifest['rustc']
    require(isinstance(rustc, str) and rustc.startswith('rustc ')
            and all('\n'+field in rustc for field in ('commit-hash:', 'host:', 'LLVM version:')),
            'missing verbose rustc identity')
    source_verification, release, configuration = committed_sources(manifest)
    artifacts = manifest['artifacts']
    expected = {'nazo_state': ('src/lib.rs', ['lib'], CORE_FEATURES),
        'nazo_state_server': ('crates/nazo-state-server/src/lib.rs', ['lib'], SERVER_FEATURES),
        'nazo-state-server': ('crates/nazo-state-server/src/main.rs', ['bin'], SERVER_FEATURES)}
    require(isinstance(artifacts, list) and len(artifacts) == len(expected)
            and {a['target']['name'] for a in artifacts} == set(expected),
            'expected core library, service library and service executable artifacts')
    selected = {}
    for artifact in artifacts:
        target = artifact['target']
        name = target['name']
        relative, kind, features = expected[name]
        require(target['kind'] == kind and target['crate_types'] == kind and target['edition'] == '2024'
                and Path(target['src_path']) == Path(manifest['repo'])/relative,
                'unexpected target/source identity: '+name)
        require(artifact['profile'] == ARTIFACT_PROFILE, 'unexpected release artifact profile: '+name)
        require(sorted(artifact['features']) == features, 'full-service feature union differs: '+name)
        selected[name] = artifact
    require(selected['nazo-state-server'].get('executable') in selected['nazo-state-server']['filenames'],
            'missing full-service executable artifact')
    for field, target_name in (('core_rlib', 'nazo_state'), ('service_rlib', 'nazo_state_server')):
        record = manifest[field]
        require(sorted(record['features']) == sorted(selected[target_name]['features']),
                'rlib and Cargo feature receipts differ: '+field)
        require(Path(record['path']).name in {Path(name).name for name in selected[target_name]['filenames']},
                'rlib name differs from its Cargo artifact: '+field)
        verify_artifact(record, field)
    verify_artifact(manifest['server'], 'server')
    directory = Path(manifest['dependency_directory']) if manifest.get('dependency_directory') else None
    dependencies = manifest['frozen_dependencies']
    require(directory is not None and directory.is_absolute() and isinstance(dependencies, dict) and dependencies,
            'a nonempty frozen dependency receipt is required')
    for name, value in dependencies.items():
        require(PurePosixPath(name).name == name and name.endswith(('.rlib', '.so')) and hex_digest(value),
                'invalid dependency identity: '+name)
        require(digest(directory/name) == value, 'frozen dependency changed: '+name)
    for field in ('core_rlib', 'service_rlib'):
        record = manifest[field]
        require(Path(record['path']).parent == directory
                and dependencies.get(Path(record['path']).name) == record['sha256'],
                'rlib is not bound by the frozen dependency closure: '+field)
    optional = manifest.get('drivers', {})
    for name, record in optional.items():
        require(record.get('exit_code') == 0, 'optional unmeasured Native probe build failed: '+name)
        verify_artifact(record, name)
    optional_wire = manifest.get('wire_driver')
    if optional_wire is not None:
        require(optional_wire.get('exit_code') == 0 and optional_wire.get('source_unchanged') is True,
                'optional unmeasured wire probe build failed or source changed')
        verify_artifact(optional_wire, 'unmeasured session B wire probe')
    contract = dict(profile=PROFILE, rustc=rustc, checked_in_release_profile=release,
        build_arguments=BUILD_ARGUMENTS, release_environment=RELEASE_ENVIRONMENT,
        artifact_profile=ARTIFACT_PROFILE, core_features=CORE_FEATURES,
        server_features=SERVER_FEATURES, source_configuration_sha256=configuration)
    verification = dict(source=source_verification, frozen_dependency_count=len(dependencies),
        frozen_dependency_hashes=dependencies, optional_native_probe_hashes_verified=sorted(optional),
        optional_wire_probe_hash_verified=optional_wire['sha256'] if optional_wire else None,
        native_shards=dict(status='not_measured', reason='session B provides no compatible performance Native driver'))
    return contract, verification
