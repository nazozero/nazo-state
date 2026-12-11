#!/usr/bin/env python3
"""Independent post-run source/byte/command audit of the frozen exact-ELF reuse.

No product, producer validator or study analyzer is imported or executed. The
original compiled gate is inherited only through its actual immutable receipt,
raw source bytes, command logs, old inventory and independently bound bodies.
"""
import argparse
from collections import Counter
from datetime import datetime, timezone
import hashlib
import json
from pathlib import Path, PurePosixPath
import re
import subprocess
import traceback

from demand_source import (InvalidEvidence, SOURCE_PAIR, STUDY_HEAD,
    PROTOCOL_SHA256, PROTOCOL_CANONICAL_SHA256, file_identity, native_blob, require)
from demand_compiled_gate import (ARCHIVE_BYTES, ARCHIVE_SHA256, ARTIFACT_ID,
    SOURCE_RUN, MANIFEST_SHA256, INVENTORY_SHA256, EXACTS, exact_stdout,
    original_command_order, verify_private)

NEW_HEAD = '2738c1de0b52c206a9b7ccc928464f9f62fbaa47'
NEW_TREE = 'b8cf4c4ac9c9ff987ac93c67d2a1a9d8b37b4518'
NEW_RUN = 48854468538
NEW_BRANCH = 'research/pr158-session-d-demand-reuse-20261211'
ARTIFACT_NAME = 'exact-native-lua-demand-reuse-lifecycle'
REPOSITORY = 'nazozero/nazo-state'
ROOT_NAME = 'demand-reuse-evidence'
OLD_PREFIX = 'demand-performance-evidence/'
OLD_MANIFEST = {'bytes': 1303949, 'sha256': MANIFEST_SHA256}
OLD_METADATA = {'bytes': 1049199, 'sha256': '369ba9f10c905879075685399d2aa24f2fb34c2819f29dd987871e9344673606'}
GATE_SOURCES = {
    'demand_compiled_gate.py': {'bytes': 44842, 'sha256': 'c13f29aefcfc2bc466418920256549716f875a3c01a6d09d85309f2a3bc89b1d'},
    'demand_source.py': {'bytes': 8353, 'sha256': 'a166258fb7283c781a5af1a55817992d0681a1e0df458e17810e7cc566a55523'},
}
RUST_SOURCES = {
    'lua_path_bench.rs', 'lua_path_bench/cache.rs', 'lua_path_bench/completion.rs',
    'lua_path_bench/demand.rs', 'lua_path_bench/demand/observe.rs',
    'lua_path_bench/demand/pulse.rs', 'lua_path_bench/evalsha.rs',
}
PROTOCOLS = ('demand_protocol.json', 'cache_protocol.json', 'evalsha_protocol.json', 'completion_protocol.json')
COPIED_FIELDS = ('source_proof', 'private_correctness_gate', 'private_correctness_audit',
    'rustc', 'cargo', 'candidate_diff_sha256', 'actual_artifact_signatures',
    'features_profiles_dependency_identity_equal', 'source_directory', 'target_directory',
    'environment', 'removed_environment_names')
STAGES = ('origin-download', 'origin-compiled-gate', 'demand-smoke-panel',
    'demand-smoke-analysis', 'demand-aa-panel', 'demand-aa-analysis',
    'demand-ab-panel', 'demand-ab-analysis')
CELL_FIELDS = ('cell', 'comparison', 'family', 'path', 'mode', 'workload', 'block',
    'rep', 'pair_index', 'order', 'role')
MAX_EXPANDED = 12 * 1024**3
MAX_MEMBERS = 100000
MAX_JSON = 128 * 1024**2
DOWNLOAD_LIMITS = {'maximum_expanded_bytes': MAX_EXPANDED, 'maximum_members': MAX_MEMBERS,
    'minimum_free_after_extract_bytes': 1024**3}
COMPLETED_CONCLUSIONS = ('success', 'failure', 'cancelled', 'timed_out', 'neutral',
    'skipped', 'action_required', 'stale', 'startup_failure')


def write(path, value):
    Path(path).write_text(json.dumps(value, indent=2, sort_keys=True) + '\n')


def identity_part(value):
    require(isinstance(value, dict) and type(value.get('bytes')) is int and value['bytes'] >= 0
        and isinstance(value.get('sha256'), str) and re.fullmatch('[0-9a-f]{64}', value['sha256']),
        'invalid raw byte identity')
    return {key: value[key] for key in ('bytes', 'sha256')}


def safe_relative(value):
    require(isinstance(value, str) and value and '\\' not in value and '\x00' not in value,
        'invalid evidence relative name')
    name = PurePosixPath(value)
    require(not name.is_absolute() and '..' not in name.parts and str(name) == value,
        'unsafe evidence relative name')
    return name


def strict_json(raw):
    def pairs(items):
        result = {}
        for key, value in items:
            require(key not in result, 'duplicate JSON key: ' + key)
            result[key] = value
        return result
    return json.loads(raw, object_pairs_hook=pairs,
        parse_constant=lambda value: (_ for _ in ()).throw(InvalidEvidence('nonfinite JSON: ' + value)))


def interval(value, start='start_ns', end='end_ns', outer=None):
    lo, hi = value.get(start), value.get(end)
    require(type(lo) is int and type(hi) is int and 0 <= lo <= hi, 'invalid same-host monotonic interval')
    if outer is not None:
        require(outer[0] <= lo <= hi <= outer[1], 'same-host interval escaped its actual parent command')
    if 'wall_ns' in value:
        require(type(value['wall_ns']) is int and value['wall_ns'] == hi - lo, 'wall interval differs from raw endpoints')
    return lo, hi


class Files:
    """Safe, bounded reads and one streaming hash cache of actual regular bytes."""
    def __init__(self, root):
        self.root = Path(root).resolve()
        self.cache = {}
        self.reads = 0

    def path(self, name):
        parts = safe_relative(name)
        path = self.root.joinpath(*parts.parts)
        require(path.is_file() and not path.is_symlink()
            and path.resolve().is_relative_to(self.root), 'missing/nonregular/escaping evidence: ' + name)
        cursor = path.parent
        while cursor != self.root:
            require(not cursor.is_symlink(), 'symlink parent in evidence: ' + name)
            cursor = cursor.parent
        return path

    def exists(self, name):
        safe_relative(name)
        return (self.root / name).is_file()

    def identity(self, name):
        path = self.path(name)
        info = path.stat()
        signature = (info.st_dev, info.st_ino, info.st_size, info.st_mtime_ns, info.st_ctime_ns)
        if name not in self.cache or self.cache[name][0] != signature:
            self.cache[name] = signature, file_identity(path)
        return self.cache[name][1].copy()

    def raw(self, name, maximum=MAX_JSON):
        path = self.path(name)
        require(path.stat().st_size <= maximum, 'single evidence input exceeds declared read bound: ' + name)
        raw = path.read_bytes()
        self.reads += 1
        require({'bytes': len(raw), 'sha256': hashlib.sha256(raw).hexdigest()} == self.identity(name),
            'evidence changed during bounded read: ' + name)
        return raw

    def obj(self, name):
        value = strict_json(self.raw(name))
        require(isinstance(value, dict), 'expected JSON object: ' + name)
        return value

    def ref(self, value, expected=None):
        require(isinstance(value, dict) and isinstance(value.get('path'), str), 'raw reference missing path')
        if expected is not None:
            require(value['path'] == expected, 'reference is not the expected actual raw file')
        result = self.identity(value['path'])
        require(result == identity_part(value), 'raw reference byte binding differs: ' + value['path'])
        return result

    def names(self):
        result = set()
        for path in self.root.rglob('*'):
            require(not path.is_symlink(), 'symlink in actual evidence inventory')
            if path.is_file():
                result.add(path.relative_to(self.root).as_posix())
            else:
                require(path.is_dir(), 'nonregular actual evidence inventory')
        return result


