"""Identity-only adapter around frozen d497/d8df code; no product execution."""
import copy
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import re
import sys

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
REUSED = HERE.parent / 'pr158_typed_lifecycle'
CANDIDATE = {'sha': '3737fc35c8efe0d2ec1b2baa2989c8ba59e11959',
             'tree': 'ad1ba607171d26c909f746cb6d6ece449edf5fd8',
             'src_tree': '6f0fa0b871539d4f67d80412da77d8819231b437'}
KINDS = ('server', 'native-driver', 'commands-driver',
         'cache-embedded-oracle', 'cache-tcp-oracle')
PANELS = [('main-memory', 'main-native-tcp', 'memory', 22, 'main'),
          ('main-write', 'main-native-tcp', 'write', 19, 'main'),
          ('main-sync', 'main-native-tcp', 'sync', 19, 'main'),
          ('main-large', 'main-native-tcp', 'large', 4, 'main'),
          ('api', 'pr-commands-request', 'api', 6, 'api')]
WORKFLOWS = ('pr158-composition-build.yml', 'pr158-composition-measure.yml')


def require(value, reason):
    if not value:
        raise ValueError('HOLD: ' + reason)


def sha(path):
    value = hashlib.sha256()
    with Path(path).open('rb') as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b''):
            value.update(block)
    return value.hexdigest()


def read(path):
    path = Path(path)
    require(path.is_file() and path.stat().st_size <= 16 * 1024 * 1024,
            'missing or oversized metadata: ' + str(path))
    return json.loads(path.read_text())


def canonical(value):
    return hashlib.sha256(json.dumps(value, sort_keys=True, separators=(',', ':')).encode()).hexdigest()


def verify_reused():
    provenance = read(HERE / 'provenance.json')
    for name, identity in provenance['files'].items():
        path = REUSED / name
        require(path.is_file() and not path.is_symlink()
                and path.stat().st_size == identity['bytes'] and sha(path) == identity['sha256'],
                'frozen R2/d8df input changed: ' + name)
    return provenance


verify_reused()
_import_path = sys.path[:]
sys.path.insert(0, str(REUSED))
try:
    spec = importlib.util.spec_from_file_location('composition_frozen_r2', REUSED / 'study.py')
    r2 = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(r2)
finally:
    # The original R2 entry point also prepends its own directory. Restore the
    # complete caller path so a later import of this study cannot select R2.
    sys.path[:] = _import_path
framework, contracts, measurement = r2.framework, r2.contracts, r2.measurement
owner_signals = r2.owner_signals
# These are the only substituted data inputs to the unchanged cache-evidence
# verifier and independent-arm builder. No original gate function is replaced.
r2.SOURCES = {'candidate': {k: CANDIDATE[k] for k in ('sha', 'tree')}}
r2.KINDS = KINDS


def save(path, value):
    framework.write_json(Path(path), value)


def config():
    value = read(HERE / 'frozen-study.json')
    require(value['schema'] == 'pr158-composition-acceptance-config-v1'
            and value['candidate'] == CANDIDATE, 'composition source changed')
    require(value['panels'] == [list(row) for row in PANELS]
            and value['cases'] == 70 and value['maximum_windows'] == 1120
            and value['pairs_per_phase'] == 4, 'original panel inventory changed')
    require(value['phase_budget_seconds'] == 3600 and value['coordinator_budget_seconds'] == 18000
            and value['build_budget_seconds'] == 18000 and value['recovery_budget_seconds'] == 600,
            'frozen owner budgets changed')
    require(value['native_shards_policy'] == 'same-measurement-host-affinity-environment-equal-arms',
            'current host shard qualification changed')
    require(value['legacy']['main']['source_sha'] == contracts.MAIN
            and value['legacy']['api']['source_sha'] == contracts.API_BASE,
            'historical comparison source changed')
    require(value['legacy']['main']['run_id'] == value['legacy']['api']['run_id'] == 48827667082
            and value['legacy']['main']['artifact_id'] == 16550829399
            and value['legacy']['api']['artifact_id'] == 16552380400
            and value['legacy']['main']['archive_sha256'] ==
            'd9477f2337cad9da34e9f1e8c51391ade99924fcfb25aa9d99e203282f74c805'
            and value['legacy']['api']['archive_sha256'] ==
            'd7340eaf4c04524a77573085211d4146528dc8c8abe9cec0f85fdc7d6931df69',
            'original artifact locator changed')
    require(value['performance_accepted'] is False, 'controller cannot adopt performance')
    return value


def inputs():
    provenance = verify_reused()
    paths = sorted(p for p in HERE.rglob('*') if p.is_file())
    require(not any(p.is_symlink() or '__pycache__' in p.parts for p in paths), 'unexpected controller input')
    result = {p.relative_to(ROOT).as_posix(): {'bytes': p.stat().st_size, 'sha256': sha(p)} for p in paths}
    for name in WORKFLOWS:
        path = ROOT / '.github/workflows' / name
        require(path.is_file() and not path.is_symlink(), 'missing composition workflow')
        result[path.relative_to(ROOT).as_posix()] = {'bytes': path.stat().st_size, 'sha256': sha(path)}
    for name, identity in provenance['files'].items():
        result[(REUSED / name).relative_to(ROOT).as_posix()] = identity
    return result


