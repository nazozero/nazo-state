"""Shared source/manifest checks for the explicitly versioned Lua experiment."""
import hashlib
import importlib.util
import json
from pathlib import Path

VERSION = 'pr158-lua-recovery-r1'
HERE = Path(__file__).resolve().parent
SOURCES = ('PLAN.md', 'frozen-originals.json', 'common.py', 'build.py', 'run.py',
           'summary.py', 'driver.rs', 'read.lua', 'write_read.lua', 'set_value.lua', 'compute.lua', 'library.lua',
           'panel.json', 'smoke.json')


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
    if (not manifest.get('complete') or manifest.get('version') != VERSION
            or manifest.get('builder_kind') != 'single-normal-cargo-recovery-r3'):
        raise ValueError('incomplete or incompatible Lua build manifest')
    if manifest['source_hashes'] != hashes():
        raise ValueError('Lua source changed since the executable was built')
    if set(manifest['binaries']) != {'server', 'wire-driver', 'commands-driver'}:
        raise ValueError('unexpected Lua binary roster')
    for name, binary in manifest['binaries'].items():
        if digest(binary['path']) != binary['sha256'] or Path(binary['path']).stat().st_size != binary['bytes']:
            raise ValueError('binary changed after build: ' + name)
    if digest(manifest['base_manifest_path']) != manifest['base_manifest_sha256']:
        raise ValueError('captured normal build manifest changed after linking')
    if digest(manifest['preclean_receipt_path']) != manifest['preclean_receipt_sha256']:
        raise ValueError('local dependency preclean receipt changed after linking')
    if manifest['normal_libraries'] != manifest['linked_artifact_identities_after']:
        raise ValueError('captured dependency closure changed during direct linking')
    if digest(manifest['controls_manifest_path']) != manifest['controls_manifest_sha256']:
        raise ValueError('control executable manifest changed after linking')
    return manifest