def lines(files, name):
    """Line streaming; raw arrival/histogram tables are never retained by this audit."""
    with files.path(name).open('rb') as stream:
        for raw in stream:
            require(len(raw) <= MAX_JSON, 'single JSONL record exceeds declared bound')
            if raw.strip():
                row = strict_json(raw)
                require(isinstance(row, dict), 'JSONL member is not an object')
                yield row


def download_proof(evidence, provenance_path):
    download = Files(Path(provenance_path).resolve().parent)
    record = download.obj(Path(provenance_path).name)
    require(record.get('schema') == 'pr158.independent-evidence-download.v1'
        and record.get('status') == 'verified' and record.get('repository') == REPOSITORY,
        'new full archive download has not been independently verified')
    wanted = {'run_id': NEW_RUN, 'head_sha': NEW_HEAD, 'head_branch': NEW_BRANCH,
        'artifact_name': ARTIFACT_NAME}
    require(all(record.get(key) == value for key, value in wanted.items()), 'new workflow/artifact source differs')
    require(type(record.get('artifact_id')) is int and record['artifact_id'] > 0
        and record.get('source_conclusion') in COMPLETED_CONCLUSIONS,
        'actual new artifact or completed workflow conclusion is absent')
    download.ref(record.get('source_case'), 'source-case.json')
    case = download.obj('source-case.json')
    require(case.get('schema') == 'pr158.demand-reuse-audit-source-case.v1'
        and case.get('download_limits') == DOWNLOAD_LIMITS
        and case.get('frozen') is True and all(case.get(key) == record.get(key) for key in
        ('repository', 'run_id', 'head_sha', 'head_branch', 'artifact_id', 'artifact_name',
         'archive_bytes', 'archive_sha256', 'source_conclusion', 'run_attempt')),
        'actual download differs from the pre-frozen original source case')
    require(type(record.get('run_attempt')) is int and record['run_attempt'] > 0, 'actual workflow run attempt missing')
    archive = {'bytes': record.get('archive_bytes'), 'sha256': record.get('archive_sha256')}
    identity_part(archive)
    require(0 < archive['bytes'] <= MAX_EXPANDED, 'new ZIP exceeds declared bound')
    run, artifact = download.obj('source-run.json'), download.obj('source-artifact.json')
    for name in ('source-run.json', 'source-artifact.json'):
        require(download.identity(name)['sha256'] == record.get(name + '_sha256'), 'raw API metadata hash differs')
    require(run.get('id') == NEW_RUN and run.get('head_sha') == NEW_HEAD and run.get('head_branch') == NEW_BRANCH
        and run.get('status') == 'completed' and run.get('conclusion') == record['source_conclusion']
        and run.get('run_attempt') == record.get('run_attempt')
        and run.get('repository', {}).get('full_name') == REPOSITORY, 'raw workflow metadata differs')
    require(artifact.get('id') == record['artifact_id'] and artifact.get('name') == ARTIFACT_NAME
        and artifact.get('size_in_bytes') == archive['bytes'] and artifact.get('digest') == 'sha256:' + archive['sha256']
        and artifact.get('expired') is False and artifact.get('workflow_run', {}).get('id') == NEW_RUN
        and artifact.get('workflow_run', {}).get('head_sha') == NEW_HEAD, 'raw artifact metadata differs')
    require(all(record.get(key) is True for key in ('member_index_complete',
        'archive_whole_sha256_verified', 'all_regular_members_sha256'))
        and record.get('extraction_limits') == DOWNLOAD_LIMITS, 'download did not finish full bounded byte proof')
    member_index = record.get('member_index')
    download.ref(member_index, 'archive-members.jsonl')
    unpacked = Files(download.root / 'unpacked')
    require(evidence.root == unpacked.root / ROOT_NAME, 'evidence does not belong to the verified extraction')
    members, total = {}, 0
    for row in lines(download, 'archive-members.jsonl'):
        name = row.get('path'); safe_relative(name)
        require(name not in members, 'duplicate full archive member index')
        require(name.startswith((ROOT_NAME + '/', 'demand-reuse-preflight/')), 'unexpected new archive root')
        item = identity_part(row)
        require(unpacked.identity(name) == item, 'actual extracted member differs from complete ZIP member hash: ' + name)
        members[name] = item; total += item['bytes']
        require(len(members) <= MAX_MEMBERS and total <= MAX_EXPANDED, 'actual evidence exceeds declared capacity')
    require(set(members) == unpacked.names(), 'complete archive member index differs from actual extracted files')
    require(record.get('expanded_bytes') == total and record.get('archive_regular_members') == len(members)
        and type(record.get('archive_directory_members')) is int
        and record['archive_directory_members'] >= 0
        and record.get('archive_members') == len(members) + record['archive_directory_members']
        and record['archive_members'] <= MAX_MEMBERS, 'new archive inventory counts differ')
    # Seed the root cache only after actual extracted bytes have been hashed above.
    for name, entry in unpacked.cache.items():
        if name.startswith(ROOT_NAME + '/'):
            evidence.cache[name[len(ROOT_NAME) + 1:]] = entry
    return {'provenance': download.identity(Path(provenance_path).name), 'archive': archive,
        'source_case': identity_part(record['source_case']),
        'artifact_id': record['artifact_id'], 'source_conclusion': record['source_conclusion'],
        'run_attempt': record['run_attempt'], 'member_index': identity_part(member_index),
        'regular_members_rehashed': len(members), 'expanded_bytes_rehashed': total,
        'whole_ZIP_rehashed_by_download_tool': True, 'whole_ZIP_rehashed_again_by_this_reader': False,
        'fetcher_sha256': record.get('fetcher_sha256'), 'audit_run': record.get('audit_run')}


def inventory_proof(files, complete):
    names = files.names()
    if 'evidence-sha256.jsonl' not in names:
        require(not complete, 'complete study lacks its original inventory')
        return {'available': False, 'scope': 'partial study did not finish the producer inventory'}
    entries = {}
    for row in lines(files, 'evidence-sha256.jsonl'):
        name = row.get('path'); safe_relative(name)
        require(name != 'evidence-sha256.jsonl' and name not in entries, 'duplicate or recursive study inventory')
        require(files.identity(name) == identity_part(row), 'study inventory differs from actual bytes: ' + name)
        entries[name] = identity_part(row)
    if complete:
        require(set(entries) == names - {'evidence-sha256.jsonl'}, 'complete study inventory is incomplete')
    return {'available': True, 'inventory': files.identity('evidence-sha256.jsonl'),
        'members_verified': len(entries), 'covers_all_retained_files': set(entries) == names - {'evidence-sha256.jsonl'}}


def native_tree(repository, commit, tree):
    actual = subprocess.check_output(['git', '-C', str(repository), 'rev-parse', commit + '^{tree}'], text=True).strip()
    require(actual == tree, 'fixed native tree differs: ' + commit)


def source_proof(files, repository, manifest, complete):
    native_tree(repository, NEW_HEAD, NEW_TREE)
    for commit, tree in SOURCE_PAIR.values():
        native_tree(repository, commit, tree)
    listed = subprocess.check_output(['git', '-C', str(repository), 'ls-tree', '-r', '--name-only', NEW_HEAD,
        '--', 'tools/redis_compat'], text=True).splitlines()
    expected = {}
    for path in listed:
        name = path.removeprefix('tools/redis_compat/')
        if '/' not in name and name.endswith('.py'):
            expected[name] = (NEW_HEAD, path)
    for name in PROTOCOLS:
        expected[name] = (NEW_HEAD, 'tools/redis_compat/' + name)
    for name in GATE_SOURCES:
        expected[name] = (NEW_HEAD, 'tools/redis_compat/independent_evidence_audit/' + name)
    for name in RUST_SOURCES:
        expected[name] = (STUDY_HEAD, 'crates/nazo-state-server/examples/' + name)
    actual = {name[len('common/'):] for name in files.names() if name.startswith('common/')}
    require(actual <= set(expected), 'unrecognized current common source input')
    if complete or manifest.get('artifact_reuse'):
        require(actual == set(expected), 'frozen current Python/protocol/seven original Rust source set differs')
    checked = {}
    for name in sorted(actual):
        commit, path = expected[name]
        raw = native_blob(repository, commit, path)
        item = {'bytes': len(raw), 'sha256': hashlib.sha256(raw).hexdigest()}
        require(files.identity('common/' + name) == item, 'retained common source differs from native Git: ' + name)
        if name in GATE_SOURCES:
            require(item == GATE_SOURCES[name], 'actual compiled gate source is not frozen c13/a166')
        checked[name] = {'commit': commit, 'git_path': path, **item}
    if manifest.get('common_files') is not None:
        require(manifest['common_files'] == {name: item['sha256'] for name, item in checked.items()},
            'manifest common source hashes differ from actual retained/native bytes')
    return checked