def payload_file(root, reference):
    require(isinstance(reference, dict) and isinstance(reference.get('path'), str)
            and re.fullmatch('[0-9a-f]{64}', str(reference.get('sha256'))), 'missing actual payload reference')
    relative = Path(reference['path'])
    require(not relative.is_absolute() and '..' not in relative.parts, 'payload locator escaped its root')
    path = Path(root).resolve() / relative
    require(path.is_file() and path.resolve() == path and sha(path) == reference['sha256'],
            'payload bytes differ: ' + str(relative))
    return path


def mapped_binary(root, record):
    path = payload_file(root, {'path': record['retained_path'], 'sha256': record['sha256']})
    require(path.stat().st_size == record['bytes'], 'retained ELF size differs')
    with path.open('rb') as stream:
        header = stream.read(20)
    require(header[:6] == b'\x7fELF\x02\x01' and int.from_bytes(header[18:20], 'little') == 62,
            'only the actual Linux x86_64 ELF is eligible')
    # GitHub artifact transport does not preserve executable modes. Restore only
    # after verifying the entire original byte stream; no ELF is copied.
    path.chmod(path.stat().st_mode | 0o100)
    relocated = copy.deepcopy(record)
    relocated['path'] = str(path)
    return relocated, {'original_path': record['path'], 'retained_path': record['retained_path'],
                       'actual_path': str(path), 'sha256': record['sha256'], 'bytes': record['bytes']}


def artifact_metadata(path, pin):
    value = read(path)
    require(value['id'] == pin['artifact_id'] and value['workflow_run']['id'] == pin['run_id']
            and value.get('expired') is False, 'artifact API identity/expiry differs')
    expected = pin.get('archive_sha256')
    require(isinstance(expected, str) and re.fullmatch('[0-9a-f]{64}', expected)
            and value.get('digest') == 'sha256:' + expected, 'actual archive digest is still unknown or changed')
    return value


def snapshot(path):
    path = Path(path)
    value = path.stat()
    return {'path': str(path.resolve()), 'device': value.st_dev, 'inode': value.st_ino,
            'bytes': value.st_size, 'mtime_ns': value.st_mtime_ns, 'ctime_ns': value.st_ctime_ns}


def verify_snapshots(values):
    for value in values:
        require(snapshot(value['path']) == value, 'verified payload incarnation changed')


def source_gate(value):
    gate = value['source_ci']
    require(value['source_build_enabled'] is True and gate['passed'] is True
            and gate['head'] == CANDIDATE['sha'] and isinstance(gate['run_id'], int)
            and isinstance(gate['evidence'], str) and bool(gate['evidence']),
            'exact composition source CI has not been reviewed')


def review_gate(review):
    require(review['schema'] == 'pr158-composition-measure-review-v1'
            and review['decision'] == 'PASS_FOR_MEASUREMENT'
            and bool(review['reviewed_by']) and bool(review['reviewed_at']), 'committed root review is missing')
    require(review['controller_inputs_sha256'] == canonical(inputs()), 'review belongs to another controller')
    gate = review['source_correctness']
    require(gate['sha'] == CANDIDATE['sha'] and gate['tree'] == CANDIDATE['tree']
            and gate['passed'] is True and isinstance(gate['run_id'], int) and bool(gate['evidence']),
            'reviewed source correctness is missing')
    require(review['all_actual_sources_profiles_and_elf_bytes_reviewed'] is True
            and review['old_main_recovery_48_reviewed'] is True,
            'actual artifacts or inherited main recovery are not reviewed')
    for label, pin in [('candidate', review['candidate']), *review['legacy'].items()]:
        require(pin['actual_inputs_reviewed'] is True
                and type(pin['run_id']) is int and pin['run_id'] > 0
                and type(pin['artifact_id']) is int and pin['artifact_id'] > 0
                and re.fullmatch('[0-9a-f]{64}', str(pin['archive_sha256'])),
                'reviewed artifact identity is incomplete: ' + label)
    require(set(review['legacy']) == {'main', 'api'}
            and re.fullmatch('[0-9a-f]{64}', str(review['candidate']['receipt_sha256'])),
            'actual legacy inventory or current receipt is missing')
    for label in ('main', 'api'):
        for name in ('manifest', 'plan', *(['recovery'] if label == 'main' else [])):
            ref = review['legacy'][label][name]
            require(isinstance(ref.get('path'), str) and bool(ref['path'])
                    and not Path(ref['path']).is_absolute() and '..' not in Path(ref['path']).parts
                    and re.fullmatch('[0-9a-f]{64}', str(ref.get('sha256'))),
                    'actual legacy layout is still unknown: ' + label + '/' + name)