def top_commands(files, manifest, complete):
    bounds = interval(manifest, 'started_ns', 'finished_ns')
    require(manifest.get('no_retry') is True, 'new study changed the no-retry contract')
    commands = manifest.get('commands', [])
    require(isinstance(commands, list) and len(commands) <= len(STAGES), 'unexpected new execution command count')
    require([item.get('name') for item in commands] == list(STAGES[:len(commands)]),
        'new commands are not one prefix of download/gate/SMOKE/AA/AB')
    prior = bounds[0]; result = {}
    for index, item in enumerate(commands):
        name = item['name']
        require(isinstance(item.get('command'), list) and all(isinstance(x, str) for x in item['command']),
            'actual new argv is not a list of strings')
        current = interval(item, 'started_ns', 'finished_ns', bounds)
        require(current[0] >= prior, 'new host commands overlap or run out of order')
        prior = current[1]
        successful = item.get('exit_code') == 0 and not item.get('timed_out') and 'error' not in item
        if complete or index < len(commands) - 1:
            require(successful, 'required earlier new command failed')
        for stream in ('stdout', 'stderr'):
            ref = item.get(stream)
            if ref is None:
                require(not successful and not complete, 'completed command omitted raw output')
                continue
            require(PurePosixPath(ref['path']).name == name + '.' + stream, 'new command raw basename differs')
            require(files.identity(name + '.' + stream) == identity_part(ref), 'new command raw bytes differ')
        result[name] = item
    return result


def command_success(item):
    return item.get('exit_code') == 0 and not item.get('timed_out') and 'error' not in item


def flags(argv):
    require(isinstance(argv, list) and len(argv) % 2 == 0 and all(isinstance(x, str) for x in argv),
        'actual CLI options are not exact string pairs')
    result = {}
    for key, value in zip(argv[::2], argv[1::2]):
        require(key.startswith('--') and key not in result, 'duplicate/non-option CLI pair')
        result[key] = value
    return result


def compiled_scope(gate):
    require(gate.get('schema') == 'pr158.independent-demand-compiled-input-gate.v1'
        and gate.get('status') == 'verified-compiled-inputs' and gate.get('findings') == [], 'same-job compiled input gate failed')
    for key, expected in {'source_run': SOURCE_RUN, 'source_head': STUDY_HEAD, 'source_artifact_id': ARTIFACT_ID,
            'source_conclusion': 'failure', 'accepted_measurement_cells': 0, 'candidate_AB_executed': False,
            'product_executed_by_gate': False, 'private_tests_reexecuted': False, 'public_tests_reexecuted': False,
            'actual_ELF_bodies_verified': 4, 'actual_runtime_rlib_bodies_verified': 10, 'actual_public_exacts_verified': 4}.items():
        require(type(gate.get(key)) is type(expected) and gate[key] == expected, 'same-job gate scope differs: ' + key)
    require(gate.get('archive') == {'bytes': ARCHIVE_BYTES, 'sha256': ARCHIVE_SHA256,
            'independently_rehashed_by_this_gate': True} and gate.get('tool_sources') == GATE_SOURCES,
        'same-job compiled gate original ZIP/tool byte proof differs')


def unchanged_build(original, current):
    require({key: value for key, value in current.items() if key != 'executables'}
        == {key: value for key, value in original.items() if key != 'executables'},
        'reuse changed original compile/features/profile identity')


def origin_proof(files, manifest, commands, protocol):
    reuse = manifest.get('artifact_reuse')
    require(isinstance(reuse, dict) and reuse.get('schema') == 'pr158.lua-demand-artifact-reuse.v1', 'reuse envelope absent')
    old = files.obj('origin/manifest.json')
    oldmeta = files.obj('origin/demand-aa/metadata.json')
    require(files.identity('origin/manifest.json') == OLD_MANIFEST
        and files.identity('origin/demand-aa/metadata.json') == OLD_METADATA, 'original raw manifest/metadata anchor differs')
    require(old.get('status') == 'partial' and 'artifact_reuse' not in old and old.get('protocol') == protocol,
        'original failed study was rewritten as success or recursively reused')
    original_order = original_command_order(old['commands'], old['started_ns'], old['finished_ns'])
    require(oldmeta['started_ns'] >= old['started_ns'] and oldmeta['started_ns'] <= old['finished_ns'],
        'old metadata does not belong to the original clock domain')
    anchor = reuse['origin']
    for key, value in {'study_commit': STUDY_HEAD, 'run_id': SOURCE_RUN, 'artifact_id': ARTIFACT_ID,
            'archive_sha256': ARCHIVE_SHA256}.items():
        require(anchor.get(key) == value, 'reuse original identity differs: ' + key)
    for key, name in (('manifest', 'origin/manifest.json'), ('metadata', 'origin/demand-aa/metadata.json'),
            ('source_audit', 'origin/source-audit.json'), ('compiled_identities', 'origin/compiled-identities.json')):
        files.ref(anchor[key], name)
    gate = files.obj('origin/source-audit.json')
    require(files.identity('origin/source-audit.json') == files.identity('origin/receipt.json'), 'raw actual gate receipt copy differs')
    compiled_scope(gate)
    require(gate.get('original_manifest') == OLD_MANIFEST
        and files.identity('origin/evidence-sha256.jsonl')['sha256'] == INVENTORY_SHA256
        and gate.get('original_inventory') == files.identity('origin/evidence-sha256.jsonl'), 'original inventory anchors differ')
    require(gate.get('protocol') == {'bytes': 14342, 'sha256': PROTOCOL_SHA256,
        'canonical_sha256': PROTOCOL_CANONICAL_SHA256}, 'compiled gate protocol differs')
    require(gate.get('original_commands') == old['commands'], 'compiled gate rewrote original commands')
    require(files.identity('origin/compiled-identities.json') == gate.get('compiled_identities'), 'compiled identities raw bytes differ')
    require(files.identity('origin/sources.json') == gate.get('source_results'), 'compiled source proof raw bytes differ')
    compiled = files.obj('origin/compiled-identities.json')
    require(set(compiled) == {'parent', 'candidate'}, 'compiled body role inventory differs')
    inherited_rlibs, actual_elfs, public = {}, {}, []
    for role, value in compiled.items():
        commit, tree = SOURCE_PAIR[role]
        require(value.get('commit') == commit and value.get('tree') == tree, 'compiled role Git identity differs')
        require(set(value.get('executables', {})) == {'server', 'driver'}
            and len(value.get('runtime_bodies', {})) == 5 and len(value.get('public_exacts', [])) == 2,
            'compiled role inventory differs')
        role_raw = files.identity('origin/compiled-' + role + '.json')
        require(role_raw == gate['role_results'][role], 'same-job role audit raw bytes differ')
        original_build = old['builds'][role]
        actual_build = manifest['builds'][role]
        require(files.obj(role + '/identity.json') == actual_build, 'actual relocated build identity file differs')
        unchanged_build(original_build, actual_build)
        actual_elfs[role], inherited_rlibs[role] = {}, {}
        for kind, item in value['executables'].items():
            require(item.get('member') == OLD_PREFIX + role + '/' + kind and item.get('kind') == 'elf'
                and item.get('magic_checked') is True and item.get('body_rehashed') is True, 'same-job ELF proof differs')
            expected = identity_part(item)
            require(files.identity(role + '/' + kind) == expected == identity_part(actual_build['executables'][kind])
                == identity_part(original_build['executables'][kind]), 'new actual ELF differs from the old body or build identity')
            with files.path(role + '/' + kind).open('rb') as stream:
                require(stream.read(4) == b'\x7fELF', 'new actual measured body is not ELF')
            mapping = reuse['executables'][role][kind]
            require(mapping == {'origin_path': original_build['executables'][kind]['path'],
                'new_path': actual_build['executables'][kind]['path'], **expected}, 'ELF path relocation record differs')
            require(PurePosixPath(mapping['new_path']).parts[-3:] == (ROOT_NAME, role, kind), 'new ELF path is outside frozen output')
            actual_elfs[role][kind] = {'path': role + '/' + kind, **expected, 'magic_checked': True, 'body_rehashed': True}
        for package, item in value['runtime_bodies'].items():
            require(item.get('member') == OLD_PREFIX + role + '/runtime-libraries/' + package + '.rlib'
                and item.get('kind') == 'rlib' and item.get('magic_checked') is True and item.get('body_rehashed') is True,
                'original runtime body proof differs')
            require(not files.exists('origin/' + item['member'].removeprefix(OLD_PREFIX)),
                'unexpected duplicated original rlib body; scope must be reviewed')
            inherited_rlibs[role][package] = {**identity_part(item), 'original_member': item['member'],
                'scope': 'same-job c13 gate rehashed original ZIP; body is absent from the new artifact'}
        for item in value['public_exacts']:
            target = item.get('target'); require(target in EXACTS, 'unexpected original public target')
            parsed = exact_stdout(files.raw('origin/' + role + '/public-' + target + '.stdout'), EXACTS[target],
                files.raw('origin/' + role + '/public-' + target + '-list.stdout'))
            require(all(item.get(key) == parsed[key] for key in ('exact', 'passed', 'failed', 'stdout_sha256', 'listing_sha256'))
                and item.get('test_ELF_body_available') is False, 'original public exact raw output proof differs')
            public.append({'role': role, 'target': target, **parsed, 'test_ELF_body_available': False})
    require(len(public) == 4 and len({(item['role'], item['target']) for item in public}) == 4,
        'original public four-exact inventory aliases a target')
    entries = {}
    body_proofs = {item['member'].removeprefix(OLD_PREFIX): item for value in compiled.values()
        for group in ('executables', 'runtime_bodies') for item in value[group].values()}
    for row in lines(files, 'origin/evidence-sha256.jsonl'):
        name = row.get('path'); safe_relative(name)
        require(name not in entries, 'duplicate pinned original inventory member')
        expected = identity_part(row); entries[name] = expected
        if name in body_proofs:
            require(identity_part(body_proofs[name]) == expected, 'same-job body proof differs from pinned original inventory')
        else:
            require(files.identity('origin/' + name) == expected, 'retained original small bytes changed: ' + name)
    require(set(body_proofs) <= set(entries) and len(entries) == gate.get('original_members_verified'),
        'original inventory and same-job gate coverage differ')
    for key in COPIED_FIELDS:
        require(manifest.get(key) == old.get(key), 'old compilation/provenance field was rewritten: ' + key)
    for name in ('private-correctness-receipt.json', 'private-independent-audit.json', 'candidate.diff'):
        require(files.identity(name) == files.identity('origin/' + name), 'original correctness/prod diff raw copy differs')
    private = verify_private(files, protocol)
    require(set(manifest['builds']) == {'parent', 'candidate'}, 'new build role inventory differs')
    require(old['builds']['parent']['common_driver_sources'] == old['builds']['candidate']['common_driver_sources']
        and set(old['builds']['parent']['common_driver_sources']) == RUST_SOURCES, 'original seven Rust identities differ')
    for name, expected in old['builds']['parent']['common_driver_sources'].items():
        require(files.identity('common/' + name)['sha256'] == expected, 'new Rust source is not the original compiled input')
    # New-host gate proof: never compare any old build monotonic value to these intervals.
    require('origin-compiled-gate' in commands and command_success(commands['origin-compiled-gate']), 'same-job compiled gate command did not succeed')
    call = commands['origin-compiled-gate']; argv = call['command']
    require(len(argv) == 8 and PurePosixPath(argv[1]).name == 'demand_compiled_gate.py', 'actual gate argv shape differs')
    options = flags(argv[2:]); require(set(options) == {'--archive', '--repository', '--output'}, 'actual gate option inventory differs')
    output_root = str(PurePosixPath(options['--output']).parent)
    work = call['cwd']; python = argv[0]
    require(PurePosixPath(output_root).name == ROOT_NAME and PurePosixPath(output_root).is_absolute()
        and PurePosixPath(work).is_absolute() and PurePosixPath(work).name == 'pr158-lua-demand-reuse', 'new output/work root differs')
    require(argv == [python, output_root + '/common/demand_compiled_gate.py', '--archive', work + '/download/source.zip',
        '--repository', options['--repository'], '--output', output_root + '/origin'], 'actual gate read different original inputs/output')
    require(commands['origin-download']['command'] == [python, output_root + '/common/lua_demand_fetch_origin.py',
        '--output', work + '/download'] and command_success(commands['origin-download']), 'origin was not downloaded exactly once before gate')
    for item in commands.values():
        require(item['cwd'] == work and item['command'][0] == python, 'new coordinator host cwd/Python identity differs')
        for stream in ('stdout', 'stderr'):
            if stream in item:
                require(item[stream]['path'] == output_root + '/' + item['name'] + '.' + stream,
                    'new coordinator output reference points outside actual evidence root')
    for role in ('parent', 'candidate'):
        for kind in ('driver', 'server'):
            require(manifest['builds'][role]['executables'][kind]['path'] == output_root + '/' + role + '/' + kind,
                'relocated actual ELF command path differs')
    stdout = strict_json(files.raw('origin-compiled-gate.stdout'))
    require(isinstance(stdout, dict) and all(stdout.get(key) == gate.get(key) for key in (
        'status', 'source_run', 'source_conclusion', 'accepted_measurement_cells',
        'actual_ELF_bodies_verified', 'actual_runtime_rlib_bodies_verified', 'actual_public_exacts_verified', 'findings')),
        'actual compiled gate stdout differs from its same-job receipt')
    verified_ns = reuse.get('verified_ns')
    require(type(verified_ns) is int and call['finished_ns'] <= verified_ns <= manifest['finished_ns'],
        'new reuse verification is not after actual gate completion')
    origin_download = files.obj('origin-download/provenance.json')
    require(origin_download.get('status') == 'verified' and origin_download.get('head_sha') == STUDY_HEAD
        and origin_download.get('run_id') == SOURCE_RUN and origin_download.get('artifact_id') == ARTIFACT_ID
        and origin_download.get('archive_sha256') == ARCHIVE_SHA256
        and origin_download.get('archive_bytes') == ARCHIVE_BYTES
        and origin_download.get('source_conclusion') == 'failure', 'actual one-download original provenance differs')
    for name in ('source-run.json', 'source-artifact.json'):
        require(files.identity('origin-download/' + name)['sha256'] == origin_download.get(name + '_sha256'),
            'original download raw API metadata differs')
    retention = reuse.get('retention', {})
    require(retention == {'small_files': 293, 'small_bytes': 8316863, 'compiled_bodies_duplicated_in_origin': 0},
        'original complete small provenance retention count differs')
    return {'origin_source_audit': files.identity('origin/source-audit.json'),
        'compiled_identities': files.identity('origin/compiled-identities.json'),
        'old_manifest': OLD_MANIFEST, 'old_metadata': OLD_METADATA, 'old_inventory': files.identity('origin/evidence-sha256.jsonl'),
        'source_conclusion': 'failure', 'original_accepted_measurement_cells': 0,
        'four_actual_new_ELF_bodies': actual_elfs, 'ten_original_runtime_bodies_inherited': inherited_rlibs,
        'four_original_public_exacts_reparsed': public, 'private_chain': private,
        'original_clock_domain': original_order, 'original_small_inventory_members_verified': len(entries) - 14,
        'new_output_root': output_root, 'new_work_root': work, 'new_python': python,
        'reuse_verified_ns': verified_ns, 'actual_gate_command': call}


def panel_invocation(name, manifest, origin):
    comparison = name.removeprefix('demand-').removesuffix('-panel').upper()
    root, work, python = origin['new_output_root'], origin['new_work_root'], origin['new_python']
    peer = 'parent' if comparison == 'AA' else 'candidate'
    return [python, root + '/common/lua_demand_panel.py', '--protocol', root + '/common/demand_protocol.json',
        '--output', root + '/demand-' + comparison.lower(), '--data-root', work + '/data-' + comparison.lower(),
        '--parent-identity', root + '/parent/identity.json', '--peer-identity', root + '/' + peer + '/identity.json',
        '--server-cpus', manifest['server_cpus'], '--driver-cpus', manifest['driver_cpus'],
        '--comparison', comparison, '--global-deadline-ns', str(manifest['global_deadline_ns'])]


def analysis_invocation(comparison, origin):
    root, python = origin['new_output_root'], origin['new_python']
    script = 'lua_demand_smoke.py' if comparison == 'SMOKE' else 'lua_demand_analyze.py'
    command = [python, root + '/common/' + script, '--protocol', root + '/common/demand_protocol.json']
    if comparison == 'AB':
        command += ['--input', root + '/demand-aa']
    output = root + ('/demand-comparison.json' if comparison == 'AB'
        else '/demand-' + comparison.lower() + '-analysis.json')
    return command + ['--input', root + '/demand-' + comparison.lower(), '--output', output]


def actual_driver_command(row, artifacts, manifest, origin, server=None, recovery=False, terminal=None):
    cpus = manifest['server_cpus'] if row['path'] == 'embedded' else manifest['driver_cpus']
    command = ['taskset', '-c', cpus, artifacts['driver']['path'], '--path', row['path'], '--mode', row['mode']]
    if recovery:
        require(row['path'] == 'tcp' and row['mode'] in ('write', 'sync') and server is not None,
            'invalid actual durable recovery driver request')
        return command + ['--workload', 'demand_reopen', '--addr', '127.0.0.1:' + str(server['port']),
            '--pid', str(server['pid']), '--demand-reopen-case', row['workload'],
            '--demand-expected-counter', str(terminal['counter'])]
    settings = manifest['protocol']['settings']
    command += ['--workload', row['workload'], '--seconds', str(settings['seconds']),
        '--min-samples', str(settings['min_commands']), '--warmup-samples', str(settings['warmup']), '--shards', '4',
        '--data-root', origin['new_work_root'] + '/data-' + row['comparison'].lower() + f"/cell-{row['cell']:04d}",
        '--label', row['role']]
    if row['path'] == 'tcp':
        require(server is not None, 'TCP driver lacks its actual owner server')
        command += ['--addr', '127.0.0.1:' + str(server['port']), '--pid', str(server['pid'])]
    return command


def server_proof(files, folder, record, row, artifacts, manifest, origin, bounds, complete, reopening=False):
    if not files.exists(folder + '/server.json'):
        require(not complete, 'completed TCP cell omitted actual server journal')
        return {'available': False, 'scope': 'partial before server journal completion'}
    actual = files.obj(folder + '/server.json')
    require(actual == record, 'row server state differs from actual server.json')
    command = ['taskset', '-c', manifest['server_cpus'], artifacts['server']['path'], '127.0.0.1:0', '32']
    if row['mode'] != 'memory':
        command += [origin['new_work_root'] + '/data-' + row['comparison'].lower() + f"/cell-{row['cell']:04d}", row['mode']]
    require(actual.get('command') == command and actual.get('mode') == row['mode'], 'actual server command/ELF/data identity differs')
    require(actual.get('readiness_public_commands') == 0 and actual.get('readiness') == 'stdout-listener-line',
        'actual readiness consumed an unaccounted public command')
    if complete:
        require(actual.get('normal_shutdown') is True and actual.get('status') == 'closed'
            and actual.get('exit_code') == 0 and actual.get('exit_before_shutdown') is None
            and actual.get('shutdown_eof') is True and actual.get('shutdown_reply_hex') == ''
            and 'shutdown_error' not in actual and 'error' not in actual and not actual.get('forced_kill'),
            'TCP owner failed normal shutdown/EOF/exit')
        require(actual.get('shutdown_request_hex') == b'*2\r\n$8\r\nSHUTDOWN\r\n$3\r\nNOW\r\n'.hex(),
            'actual server shutdown request differs')
        names = ('before_spawn_ns', 'after_spawn_ns', 'ready_ns', 'before_shutdown_ns', 'closed_ns')
        times = [actual.get(name) for name in names]
        require(all(type(x) is int for x in times) and bounds[0] <= times[0]
            and times == sorted(times) and times[-1] <= bounds[1], 'server lifecycle lies outside actual cell command domain')
        require(actual.get('spawn_to_stdout_ready_ns') == times[2] - times[0]
            and actual.get('shutdown_ns') == times[4] - times[3], 'actual server lifecycle intervals differ')
        require(type(actual.get('pid')) is int and actual['pid'] > 0
            and type(actual.get('port')) is int and 0 < actual['port'] <= 65535, 'actual owner endpoint/PID absent')
        cold = row['family'] == 'cold' and not reopening
        require(actual.get('ready_memory_observation') == ('deferred_until_business_ack' if cold else 'after_stdout_ready'),
            'ready memory observation changed the cold lifecycle boundary')
        if cold:
            require(actual.get('smaps_after_ready') is None and actual.get('status_after_ready') is None,
                'cold path sampled ready memory before business ACK')
        stdout = files.raw(folder + '/server.stdout')
        first_line = stdout.splitlines()[0] if stdout.splitlines() else b''
        listener = re.search(rb':([0-9]+)\s*$', first_line)
        require(listener is not None and listener.group(1).decode() == str(actual['port']),
            'actual listener stdout differs from owner port')
    return {'available': True, 'record': files.identity(folder + '/server.json'),
        'stdout': files.identity(folder + '/server.stdout') if files.exists(folder + '/server.stdout') else None,
        'stderr': files.identity(folder + '/server.stderr') if files.exists(folder + '/server.stderr') else None,
        'normal_shutdown': actual.get('normal_shutdown') is True, 'pid': actual.get('pid')}


def report_proof(files, folder, reference, expected_command, row, cell_bounds, server, complete, recovery=False):
    command_path, stdout_path = folder + '/command.json', folder + '/driver.stdout'
    if not files.exists(command_path):
        require(not complete, 'completed cell omitted its actual driver command')
        if reference is not None:
            files.ref(reference, stdout_path)
        return None, {'available': False, 'scope': 'partial before driver command receipt completion'}
    call = files.obj(command_path)
    require(call.get('command') == expected_command, 'actual driver command/ELF/flags differ from frozen row')
    bounds = interval(call, 'started_ns', 'finished_ns', cell_bounds)
    if complete:
        require(command_success(call), 'completed driver command failed or timed out')
    streams = {}
    for label in ('driver.stdout', 'driver.stderr'):
        name = folder + '/' + label
        if label not in call:
            require(not complete and not files.exists(name), 'actual driver stream lost its command hash')
            continue
        streams[label] = files.identity(name)
        require(streams[label] == identity_part(call[label]), 'actual driver stream bytes differ from command receipt')
    if reference is None:
        require(not complete and not files.exists(stdout_path), 'actual driver output missing its row raw ref')
        return None, {'available': True, 'command': files.identity(command_path), 'streams': streams}
    # Row references are relative to the panel; normalized callers supply root-relative refs.
    files.ref(reference, stdout_path)
    try:
        report = files.obj(stdout_path)
    except (InvalidEvidence, json.JSONDecodeError, UnicodeDecodeError):
        require(not complete, 'completed driver output is not one actual JSON object')
        return None, {'available': True, 'command': files.identity(command_path), 'streams': streams,
            'scope': 'partial raw stdout retained; not a completed JSON report'}
    if complete:
        require(report.get('schema') == ('pr158.lua-demand-reopen.v1' if recovery else 'pr158.lua-demand-bench.v1')
            and report.get('status') == 'ok' and report.get('all_replies_verified') is True
            and report.get('protocol') == 'RESP2' and report.get('clock') == 'CLOCK_MONOTONIC',
            'actual complete driver header/reply-verification differs')
        require(all(report.get(key) == row[key] for key in ('path', 'mode', 'workload')),
            'actual driver report belongs to a different case')
        if not recovery:
            require(report.get('family') == row['family'], 'actual driver family differs')
        else:
            require(report.get('verified') is True, 'actual recovery report did not verify persisted state')
        interval(report['lifecycle'], outer=bounds)
        pids = report.get('pids', {})
        require(type(pids.get('driver')) is int and pids['driver'] > 0
            and pids.get('server') == (server['pid'] if server else None), 'driver/actual owned server PID binding differs')
        require(server is None or pids['driver'] != server['pid'], 'TCP process identities alias')
        if server is not None:
            require(server['ready_ns'] <= bounds[0] <= bounds[1] <= server['before_shutdown_ns'],
                'actual driver is not bounded by its owned ready server and shutdown')
    return report, {'available': True, 'command': files.identity(command_path), 'streams': streams,
        'completed_command': command_success(call), 'report_status': report.get('status')}


def row_reference(panel, value):
    if value is None:
        return None
    safe_relative(value.get('path'))
    return {**value, 'path': panel + '/' + value['path']}


def panel_proof(files, comparison, manifest, commands, origin, summary_stream):
    panel = 'demand-' + comparison.lower()
    call = commands[panel + '-panel']
    require(call['command'] == panel_invocation(panel + '-panel', manifest, origin), 'actual panel CLI/input namespace differs')
    panel_bounds = interval(call, 'started_ns', 'finished_ns')
    if not files.exists(panel + '/metadata.json'):
        require(manifest['status'] == 'partial' and not command_success(call), 'completed panel lacks metadata')
        return {'comparison': comparison, 'status': 'partial-before-metadata', 'rows': 0}
    metadata = files.obj(panel + '/metadata.json')
    protocol = manifest['protocol']
    require(metadata.get('schema') == protocol['panel_schema'] and metadata.get('comparison') == comparison
        and metadata.get('protocol') == protocol and metadata.get('global_deadline_ns') == manifest['global_deadline_ns'],
        'actual panel metadata differs from the frozen comparison/protocol/deadline')
    require(type(metadata.get('started_ns')) is int and panel_bounds[0] <= metadata['started_ns'] <= panel_bounds[1]
        and origin['reuse_verified_ns'] <= metadata['started_ns'], 'new panel started before actual compiled reuse gate')
    identities = {'parent': manifest['builds']['parent'],
        'peer': manifest['builds']['parent' if comparison == 'AA' else 'candidate']}
    require(metadata.get('identities') == identities, 'actual panel driver and server identities differ (including both AA arms)')
    if comparison == 'SMOKE':
        require(metadata.get('scope') == 'contract-only-no-adoption', 'smoke is not distinctly labeled')
    plan_raw = strict_json(files.raw(panel + '/plan.json'))
    require(isinstance(plan_raw, list) and all(isinstance(item, dict) for item in plan_raw), 'actual panel plan is not a list of cells')
    expected_count = 108 if comparison == 'SMOKE' else 1728
    require(len(plan_raw) == expected_count, 'actual frozen plan cell count differs')
    for index, cell in enumerate(plan_raw):
        require(all(key in cell for key in CELL_FIELDS) and cell['cell'] == index and cell['comparison'] == comparison,
            'actual plan is incomplete, renumbered or comparison-mixed')
        require(cell['family'] in protocol['families'] and cell['workload'] in protocol['families'][cell['family']]['workloads']
            and cell['path'] in ('embedded', 'tcp') and cell['mode'] in ('memory', 'write', 'sync')
            and cell['role'] in ('parent', 'peer'), 'actual plan includes an unfrozen workload or role')
    if comparison == 'SMOKE':
        inventory = Counter((x['family'], x['path'], x['mode'], x['workload'], x['role']) for x in plan_raw)
        expected = Counter((family, path, mode, workload, role) for family, spec in protocol['families'].items()
            for path in ('embedded', 'tcp') for mode in ('memory', 'write', 'sync')
            for workload in spec['workloads'] for role in ('parent', 'peer'))
        require(inventory == expected and all(x['block'] == x['rep'] == x['pair_index'] == 0 for x in plan_raw),
            '108 smoke cells do not cover each frozen case/role exactly once')
    completed = files.exists(panel + '/complete.json')
    partial = files.exists(panel + '/partial.json')
    require(not (completed and partial), 'panel contains both complete and partial terminal markers')
    if manifest['status'] != 'partial':
        require(completed and command_success(call), 'completed study contains an incomplete panel')
    counts = Counter(); previous = metadata['started_ns']; last_row = None
    if files.exists(panel + '/runs.jsonl'):
        for index, row in enumerate(lines(files, panel + '/runs.jsonl')):
            require(index < len(plan_raw) and all(row.get(key) == plan_raw[index][key] for key in CELL_FIELDS),
                'actual raw row differs from the frozen plan or crosses SMOKE/AA namespaces')
            require(last_row is None or last_row['status'] == 'ok', 'cell continued after a partial row without a retry boundary')
            require(row.get('schema') == protocol['row_schema'] and row.get('status') in ('ok', 'partial'), 'unexpected actual row state')
            bounds = interval(row['cell_lifecycle'], outer=panel_bounds)
            require(previous <= bounds[0], 'actual cells overlap or run out of order')
            if row['status'] == 'ok':
                require(bounds[1] - bounds[0] <= 180_000_000_000
                    and bounds[1] <= manifest['global_deadline_ns'], 'completed cell exceeds its frozen case/global limit')
            previous = bounds[1]
            complete_row = row['status'] == 'ok'
            artifacts = identities[row['role']]['executables']
            folder = panel + f'/cell-{index:04d}'
            server = row.get('server'); server_receipt = None
            if row['path'] == 'embedded':
                require(server is None and row.get('reopen') is None, 'embedded row reports unrelated TCP owner/recovery')
            elif server is not None:
                server_receipt = server_proof(files, folder + '/server', server, row, artifacts, manifest, origin, bounds, complete_row)
            else:
                require(not complete_row, 'complete TCP row omitted its actual owner')
            actual_command = None
            if row['path'] == 'embedded' or server and 'port' in server and 'pid' in server:
                actual_command = actual_driver_command(row, artifacts, manifest, origin, server)
            if actual_command is None:
                require(not complete_row and not files.exists(folder + '/command.json'), 'driver ran without actual server endpoint identity')
                report, driver_receipt = None, {'available': False}
            else:
                report, driver_receipt = report_proof(files, folder, row_reference(panel, row.get('driver_report')),
                    actual_command, row, bounds, server, complete_row)
            reopened = row.get('reopen'); reopen_receipt = None
            if complete_row and row['path'] == 'embedded':
                if row['mode'] == 'memory':
                    require(report.get('reopen_terminal') is None, 'memory embedded row falsely claims durable reopen')
                else:
                    require(report.get('reopen_terminal') == report.get('terminal')
                        and report['terminal'].get('native_verified') is True, 'embedded durable reopen/native state differs')
                    names = [phase.get('name') for phase in report.get('phases', [])]
                    require(names[-2:] == ['reopen', 'reopen_close'], 'embedded durable reopen lifecycle missing')
                    counts['embedded_durable_reopens'] += 1
            if row['path'] == 'tcp' and row['mode'] == 'memory':
                require(reopened is None, 'memory TCP row incorrectly claimed durable recovery')
            elif row['path'] == 'tcp' and reopened is not None:
                recovered_server = reopened.get('server')
                recover_owner = server_proof(files, folder + '/reopen-server', recovered_server,
                    row, artifacts, manifest, origin, bounds, complete_row, reopening=True)
                if report is not None and recovered_server and 'pid' in recovered_server and 'port' in recovered_server:
                    recover_argv = actual_driver_command(row, artifacts, manifest, origin,
                        recovered_server, recovery=True, terminal=report['terminal'])
                    recovered, recover_driver = report_proof(files, folder + '/reopen-driver',
                        row_reference(panel, reopened.get('driver_report')), recover_argv, row, bounds,
                        recovered_server, complete_row, recovery=True)
                    if complete_row:
                        require(reopened.get('verified') is True and recovered['terminal'] == report['terminal'],
                            'actual normal TCP reopened terminal differs from acknowledged state')
                        require(server['closed_ns'] <= recovered_server['before_spawn_ns'], 'TCP reopen overlaps its old owner')
                        counts['tcp_durable_reopens'] += 1
                    reopen_receipt = {'owner': recover_owner, 'driver': recover_driver}
            elif complete_row and row['path'] == 'tcp':
                raise InvalidEvidence('complete durable TCP cell omitted actual close/reopen proof')
            if row['status'] == 'partial':
                require(isinstance(row.get('error'), str) and row['error'], 'partial cell lost its original error')
            counts[row['status']] += 1; counts['rows'] += 1
            summary_stream.write(json.dumps({'panel': comparison, 'cell': index, 'role': row['role'],
                'path': row['path'], 'mode': row['mode'], 'status': row['status'], 'driver': driver_receipt,
                'server': server_receipt, 'reopen': reopen_receipt}, separators=(',', ':')) + '\n')
            last_row = {'status': row['status'], 'cell': index}
            # Drop each possibly large activation report before reading the next one.
            report = None
    retained_cells = set()
    for name in files.names():
        if name.startswith(panel + '/cell-'):
            component = name.split('/')[1]
            require(re.fullmatch(r'cell-[0-9]{4}', component) is not None, 'unrecognized actual cell directory')
            retained_cells.add(int(component[5:]))
    counted_cells = set(range(counts['rows']))
    if completed:
        require(retained_cells == set(range(expected_count)), 'complete panel raw directory inventory differs from actual rows')
    else:
        allowance = counted_cells | ({counts['rows']} if last_row is None or last_row['status'] == 'ok' else set())
        require(counted_cells <= retained_cells <= allowance, 'partial panel has extra or missing actual raw cell directories')
    if completed:
        final = files.obj(panel + '/complete.json')
        require(counts['rows'] == expected_count and counts['ok'] == expected_count and counts['partial'] == 0
            and final.get('status') == 'complete' and final.get('cells') == expected_count and final.get('no_retry') is True,
            'complete panel does not contain the full actual raw command inventory')
        require(type(final.get('finished_ns')) is int and previous <= final['finished_ns'] <= panel_bounds[1],
            'complete panel marker is outside the new actual command boundary')
        if comparison == 'SMOKE':
            require(final.get('scope') == 'contract-only-no-adoption' and final.get('no_adoption') is True,
                'complete smoke was relabeled as performance evidence')
    elif partial:
        final = files.obj(panel + '/partial.json')
        require(final.get('status') == 'partial' and final.get('no_retry') is True
            and last_row is not None and last_row['status'] == 'partial' and final.get('failed_cell') == last_row['cell'],
            'partial marker differs from the actual last failed row')
    else:
        require(manifest['status'] == 'partial', 'panel lacks any final status')
    analysis_name = panel + '-analysis'
    if analysis_name in commands:
        analyze = commands[analysis_name]
        require(analyze['command'] == analysis_invocation(comparison, origin), 'actual analyzer consumed different raw panels')
        require(completed and call['finished_ns'] <= analyze['started_ns'], 'actual analyzer ran before full panel completion')
    return {'comparison': comparison, 'status': 'complete' if completed else 'partial', **counts,
        'metadata': files.identity(panel + '/metadata.json'), 'plan': files.identity(panel + '/plan.json'),
        'runs': files.identity(panel + '/runs.jsonl') if files.exists(panel + '/runs.jsonl') else None,
        'complete': files.identity(panel + '/complete.json') if completed else None,
        'partial': files.identity(panel + '/partial.json') if partial else None,
        'scope': 'actual source/command/header/lifecycle binding; numeric sample and AA gates are independently recomputed by metrics reader'}


def final_state(files, manifest, commands, panels):
    state = manifest.get('status')
    if state == 'partial':
        require(isinstance(manifest.get('error'), str) and manifest['error'], 'partial study lost actual failure reason')
        return 'partial-prefix-only'
    require(state in ('complete', 'inconclusive'), 'new study has no completed/partial terminal state')
    require(manifest.get('frozen_binaries_unchanged') is True and manifest.get('startup_quantile_claim') is False,
        'final immutable binary or cold-tail boundary differs')
    require(panels.get('SMOKE', {}).get('status') == 'complete' and panels['SMOKE'].get('rows') == 108,
        'new study did not complete all independent smoke contracts')
    smoke = manifest.get('smoke_gate', {})
    require(smoke.get('status') == 'passed' and smoke.get('scope') == 'contract-only-no-adoption'
        and smoke.get('cells') == 108 and smoke.get('no_adoption') is True, 'actual smoke gate differs')
    files.ref(smoke['analysis'], 'demand-smoke-analysis.json')
    smoke_body = files.obj('demand-smoke-analysis.json')
    require(smoke_body.get('valid') is True and smoke_body.get('comparison') == 'SMOKE'
        and smoke_body.get('cells') == 108 and smoke_body.get('scope') == 'contract-only-no-adoption'
        and smoke_body.get('no_adoption') is True, 'actual smoke analysis bytes did not establish its contract')
    require(commands['demand-smoke-analysis']['finished_ns'] <= commands['demand-aa-panel']['started_ns'],
        'AA started before actual smoke analysis completed')
    require(panels.get('AA', {}).get('status') == 'complete' and panels['AA'].get('rows') == 1728,
        'new study lacks full fresh AA commands')
    aa = files.obj('demand-aa-analysis.json')
    require(aa.get('valid') is True and aa.get('aa_gate') == manifest.get('aa_gate'), 'saved actual AA gate differs from manifest')
    if state == 'inconclusive':
        require(aa['aa_gate'].get('ab_allowed') is False and manifest.get('demand_ab_started') is False
            and manifest.get('panel_order') == ['demand-aa'] and set(panels) == {'SMOKE', 'AA'}
            and list(commands) == list(STAGES[:6]) and not any(x.startswith('demand-ab/') for x in files.names()),
            'AA-inconclusive study contains AB or incomplete AA scope')
        return 'AA-quality-inconclusive'
    require(aa['aa_gate'].get('ab_allowed') is True and manifest.get('demand_ab_started') is True
        and manifest.get('panel_order') == ['demand-aa', 'demand-ab'] and set(panels) == {'SMOKE', 'AA', 'AB'}
        and list(commands) == list(STAGES) and panels['AB'].get('status') == 'complete' and panels['AB'].get('rows') == 1728,
        'complete study differs from full AA admission and AB command evidence')
    require(commands['demand-aa-analysis']['finished_ns'] <= commands['demand-ab-panel']['started_ns'],
        'AB started before the actual full AA gate')
    combined = files.obj('demand-comparison.json')
    require(combined.get('valid') is True and isinstance(combined.get('panels'), list)
        and [item.get('comparison') for item in combined['panels']] == ['AA', 'AB']
        and all(item.get('valid') is True for item in combined['panels'])
        and combined['panels'][0].get('aa_gate') == aa.get('aa_gate'),
        'final saved analysis does not preserve its actual AA admission')
    return 'complete-AA-AB'


def run(args, output, receipt):
    files = Files(args.evidence)
    require(not output.is_relative_to(files.root), 'audit output must be outside actual source evidence')
    receipt['download'] = download_proof(files, args.provenance)
    manifest = files.obj('manifest.json')
    receipt['manifest_sha256'] = files.identity('manifest.json')['sha256']
    receipt['actual_source_status'] = manifest.get('status')
    complete = manifest.get('status') in ('complete', 'inconclusive')
    require(manifest.get('schema') == 'pr158.lua-demand-ci.v1', 'new actual manifest schema differs')
    receipt['inventory'] = inventory_proof(files, complete)
    sources = source_proof(files, args.repository, manifest, complete)
    write(output / 'source-bindings.json', sources)
    receipt['source_results'] = file_identity(output / 'source-bindings.json')
    receipt['current_Python_protocol_sources_verified'] = sum(x['commit'] == NEW_HEAD for x in sources.values())
    receipt['original_seven_Rust_sources_verified'] = sum(x['commit'] == STUDY_HEAD for x in sources.values())
    if not files.exists('common/demand_protocol.json'):
        require(not complete and not manifest.get('artifact_reuse'), 'completed reuse omitted native protocol bytes')
        receipt.update(status='partial', observed_outcome='partial-before-common-inputs',
            unavailable_scopes=['complete common protocol/tool inputs', 'compiled reuse proof and all panels'])
        return
    protocol = files.obj('common/demand_protocol.json')
    require(files.identity('common/demand_protocol.json') == {'bytes': 14342, 'sha256': PROTOCOL_SHA256}
        and hashlib.sha256(json.dumps(protocol, sort_keys=True, separators=(',', ':')).encode()).hexdigest()
        == PROTOCOL_CANONICAL_SHA256 and manifest.get('protocol') == protocol, 'actual native protocol changed')
    receipt.update(protocol_raw_sha256=PROTOCOL_SHA256, protocol_canonical_sha256=PROTOCOL_CANONICAL_SHA256)
    commands = top_commands(files, manifest, complete)
    receipt['actual_new_commands'] = [{'name': name, 'exit_code': call.get('exit_code'),
        'started_ns': call.get('started_ns'), 'finished_ns': call.get('finished_ns'),
        'stdout': identity_part(call['stdout']) if 'stdout' in call else None,
        'stderr': identity_part(call['stderr']) if 'stderr' in call else None} for name, call in commands.items()]
    if not manifest.get('artifact_reuse'):
        require(not complete, 'completed study lacks actual compiled reuse envelope')
        receipt.update(status='partial', observed_outcome='partial-before-reuse-verification',
            unavailable_scopes=['same-job compiled gate/full original source chain', 'new four ELF measured identity', 'complete SMOKE/AA/AB'])
        return
    origin = origin_proof(files, manifest, commands, protocol)
    write(output / 'origin-bindings.json', origin)
    receipt['origin_results'] = file_identity(output / 'origin-bindings.json')
    for key in ('origin_source_audit', 'compiled_identities', 'four_actual_new_ELF_bodies'):
        receipt[key] = origin[key]
    receipt.update(actual_new_ELF_bodies_verified=4, original_runtime_rlib_bodies_inherited=10,
        original_runtime_rlib_bodies_rehashed_by_this_reader=0, original_public_exacts_reparsed=4,
        original_public_test_ELF_bodies_available=False)
    require(manifest.get('native_profile_overrides') == {}
        and manifest.get('global_deadline_ns') == manifest['started_ns'] + 16200_000_000_000,
        'new native profile override or whole study budget changed')
    disk = manifest.get('storage_preflight')
    if disk is not None:
        require(disk.get('path') == origin['new_work_root'] and type(disk.get('observed_ns')) is int
            and origin['reuse_verified_ns'] <= disk['observed_ns'] <= manifest['finished_ns']
            and disk.get('minimum_free_bytes') == 8 * 1024**3
            and all(type(disk.get(key)) is int and disk[key] >= 0 for key in ('total_bytes', 'used_bytes', 'free_bytes'))
            and disk['used_bytes'] + disk['free_bytes'] <= disk['total_bytes'], 'actual pre-panel storage observation differs')
    if 'demand-smoke-panel' in commands:
        require(disk is not None and disk['free_bytes'] >= disk['minimum_free_bytes']
            and disk['observed_ns'] <= commands['demand-smoke-panel']['started_ns'], 'actual storage gate did not precede all panels')
    panels = {}
    with (output / 'actual-command-bindings.jsonl').open('w') as summaries:
        for comparison in ('SMOKE', 'AA', 'AB'):
            name = 'demand-' + comparison.lower()
            has_meta = files.exists(name + '/metadata.json')
            require(not has_meta or name + '-panel' in commands, 'actual panel has no recorded execution command')
            if name + '-panel' in commands:
                panels[comparison] = panel_proof(files, comparison, manifest, commands, origin, summaries)
    receipt['panel_sources'] = panels
    receipt['actual_command_bindings'] = file_identity(output / 'actual-command-bindings.jsonl')
    receipt['observed_outcome'] = final_state(files, manifest, commands, panels)
    receipt['status'] = 'verified' if complete else 'partial'
    if not complete:
        receipt['unavailable_scopes'] = ['complete performance admission/decision; actual partial source prefix only']


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for option in ('evidence', 'repository', 'output', 'provenance'):
        parser.add_argument('--' + option, type=Path, required=True)
    args = parser.parse_args()
    output = args.output.resolve(); output.mkdir(parents=True, exist_ok=False)
    receipt = {'schema': 'pr158.independent-demand-reuse-source-audit.v1', 'status': 'failed',
        'study_head': NEW_HEAD, 'study_tree': NEW_TREE, 'run_id': NEW_RUN, 'findings': [], 'checks': 0,
        'started_utc': datetime.now(timezone.utc).isoformat(),
        'tool_sources': {name: file_identity(Path(__file__).with_name(name)) for name in
            ('demand_reuse_source.py', 'demand_source.py', 'demand_compiled_gate.py')},
        'limits': ['No producer validation function, product, compiler, server or workload is executed by this reader.',
            'Whole new ZIP hash belongs to the separately recorded isolated downloader; this reader rehashes every extracted regular member and four actual ELF bodies.',
            'Ten original rlib bodies are inherited through the actual same-job c13 gate against the fixed original ZIP; no new rlib body is claimed.',
            'Original four public-test ELF bodies were never retained; raw named pass/list output is reparsed and the original compiled-input chain stays bound.',
            'Old compilation and new execution monotonic domains are checked separately, never compared.',
            'SMOKE and origin/demand-aa are excluded from performance samples. Numeric AA/order/sample gates require the separate independent metrics receipt.']}
    # Count each explicit audit assertion, including failures, without importing producer code.
    global require
    original_require = require
    def counted(condition, message):
        receipt['checks'] += 1
        return original_require(condition, message)
    require = counted
    try:
        run(args, output, receipt)
    except Exception as error:
        receipt['findings'].append({'type': type(error).__name__, 'message': str(error)})
        (output / 'source-error.traceback').write_text(traceback.format_exc())
    finally:
        require = original_require
        receipt['finished_utc'] = datetime.now(timezone.utc).isoformat()
        write(output / 'receipt.json', receipt)
    print(json.dumps({key: receipt.get(key) for key in ('status', 'study_head', 'run_id',
        'observed_outcome', 'checks', 'findings', 'actual_new_ELF_bodies_verified')}))
    return 0 if receipt['status'] == 'verified' and not receipt['findings'] else 1


if __name__ == '__main__':
    raise SystemExit(main())
