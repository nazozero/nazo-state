#!/usr/bin/env python3
"""Independent offline audit of the two exact TS binding lifecycle/resource profiles.

Only native read-only Git and supplied original artifacts are read. No compiler,
product, timing workload, all-thread allocation, PSS or adoption gate is run.
"""
import argparse
import ast
from collections import Counter
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path, PurePosixPath
import posixpath
import re
import select
import struct
import subprocess
import tempfile
import time
import zipfile

BASE = '7b434a55b2d6718453ed5857234efed7c9eda8cb'
CANDIDATE = 'fe94110dc9c9d8787d659b61307629c4955f02a9'
STUDY = '4a2befe954171448f301977b6ca7b74d7938fdfa'
KNOWN_STUDIES = {STUDY: CANDIDATE,
    '7c6d34a2a6ebe1e12f362c3289da954a7e6b61e3': '8ca3916009a35bfb56f3efea03dcd6edfc7dbb6b'}
SOURCE = 'crates/nazo-state-server/src/timeseries_cluster.rs'
COMMON = 'crates/nazo-state-server/src/timeseries_cluster/bind_tests.rs'
PRIVATE = 'crates/nazo-state-server/src/timeseries_cluster/binding_contract_tests.rs'
WITNESS = 'research/pr158-session-g/ts-bind-20261211/parent_alias_counterexample.rs'
TARGET = 'crates/nazo-state-server/src/timeseries_cluster/parent_alias_counterexample.rs'
STUDY_PREFIX = 'research/pr158-session-g/ts-bind-study-20261211/'
SUFFIX = b'\n#[cfg(test)]\nmod bind_tests;\n#[cfg(test)]\nmod parent_alias_counterexample;\n'
PROFILES = {'timeseries-only': 'timeseries',
    'full-service': 'lua,json,search,replication,cluster,sentinel,vector,timeseries,probabilistic'}
RESOURCE = 'report_actual_layout_bind_and_first_dispatch_resources'
CHECKS = 0


def check(value, message):
    global CHECKS
    CHECKS += 1
    if not value: raise AssertionError(message)


def sha(raw): return hashlib.sha256(raw).hexdigest()
def record(raw): return {'bytes': len(raw), 'sha256': sha(raw)}


class Objects:
    def __init__(self, repo, full_digests=True, cached=None):
        self.repo, self.trees, self.digests = repo, {}, {}
        self.full_digests = full_digests
        self.env = dict(os.environ, GIT_NO_LAZY_FETCH='1')
        self.cached_source = cached
        if cached is not None:
            raw = Path(cached['path']).read_bytes()
            check(sha(raw) == cached['sha256'], 'explicit independently recorded source-digest cache hash')
            value = json.loads(raw)
            check(value['schema'] == 'pr158.session-g.native-git-blob-digests.v1', 'recorded complete Git blob cache schema')
            for oid, entry in value['entries'].items():
                check(re.fullmatch('[0-9a-f]{40}', oid) and isinstance(entry['bytes'], int) and entry['bytes'] >= 0
                      and re.fullmatch('[0-9a-f]{64}', entry['sha256']), 'exact cached digest entry shape')
            self.digests.update(value['entries'])
        self.cached_entries, self.new_entries = len(self.digests), 0
    def git(self, *args):
        return subprocess.check_output(['git', '-C', str(self.repo), *args], timeout=90, env=self.env)
    def blob(self, commit, path): return self.git('show', commit + ':' + path)
    def tree(self, commit):
        if commit not in self.trees:
            entries = {}
            for raw in self.git('ls-tree', '-rz', commit).split(b'\0'):
                if not raw: continue
                meta, name = raw.split(b'\t', 1); mode, kind, oid = meta.decode().split()
                check(kind == 'blob' and mode in ('100644', '100755'), 'all original tracked entries are ordinary source files')
                entries[name.decode()] = {'mode': mode, 'git_blob': oid}
            self.trees[commit] = entries
        return self.trees[commit]
    def prepare_digests(self, commits):
        check(self.full_digests, 'independent full-source hashing explicitly enabled')
        needed = sorted({row['git_blob'] for commit in commits for row in self.tree(commit).values()} - set(self.digests))
        if not needed: return
        print(json.dumps({'stage': 'native_Git_source_digest', 'new_blobs': len(needed), 'cached_blobs': self.cached_entries,
                          'lazy_fetch_disabled': True, 'stream_deadline_seconds': 90}), flush=True)
        # A native Git batch avoids thousands of subprocesses and retains only
        # digests, never an in-memory source archive or a migrated worktree.
        with tempfile.TemporaryFile() as requests:
            requests.write(('\n'.join(needed) + '\n').encode()); requests.seek(0)
            child = subprocess.Popen(['git', '-C', str(self.repo), 'cat-file', '--batch'], stdin=requests, stdout=subprocess.PIPE, env=self.env)
            deadline, pending = time.monotonic() + 90, bytearray()
            def take(size=None):
                while (size is None and b'\n' not in pending) or (size is not None and len(pending) < size):
                    remaining = deadline - time.monotonic()
                    if remaining <= 0 or not select.select([child.stdout], [], [], remaining)[0]:
                        raise TimeoutError('Native Git source digest stream exceeded 90 seconds; full source verification incomplete')
                    block = os.read(child.stdout.fileno(), 1024 * 1024)
                    if not block: break
                    pending.extend(block)
                length = (pending.index(10) + 1 if 10 in pending else len(pending)) if size is None else min(size, len(pending))
                result = bytes(pending[:length]); del pending[:length]
                return result
            try:
                for expected in needed:
                    header = take().decode().strip().split()
                    check(len(header) == 3 and header[:2] == [expected, 'blob'], 'native batch exact original Git blob')
                    length = int(header[2]); remaining = length
                    sha1 = hashlib.sha1(b'blob ' + str(length).encode() + b'\0'); sha256 = hashlib.sha256()
                    while remaining:
                        block = take(min(remaining, 1024 * 1024))
                        check(bool(block), 'complete original source blob stream')
                        sha1.update(block); sha256.update(block); remaining -= len(block)
                    check(take(1) == b'\n' and sha1.hexdigest() == expected, 'exact original Git blob boundary and identity')
                    self.digests[expected] = {'bytes': length, 'sha256': sha256.hexdigest()}
                    self.new_entries += 1
                check(take(1) == b'' and child.wait(timeout=5) == 0, 'complete native source batch')
            finally:
                if child.poll() is None: child.kill(); child.wait()
                child.stdout.close()
        print(json.dumps({'stage': 'native_Git_source_digest_complete', 'new_blobs': self.new_entries,
                          'total_cached_blobs': len(self.digests)}), flush=True)
    def receipt(self, value, commit):
        check(value['sha'] == commit and value['tree'] == self.git('rev-parse', commit + '^{tree}').decode().strip()
              and value['clean'] is True, 'exact clean original source commit/tree')
        rows = {row['path']: row for row in value['files']}
        check(len(rows) == len(value['files']) and set(rows) == set(self.tree(commit)), 'complete original source file set')
        for path, row in rows.items():
            expected = self.tree(commit)[path]
            check({key: row[key] for key in ('mode', 'git_blob')} == expected,
                  'complete original tracked path/mode/Git blob map: ' + path)
            if self.full_digests:
                check({key: row[key] for key in ('bytes', 'sha256')} == self.digests[expected['git_blob']],
                      'independently hashed complete source body: ' + path)
            else:
                check(isinstance(row['bytes'], int) and row['bytes'] >= 0
                      and re.fullmatch('[0-9a-f]{64}', row['sha256']),
                      'recorded digest shape only; complete independent source SHA256 remains unknown')
        return {path: {key: row[key] for key in ('bytes', 'sha256')} for path, row in rows.items()}


class Artifact:
    def __init__(self, metadata):
        path = Path(metadata['path']); check(path.stat().st_size == metadata['bytes'], 'original artifact size')
        with path.open('rb') as inp: check(hashlib.file_digest(inp, 'sha256').hexdigest() == metadata['sha256'], 'original artifact hash')
        self.zip = zipfile.ZipFile(path); names = self.zip.namelist()
        check(len(names) == len(set(names)), 'unique artifact members')
        states = [name for name in names if name == 'state.json' or name.endswith('/state.json')]
        check(len(states) == 1, 'one profile state')
        self.prefix = states[0][:-len('state.json')]
        self.names = {name[len(self.prefix):] for name in names if name.startswith(self.prefix) and not name.endswith('/')}
        self.cache, self.proofs = {}, {}
        inventory = self.json('inventory.json')
        listed = {row['path']: row for row in inventory}
        check(len(listed) == len(inventory) and set(listed) == self.names - {'inventory.json'}, 'complete exact original inventory')
        for name, entry in listed.items():
            digest, count, first, chunks = hashlib.sha256(), 0, b'', []
            with self.zip.open(self.prefix + name) as inp:
                while True:
                    block = inp.read(1024 * 1024)
                    if not block: break
                    if not first: first = block[:4]
                    digest.update(block); count += len(block)
                    if entry['bytes'] <= 1024 * 1024: chunks.append(block)
            proof = {'bytes': count, 'sha256': digest.hexdigest()}
            check(proof == {key: entry[key] for key in ('bytes', 'sha256')}, 'every inventory body/CRC/hash: ' + name)
            self.proofs[name] = {**proof, 'magic': first}
            if entry['bytes'] <= 1024 * 1024: self.cache[name] = b''.join(chunks)
    def read(self, name):
        if name not in self.cache: self.cache[name] = self.zip.read(self.prefix + name)
        return self.cache[name]
    def json(self, name): return json.loads(self.read(name))
    def command(self, directory, argv=None, require_success=True):
        start_name, end_name = directory + '/command.json', directory + '/completion.json'
        start = self.json(start_name) if start_name in self.names else None
        finish = self.json(end_name) if end_name in self.names else None
        check(start is not None or finish is not None, 'at least one original command member exists')
        if start is None or finish is None:
            row = dict(finish if finish is not None else start)
            row['_evidence_status'] = 'completion_without_start' if start is None else 'start_without_completion'
            row['_missing_member'] = start_name if start is None else end_name
            row['_successful'] = False
            check(not require_success, 'successful scope cannot omit original start/completion receipt')
        else:
            check(all(finish[key] == value for key, value in start.items()), 'original command receipt unchanged')
            check(datetime.fromisoformat(finish['started_at']) <= datetime.fromisoformat(finish['ended_at'])
                  and finish['wall_seconds'] >= 0 and finish['timeout_seconds'] > 0, 'original bounded command interval')
            row = dict(finish)
            row['_evidence_status'] = 'original_start_and_completion'
            row['_successful'] = finish.get('exit_code') == 0 and not finish.get('timed_out')
            check(not require_success or row['_successful'], 'successful original command')
        if argv is not None: check(row['argv'] == argv, 'exact original command arguments')
        for channel in ('stdout.log', 'stderr.log'):
            check(not require_success or directory + '/' + channel in self.proofs, 'complete stdout/stderr evidence')
        stdout = self.read(directory + '/stdout.log').decode(errors='replace') if directory + '/stdout.log' in self.names else ''
        return row, stdout


def names(raw, module):
    return ['timeseries_cluster::' + module + '::' + value for value in
            re.findall(r'#\[test\]\s*fn ([a-z_0-9]+)\(', raw.decode())]


def parse_resource(text):
    layout = re.findall(r'TS_BIND_LAYOUT coordinator=(\d+) parent_model=(\d+) waiters=(\d+) alignment=(\d+) source_offset=(\d+) queue_offset=(\d+) bytes_offset=(\d+)', text)
    allocations = re.findall(r'TS_BIND_ALLOCATION_SCOPE caller_thread_only \[calls,requested_bytes,dealloc_calls,realloc_calls\] bind=(\[[0-9, ]+\]) first_dispatch=(\[[0-9, ]+\]) warm_dispatch=(\[[0-9, ]+\])', text)
    check(len(layout) == len(allocations) == 1, 'one actual resource observation per exact isolated resource test')
    value = dict(zip(('coordinator','parent_model','waiters','alignment','source_offset','queue_offset','bytes_offset'), map(int,layout[0])))
    value['caller_thread_allocations'] = {name: json.loads(raw) for name, raw in zip(('bind','first_dispatch','warm_dispatch'),allocations[0])}
    check(all(len(row) == 4 and all(isinstance(v,int) and v >= 0 for v in row)
              for row in value['caller_thread_allocations'].values()), 'four raw caller-only allocation counters retained')
    check(value['alignment'] > 0 and value['alignment'] & (value['alignment'] - 1) == 0, 'reported coordinator alignment')
    return value


def independently_compare(parent, candidate):
    a, b = parent['caller_thread_allocations'], candidate['caller_thread_allocations']
    return {'parent_model_matches_actual_parent': parent['coordinator'] == parent['parent_model'],
        'coordinator_size_no_growth': candidate['coordinator'] <= parent['coordinator'],
        'waiters_size_unchanged': parent['waiters'] == candidate['waiters'],
        'coordinator_alignment_unchanged': parent['alignment'] == candidate['alignment'],
        'bind_one_fewer_call': b['bind'][0] + 1 == a['bind'][0],
        'bind_fewer_requested_bytes': b['bind'][1] < a['bind'][1],
        'first_dispatch_calls_no_increase': b['first_dispatch'][0] <= a['first_dispatch'][0],
        'bind_and_first_requested_bytes_no_increase': b['bind'][1] + b['first_dispatch'][1] <= a['bind'][1] + a['first_dispatch'][1],
        'warm_dispatch_calls_no_increase': b['warm_dispatch'][0] <= a['warm_dispatch'][0],
        'warm_dispatch_requested_bytes_no_increase': b['warm_dispatch'][1] <= a['warm_dispatch'][1]}


def check_overlay(a, objects, original, before, fixture_path, source_path, candidate=CANDIDATE):
    overlay = a.json('parent/test-overlay.json')
    check(overlay['schema'] == 'session-g.ts-bind.parent-test-overlay.v1' and overlay['parent_commit'] == BASE
          and overlay['candidate_commit'] == candidate and overlay['parent_original_tree'] == objects.git('rev-parse',BASE+'^{tree}').decode().strip()
          and overlay['candidate_tree'] == objects.git('rev-parse',candidate+'^{tree}').decode().strip(), 'exact parent test-overlay provenance')
    check(overlay['source_clean_after_overlay'] is False and overlay['production_prefix_byte_identical'] is True
          and overlay['compiled_or_executed'] is False, 'test overlay is explicitly dirty and not a production identity')
    check(overlay['parent_repository'] == source_path and overlay['candidate_fixture_repository'] == fixture_path,
          'same exact active source and frozen fixture paths')
    prefix = objects.blob(BASE,SOURCE)
    check(overlay['production_prefix'] == record(prefix) and overlay['appended_test_module_declarations'] == record(SUFFIX),
          'full original production prefix plus only fixed test declarations')
    expected = dict(original); expected[SOURCE] = record(prefix + SUFFIX)
    pairs = ((COMMON,COMMON),(WITNESS,TARGET))
    for source,target in pairs: expected[target] = record(objects.blob(candidate,source))
    check(overlay['overlay_paths'] == sorted((SOURCE,COMMON,TARGET)) and overlay['fixtures'] ==
          [{'source':source,'target':target,**record(objects.blob(candidate,source))} for source,target in pairs], 'exact two copied common/witness fixture files')
    actual = {row['path']:{key:row[key] for key in ('bytes','sha256')} for row in before['files']}
    check(len(actual) == len(before['files']) and actual == expected and before['sha'] == BASE, 'all overlaid source bytes match independently derived three-path delta')
    # Producer git() applies strip() to the complete porcelain string. Only the
    # first row can lose its leading worktree-status space; do not normalize all
    # rows, which would hide staged or otherwise different changes.
    expected_status = '\n'.join(sorted((' M ' + SOURCE, '?? ' + COMMON, '?? ' + TARGET), key=lambda s: s[3:])).strip()
    check(before['status'] == expected_status, 'exact three-path porcelain after original whole-output strip')


def diagnostics(stdout, stderr):
    """Keep stderr diagnostics even when json-render-diagnostics omits JSON errors."""
    cargo = []
    for line in stdout.splitlines():
        if line.startswith('{'):
            cargo.append(json.loads(line))
    # GitHub's original Cargo log can carry ANSI SGR colors even with
    # json-render-diagnostics. Normalize only this parsing view, never the
    # retained raw artifact member or its original hash.
    normalized = re.sub(r'\x1b\[[0-?]*[ -/]*[@-~]', '', stderr)
    rendered = []
    starts = list(re.finditer(r'^error(?:\[([A-Z][0-9]+)\])?: ([^\n]+)', normalized, re.M))
    for index, match in enumerate(starts):
        stop = starts[index + 1].start() if index + 1 < len(starts) else len(normalized)
        block = normalized[match.start():stop]
        spans = [{'file': item.group(1), 'line': int(item.group(2)), 'column': int(item.group(3))}
                 for item in re.finditer(r'^\s*-->\s+(.+?):([0-9]+):([0-9]+)\s*$', block, re.M)]
        rendered.append({'code': match.group(1), 'message': match.group(2), 'primary_locations': spans,
                         'normalized_diagnostic_block_sha256': sha(block.encode())})
    messages = [row for row in cargo if row.get('reason') == 'compiler-message'
                and row.get('message', {}).get('level') == 'error']
    return cargo, {'json_compiler_errors': messages, 'stderr_errors': rendered,
                   'stdout_sha256': sha(stdout.encode()), 'stderr_sha256': sha(stderr.encode()),
                   'normalized_stderr_sha256': sha(normalized.encode()),
                   'normalization': 'ANSI CSI removed for matching only; original artifact log bytes untouched',
                   'empty_json_errors_are_not_success': True}


def compiler_argv(value, state, features, source_path, target_path, cargo_source=None):
    argv, cfg, options = value['argv'], [], []
    for index, item in enumerate(argv):
        if item == '-C': options.append(argv[index + 1])
        elif item.startswith('-C') and len(item) > 2: options.append(item[2:])
        elif item == '--cfg': cfg.append(argv[index + 1])
    effective = dict(item.split('=', 1) for item in options if '=' in item)
    check(all(effective.get(key) == wanted for key, wanted in
              {'opt-level': '3', 'lto': 'thin', 'codegen-units': '1', 'debuginfo': '1'}.items()),
          'actual last effective O3 thin debug1 CGU1')
    actual_features = {json.loads(item[len('feature='):]) for item in cfg if item.startswith('feature=')}
    check(actual_features == set(features.split(',')) and argv[0] == state['expected_rustc']['path'],
          'actual pinned rustc and complete feature cfg union')
    source_args = [item for item in argv[1:] if item.endswith('.rs')]
    check(len(source_args) == 1 and PurePosixPath(value['cwd']).is_absolute(), 'one actual Rust crate source argument')
    source = posixpath.normpath(posixpath.join(value['cwd'], source_args[0]))
    expected_source = str(PurePosixPath(source_path) / 'crates/nazo-state-server/src/lib.rs')
    check(source == expected_source and (cargo_source is None or cargo_source == source),
          'actual rustc input resolves to original source and, when emitted, exact Cargo target.src_path')
    env = value['environment']
    check(env['CARGO_TARGET_DIR'] == target_path and not any(key.startswith('CARGO_PROFILE_') or key in
          ('RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS', 'RUSTC_WRAPPER') for key in env), 'no hidden compiler/profile override')
    return {'codegen_options': options, 'cfg': cfg, 'effective': effective, 'source_argument': source_args[0],
            'resolved_source': source, 'cwd': value['cwd'], 'cargo_source_bound': cargo_source is not None}


def check_compiler(a, arm, state, features, source_path):
    build, stdout = a.command(arm + '/build', require_success=False)
    check(build['argv'] == ['cargo', '+1.100.0', 'test', '--release', '--locked', '-p', 'nazo-state-server',
          '--lib', '--no-default-features', '--features', features, '--no-run',
          '--message-format=json-render-diagnostics', '-j', '2'], 'exact default-release lib-test Cargo command')
    check(build['cwd'] == source_path, 'actual Cargo command uses original active source')
    target_path = build['environment']['CARGO_TARGET_DIR']
    check(PurePosixPath(target_path).is_absolute(), 'absolute original Cargo target directory')
    stderr = a.read(arm + '/build/stderr.log').decode(errors='replace') if arm + '/build/stderr.log' in a.names else ''
    messages, errors = diagnostics(stdout, stderr)
    artifacts = [row for row in messages if row.get('reason') == 'compiler-artifact'
                 and row.get('target', {}).get('name') == 'nazo_state_server'
                 and row.get('executable') and row.get('profile', {}).get('test')]
    check(len(artifacts) <= 1, 'at most one original service test executable, never inferred from invocation alone')
    invocations = []
    for name in sorted(name for name in a.names if name.startswith(arm + '/rustc-argv/') and name.endswith('.json')):
        row = a.json(name); argv = row['argv']
        if '--crate-name' in argv and argv[argv.index('--crate-name') + 1] == 'nazo_state_server' and '--test' in argv:
            invocations.append((name, row))
    check(len(invocations) <= 1, 'at most one actual workspace service-test rustc invocation')
    parsed = None
    if invocations:
        name, value = invocations[0]
        parsed = compiler_argv(value, state, features, source_path, target_path,
                               artifacts[0]['target']['src_path'] if artifacts else None)
        parsed.update(receipt=name, receipt_sha256=sha(a.read(name)),
                      status='observed invocation; completion requires Cargo and actual ELF evidence')
    elf_name = arm + '/elf.json'; elf = a.json(elf_name) if elf_name in a.names else None
    if elf is not None:
        check(build['_successful'] and len(artifacts) == len(invocations) == 1, 'actual ELF requires successful exact compiler/Cargo evidence')
        body = a.proofs[elf['retained_body']]
        check(body['magic'] == b'\x7fELF' and {k: body[k] for k in ('sha256', 'bytes')} ==
              {k: elf[k] for k in ('sha256', 'bytes')} and elf['retained_body'] == 'elf/' + elf['sha256'],
              'retained complete actual service test ELF body')
        artifact = artifacts[0]
        check(artifact == elf['cargo_artifact'] and not artifact['fresh'], 'original fresh actual Cargo test executable')
        check(set(artifact['features']) == set(features.split(',')) and artifact['profile']['opt_level'] == '3'
              and artifact['profile']['debuginfo'] == 1 and not artifact['profile']['debug_assertions'],
              'actual complete features and optimized default-release test profile')
        check(elf['compiler']['receipt'] == PurePosixPath(name).name and elf['compiler']['receipt_sha256'] == sha(a.read(name))
              and elf['compiler']['actual_codegen_options'] == parsed['codegen_options']
              and elf['compiler']['actual_cfg'] == parsed['cfg'] and elf['compiler']['executable'] == artifact['executable'],
              'original manifest compiler fields independently parsed')
        argv = value['argv']; output_dir = argv[argv.index('--out-dir') + 1]
        check(artifact['executable'] == str(PurePosixPath(output_dir) / ('nazo_state_server' + parsed['effective']['extra-filename'])),
              'actual retained executable follows actual compiler output name')
    return {'command': build, 'target_path': target_path, 'actual_compiler': parsed,
            'actual_Cargo_test_artifacts': len(artifacts), 'diagnostics': errors, 'elf': elf}


def audit_profile(metadata, inputs, objects, study, candidate):
    a = Artifact(metadata); state = a.json('state.json'); profile = metadata['profile']; features = PROFILES[profile]
    check(state['schema'] == 'session-g.ts-bind.default-release-study.v1' and state['study_sha'] == study
          and state['baseline'] == BASE and state['candidate'] == candidate
          and state['profile'] == profile and state['features'] == features, 'exact profile study and product identities')
    check('release: 1.100.0' in state['toolchain'].splitlines()
          and 'host: x86_64-unknown-linux-gnu' in state['toolchain'].splitlines(), 'actual pinned Rust version/host receipt')
    check(state['logical_runner']['GITHUB_RUN_ID'] == str(inputs['run_id'])
          and state['logical_runner']['GITHUB_RUN_ATTEMPT'] == str(inputs['run_attempt'])
          and state['physical_host_exclusivity_claimed'] is False, 'actual run attempt and bounded host claim')
    check(state['instrumentation_wrapper'] == record(objects.blob(study, STUDY_PREFIX + 'rustc_receipt.py')),
          'exact test-only compiler observer source')
    common = names(objects.blob(candidate, COMMON), 'bind_tests')
    private = names(objects.blob(candidate, PRIVATE), 'binding_contract_tests')
    witness = names(objects.blob(candidate, WITNESS), 'parent_alias_counterexample')
    check((len(common), len(private), len(witness)) == (9, 2, 1)
          and state['test_roster'] == {'common': common, 'candidate_private': private, 'parent_witness': witness},
          'exact source-defined 9 common plus private/witness roster')
    fixture = a.json('fixture-source.json'); objects.receipt(fixture, candidate)
    resources, bodies, tests, arms, unresolved = {}, {}, [], {}, []
    active_paths, target_paths = [], []
    commands = {}
    directories = {str(PurePosixPath(name).parent) for name in a.names
                   if PurePosixPath(name).name in ('command.json', 'completion.json')}
    for directory in sorted(directories):
        row, _ = a.command(directory, require_success=False)
        commands[directory] = row
    completed_commands = sorted((row for row in commands.values() if row.get('ended_at')),
                                key=lambda row: datetime.fromisoformat(row['started_at']))
    for previous, following in zip(completed_commands, completed_commands[1:]):
        check(datetime.fromisoformat(previous['ended_at']) <= datetime.fromisoformat(following['started_at']),
              'all observed study child command intervals are serial')
    for arm, commit in (('parent', BASE), ('candidate', candidate)):
        prefix = arm + '/'; roster = common + (witness if arm == 'parent' else private)
        detail = {'source_commit': commit, 'expected_exact_tests': len(roster), 'tests_passed': 0,
                  'original_source': 'unknown', 'source_before': 'unknown', 'source_after': 'unknown',
                  'independent_original_source_SHA256_verified': None,
                  'actual_test_ELF': 'unknown', 'relocation': 'unknown', 'compiler': None, 'remaining_tests': list(roster)}
        arms[arm] = detail
        if prefix + 'original-source.json' not in a.names:
            check(not any(name.startswith(prefix) for name in a.names), 'absent original source cannot hide later arm observations')
            unresolved.append({'arm': arm, 'scope': 'whole arm', 'reason': 'not executed; no original arm source or build/test observations'})
            continue
        original = a.json(prefix + 'original-source.json'); original_rows = objects.receipt(original, commit)
        detail['independent_original_source_SHA256_verified'] = objects.full_digests
        source_path = original['path']; active_paths.append(source_path)
        detail['original_source'] = ('verified exact clean full source with independent complete body hashes' if objects.full_digests
            else 'verified full tracked path/mode/Git blob map; clean and SHA256 byte digests are original recorded receipts, not independently rehashed')
        if prefix + 'original-manifest-check/command.json' in a.names:
            manifest_check, _ = a.command(prefix + 'original-manifest-check', ['python3', 'tools/source_manifest.py', 'check'])
            check(manifest_check['cwd'] == source_path, 'original manifest check actually ran in this exact arm source')
        else:
            unresolved.append({'arm': arm, 'scope': 'original manifest check', 'reason': 'no command receipt'})
        if prefix + 'source-before-build.json' not in a.names:
            check(prefix + 'build/command.json' not in a.names, 'no build without its original pre-build source receipt')
            unresolved.append({'arm': arm, 'scope': 'source before build', 'reason': 'not recorded'})
            continue
        before = a.json(prefix + 'source-before-build.json')
        if arm == 'parent':
            check_overlay(a, objects, original_rows, before, fixture['path'], source_path, candidate)
            detail['source_before'] = 'verified exact original production plus honest three-path test overlay'
        else:
            actual = {row['path']: {key: row[key] for key in ('bytes', 'sha256')} for row in before['files']}
            check(before['sha'] == candidate and before['status'] == '' and actual == original_rows
                  and len(actual) == len(before['files']) and prefix + 'test-overlay.json' not in a.names,
                  'candidate before build is untouched exact committed source')
            detail['source_before'] = 'verified exact clean candidate'
        if prefix + 'source-after-tests.json' in a.names:
            check(before == a.json(prefix + 'source-after-tests.json'), 'all source bytes unchanged through actual build/tests')
            detail['source_after'] = 'verified equal to before'
        else:
            unresolved.append({'arm': arm, 'scope': 'post-build source', 'reason': 'no after-tests receipt; equality is unknown'})
        if prefix + 'build/command.json' not in a.names:
            unresolved.append({'arm': arm, 'scope': 'compiler and ELF', 'reason': 'no original build command'})
            continue
        compiled = check_compiler(a, arm, state, features, source_path)
        target_path = compiled['target_path']; target_paths.append(target_path)
        detail['compiler'] = {key: value for key, value in compiled.items() if key != 'elf'}
        elf = compiled['elf']
        if elf is not None:
            bodies[arm] = {key: elf[key] for key in ('sha256', 'bytes', 'retained_body')}
            detail['actual_test_ELF'] = 'verified complete body, Cargo artifact and actual compiler invocation'
        else:
            unresolved.append({'arm': arm, 'scope': 'actual test ELF', 'reason': 'no completed retained service test ELF'})
        if prefix + 'relocation.json' in a.names:
            relocation = a.json(prefix + 'relocation.json')
            check(relocation['source_before'] == source_path and relocation['target_before'] == target_path
                  and relocation['source_after'] == str(PurePosixPath(source_path).parent / ('finished-source-' + arm))
                  and relocation['target_after'] == str(PurePosixPath(target_path).parent / ('finished-target-' + arm)),
                  'honest same-path source/target move')
            detail['relocation'] = 'verified original receipt'
        else:
            unresolved.append({'arm': arm, 'scope': 'relocation', 'reason': 'not performed or not recorded'})
        observed = {directory for directory in directories if directory.startswith(prefix + 'test-')}
        expected = [prefix + f'test-{index:02d}-' + name.rsplit('::', 1)[1] for index, name in enumerate(roster)]
        check(observed <= set(expected), 'no undeclared/repeated exact test command directory')
        present = [directory for directory in expected if directory in observed]
        check(present == expected[:len(present)], 'tests are the original sequential roster prefix')
        if observed:
            check(elf is not None, 'actual tests require complete actual service test ELF')
        available = None
        if prefix + 'list-tests' in directories:
            check(elf is not None, 'actual test listing requires retained bound ELF')
            _, available = a.command(prefix + 'list-tests', [elf['cargo_artifact']['executable'], '--list', '--format', 'terse'])
        for name, directory in zip(roster, expected):
            if directory not in observed: break
            check(available is not None and available.splitlines().count(name + ': test') == 1, 'exact declared test exists in actual compiled executable')
            invocation, raw = a.command(directory, [elf['cargo_artifact']['executable'], '--exact', name,
                                                   '--nocapture', '--test-threads=1'], require_success=False)
            check(invocation['cwd'] == source_path, 'actual exact test uses original source working directory')
            passed = invocation['_successful'] and 'test result: ok. 1 passed; 0 failed;' in raw
            entry = {'arm': arm, 'name': name, 'passed': passed, 'stdout_sha256': sha(raw.encode()),
                     'exit_code': invocation.get('exit_code'), 'evidence_status': invocation['_evidence_status']}
            tests.append(entry)
            if not passed:
                unresolved.append({'arm': arm, 'scope': name, 'reason': 'recorded exact invocation did not establish a passing test'})
                break
            detail['tests_passed'] += 1; detail['remaining_tests'].remove(name)
            if name.endswith('::' + RESOURCE): resources[arm] = parse_resource(raw)
        if detail['tests_passed'] != len(roster):
            unresolved.append({'arm': arm, 'scope': 'exact lifecycle tests', 'reason': 'incomplete original test roster',
                               'passed': detail['tests_passed'], 'remaining': detail['remaining_tests']})
    check(len(set(active_paths)) <= 1 and len(set(target_paths)) <= 1,
          'all observed arms share the same original absolute source and target paths')
    actual_passes = sum(item['passed'] for item in tests)
    check(state['tests_passed'] == actual_passes and state['arms'] == resources,
          'actual per-test successes/resources agree with original checkpoint; absent observations never invented')
    complete = actual_passes == 21 and set(bodies) == set(resources) == {'parent', 'candidate'} and not unresolved and objects.full_digests
    gates = independently_compare(resources['parent'], resources['candidate']) if set(resources) == {'parent', 'candidate'} else None
    if gates is not None:
        check(gates == state.get('resource_gates'), 'independently recomputed original ten caller/layout gates')
    else:
        check(not state.get('resource_gates'), 'missing actual resources cannot be asserted as measured gates')
    if state['state'] == 'passed_declared_scope':
        check(complete and all(gates.values()) and all(row['_successful'] for row in commands.values()),
              'successful study has full source, actual ELF, exact test, command and resource proof')
    else:
        check(state['state'] == 'failed' and 'error' in state and 'failure.log' in a.names,
              'failed or incomplete study retains actual controller failure')
    expected_bodies = {body['retained_body'] for body in bodies.values()}
    check({name for name in a.names if name.startswith('elf/')} == expected_bodies, 'all actual test ELF bodies accounted for')
    failures = [{'directory': directory, 'exit_code': row.get('exit_code'), 'timed_out': row.get('timed_out', False),
                 'evidence_status': row['_evidence_status'], 'missing_member': row.get('_missing_member')}
                for directory, row in commands.items() if not row['_successful']]
    result = {'profile': profile, 'state': state['state'], 'controller_error': state.get('error'),
              'scope_evidence_complete': complete, 'independent_full_source_SHA256_verified': objects.full_digests,
              'resource_gates_passed': all(gates.values()) if gates is not None else None,
              'resource_gates': gates, 'raw_resources': resources, 'actual_ELF_bodies': bodies, 'tests': tests,
              'tests_passed': actual_passes, 'arms': arms, 'unresolved': unresolved, 'command_failures': failures,
              'inventory_files': len(a.proofs), 'all_command_logs_checked': len(commands),
              'waiters_alignment': {'status': 'unknown', 'reason': 'frozen fixture reports only Coordinator alignment'},
              'scope': 'caller-thread allocations, fixed layouts and lifecycle; no all-thread/PSS/latency/throughput or adoption conclusion'}
    a.zip.close()
    return result


def check_failure_prefix_scope(profiles):
    check(all(row['state'] == 'failed' and row['tests_passed'] == 0 and not row['actual_ELF_bodies']
              and not row['raw_resources'] for row in profiles),
          'metadata-only scope is confined to pre-test failure evidence, never successful test/resource/ELF acceptance')


def audit(inputs, repo):
    study = inputs['study_sha']; check(study in KNOWN_STUDIES, 'only two explicitly reviewed published study identities accepted')
    candidate = KNOWN_STUDIES[study]
    check(inputs.get('candidate_sha', candidate) == candidate and len(inputs['artifacts']) == 2
          and {item['profile'] for item in inputs['artifacts']} == set(PROFILES), 'both exact profile inputs and bound candidate')
    failure_prefix_only = inputs.get('audit_scope', 'full_source') == 'failed_prefix_source_metadata'
    check(inputs.get('audit_scope', 'full_source') in ('full_source', 'failed_prefix_source_metadata'), 'explicit independent source verification scope')
    objects = Objects(repo, full_digests=not failure_prefix_only, cached=inputs.get('source_digest_cache'))
    check(objects.git('rev-parse', candidate + '^').decode().strip() == BASE, 'exact direct product parent')
    reference = objects.blob(STUDY, STUDY_PREFIX + 'study.py')
    executed = objects.blob(study, STUDY_PREFIX + 'study.py')
    check(executed.replace(candidate.encode(), CANDIDATE.encode()) == reference,
          'corrected study changes only its explicitly authorized candidate SHA; no gate/case/profile change')
    check(objects.blob(study, STUDY_PREFIX + 'rustc_receipt.py') == objects.blob(STUDY, STUDY_PREFIX + 'rustc_receipt.py'),
          'exact unchanged actual-compiler wrapper')
    check(objects.blob(candidate, SOURCE) == objects.blob(CANDIDATE, SOURCE), 'old and fixed candidates retain identical production module bytes')
    if objects.full_digests: objects.prepare_digests((BASE, candidate))
    cache_written = None
    if objects.full_digests and inputs.get('source_digest_cache_output'):
        path = Path(inputs['source_digest_cache_output'])
        check(not path.exists(), 'preserve previous source-digest cache; use a new output path')
        data = {'schema': 'pr158.session-g.native-git-blob-digests.v1',
                'entries': dict(sorted(objects.digests.items())),
                'generated_at_utc': datetime.now(timezone.utc).isoformat(),
                'verifier_sha256': sha(Path(__file__).read_bytes()), 'native_bulk_git_receipt': inputs.get('native_bulk_git_receipt'),
                'provenance': 'Every new entry streamed from native Git and checked against full SHA1 Git blob identity; cache reuse requires its explicitly supplied SHA256.',
                'reused_cache': inputs.get('source_digest_cache'), 'new_entries': objects.new_entries}
        path.parent.mkdir(parents=True, exist_ok=True); path.write_text(json.dumps(data, indent=2) + '\n')
        cache_written = {'path': str(path), **record(path.read_bytes())}
    profiles = [audit_profile(metadata, inputs, objects, study, candidate) for metadata in inputs['artifacts']]
    if failure_prefix_only:
        check_failure_prefix_scope(profiles)
    complete = all(row['scope_evidence_complete'] for row in profiles)
    gates = all(row['resource_gates_passed'] for row in profiles) if all(row['resource_gates_passed'] is not None for row in profiles) else None
    return {'schema': 'pr158.session-g.ts-bind.independent-resource-review.v2', 'audit_verified': True,
            'study_evidence_complete': complete, 'caller_resource_gates_passed': gates,
            'audit_scope': 'original failed pre-test prefix; full source SHA256 unknown' if failure_prefix_only else 'full independent source and observed study evidence',
            'independent_full_source_SHA256_verified': objects.full_digests,
            'native_git_source_evidence': {'repo': str(repo), 'lazy_fetch_disabled': True,
                'alternate_objects': objects.env.get('GIT_ALTERNATE_OBJECT_DIRECTORIES'),
                'cached_entries': objects.cached_entries, 'new_entries': objects.new_entries,
                'cache_written': cache_written, 'input_cache': inputs.get('source_digest_cache'),
                'bulk_fetch_receipt': inputs.get('native_bulk_git_receipt')},
            'lifecycle_tests_passed': sum(row['tests_passed'] for row in profiles),
            'actual_logical_test_ELFs': sum(len(row['actual_ELF_bodies']) for row in profiles),
            'candidate_accepted': False, 'profiles': profiles, 'original_inputs': inputs,
            'decision': 'verified completed declared scope; integration remains separate' if complete and gates else
                        'hold: actual failed/incomplete/resource-negative study evidence retained',
            'scope': 'two profiles of source-bound correctness and caller-only resource gates; not performance or integration acceptance',
            'waiters_alignment': {'status': 'unknown', 'reason': 'not reported by frozen resource witness'}}


def self_check():
    def rejected(function, *args):
        try: function(*args)
        except (AssertionError, KeyError, ValueError): return True
        return False
    line = 'TS_BIND_LAYOUT coordinator=128 parent_model=128 waiters=16 alignment=8 source_offset=0 queue_offset=16 bytes_offset=24\n'
    line += 'TS_BIND_ALLOCATION_SCOPE caller_thread_only [calls,requested_bytes,dealloc_calls,realloc_calls] bind=[2, 80, 0, 0] first_dispatch=[3, 120, 0, 0] warm_dispatch=[1, 20, 0, 0]\n'
    parent = parse_resource(line); candidate = json.loads(json.dumps(parent)); candidate['coordinator'] = 120
    candidate['caller_thread_allocations']['bind'] = [1, 40, 0, 0]
    check(all(independently_compare(parent, candidate).values()), 'synthetic caller-only scope pass')
    candidate['caller_thread_allocations']['first_dispatch'] = [4, 180, 0, 0]
    gates = independently_compare(parent, candidate)
    check(not gates['first_dispatch_calls_no_increase'] and not gates['bind_and_first_requested_bytes_no_increase'], 'first-dispatch cost transfer retained as negative')
    candidate = json.loads(json.dumps(parent)); candidate['caller_thread_allocations']['bind'] = [1, 40, 0, 0]; candidate['alignment'] = 16
    check(not independently_compare(parent, candidate)['coordinator_alignment_unchanged'], 'changed Coordinator alignment fails original gate')
    check('waiters_alignment' not in parent, 'absent Waiters alignment is never inferred')
    stderr = 'error[E0277]: the trait bound `SocketAddr: From<&str>` is not satisfied\n --> crates/nazo-state-server/src/timeseries_cluster/bind_tests.rs:102:40\n\nerror[E0277]: the trait bound `SocketAddr: From<&str>` is not satisfied\n --> crates/nazo-state-server/src/timeseries_cluster/bind_tests.rs:107:40\n'
    _, errors = diagnostics('{"reason":"build-finished","success":false}\n', stderr)
    check(not errors['json_compiler_errors'] and [row['code'] for row in errors['stderr_errors']] == ['E0277', 'E0277']
          and [row['primary_locations'][0]['line'] for row in errors['stderr_errors']] == [102, 107],
          'json-render-diagnostics empty JSON list cannot erase two actual stderr errors')
    colored = stderr.replace('error[E0277]', '\x1b[1m\x1b[91merror[E0277]\x1b[0m').replace('-->', '\x1b[94m-->\x1b[0m')
    _, color_errors = diagnostics('', colored)
    check(color_errors['stderr_errors'] == errors['stderr_errors'] and color_errors['stderr_sha256'] == sha(colored.encode())
          and color_errors['normalized_stderr_sha256'] == sha(stderr.encode())
          and color_errors['stderr_sha256'] != color_errors['normalized_stderr_sha256'],
          'ANSI diagnostics parsed identically while original and normalized hashes remain distinct')
    state = {'expected_rustc': {'path': '/pinned/rustc'}}
    row = {'argv': ['/pinned/rustc', '--crate-name', 'nazo_state_server', 'src/lib.rs', '--test', '-C', 'opt-level=3',
                    '-C', 'lto=thin', '-C', 'codegen-units=1', '-C', 'debuginfo=1', '--cfg', 'feature="timeseries"'],
           'cwd': '/original/crates/nazo-state-server', 'environment': {'CARGO_TARGET_DIR': '/target'}}
    parsed = compiler_argv(row, state, 'timeseries', '/original', '/target', '/original/crates/nazo-state-server/src/lib.rs')
    check(parsed['cargo_source_bound'] and parsed['cwd'] != '/original', 'real package cwd accepted only with exact resolved source and Cargo target')
    changed = json.loads(json.dumps(row)); changed['cwd'] = '/wrong/crates/nazo-state-server'
    check(rejected(compiler_argv, changed, state, 'timeseries', '/original', '/target'), 'different actual source rejected')
    changed = json.loads(json.dumps(row)); changed['argv'] += ['-C', 'opt-level=2']
    check(rejected(compiler_argv, changed, state, 'timeseries', '/original', '/target'), 'last effective codegen override rejected')
    check(rejected(compiler_argv, row, state, 'timeseries,json', '/original', '/target'), 'wrong complete feature union rejected')
    class MemoryArtifact:
        def __init__(self, values):
            self.values = values; self.names = set(values); self.proofs = {key: record(value) for key, value in values.items()}
        def read(self, key): return self.values[key]
        def json(self, key): return json.loads(self.read(key))
    start = {'argv': ['not-executed'], 'cwd': '/original', 'started_at': '2026-12-11T00:00:00+00:00',
             'timeout_seconds': 1, 'environment': {}}
    finish = {**start, 'ended_at': '2026-12-11T00:00:01+00:00', 'wall_seconds': 1, 'exit_code': 101}
    a = MemoryArtifact({'build/command.json': json.dumps(start).encode(), 'build/completion.json': json.dumps(finish).encode(),
                        'build/stdout.log': b'', 'build/stderr.log': stderr.encode()})
    failed, _ = Artifact.command(a, 'build', require_success=False)
    check(not failed['_successful'] and failed['exit_code'] == 101, 'failed compiler is verified evidence rather than a successful command')
    check(rejected(Artifact.command, a, 'build'), 'failure cannot pass a required successful command')
    a = MemoryArtifact({'build/command.json': json.dumps(start).encode()})
    failed, _ = Artifact.command(a, 'build', require_success=False)
    check(failed['_evidence_status'] == 'start_without_completion' and 'ended_at' not in failed
          and not failed['_successful'], 'orphan launch stays incomplete without fabricated finish')
    class FakeObjects:
        def git(self, *args): return b'tree'
        def blob(self, commit, path): return {SOURCE: b'original production', COMMON: b'common fixture', WITNESS: b'original witness'}[path]
    o = FakeObjects(); original = {SOURCE: record(o.blob(BASE, SOURCE))}
    pairs = ((COMMON, COMMON), (WITNESS, TARGET))
    overlay = {'schema': 'session-g.ts-bind.parent-test-overlay.v1', 'parent_commit': BASE, 'candidate_commit': CANDIDATE,
               'parent_original_tree': 'tree', 'candidate_tree': 'tree', 'source_clean_after_overlay': False,
               'production_prefix_byte_identical': True, 'compiled_or_executed': False, 'parent_repository': '/original',
               'candidate_fixture_repository': '/fixture', 'production_prefix': record(o.blob(BASE, SOURCE)),
               'appended_test_module_declarations': record(SUFFIX), 'overlay_paths': sorted((SOURCE, COMMON, TARGET)),
               'fixtures': [{'source': source, 'target': target, **record(o.blob(CANDIDATE, source))} for source, target in pairs]}
    before = {'sha': BASE, 'status': 'M ' + SOURCE + '\n?? ' + COMMON + '\n?? ' + TARGET,
              'files': [{'path': SOURCE, **record(o.blob(BASE, SOURCE) + SUFFIX)}]
                       + [{'path': target, **record(o.blob(CANDIDATE, source))} for source, target in pairs]}
    a = MemoryArtifact({'parent/test-overlay.json': json.dumps(overlay).encode()})
    check_overlay(a, o, original, before, '/fixture', '/original')
    bad = json.loads(json.dumps(before)); bad['status'] = 'M  ' + SOURCE + '\n?? ' + COMMON + '\n?? ' + TARGET
    check(rejected(check_overlay, a, o, original, bad, '/fixture', '/original'), 'index-staged change is not normalized into original worktree-only status')
    bad = json.loads(json.dumps(before)); bad['files'][0]['sha256'] = '0' * 64
    check(rejected(check_overlay, a, o, original, bad, '/fixture', '/original'), 'parent production corruption rejected even with honest-looking status')
    check(len(KNOWN_STUDIES) == 2 and 'arbitrary' not in KNOWN_STUDIES, 'only two explicitly authorized study/candidate mappings')
    partial = {'state': 'failed', 'tests_passed': 0, 'actual_ELF_bodies': {}, 'raw_resources': {}}
    check_failure_prefix_scope([partial, partial])
    for key, value in [('state', 'passed_declared_scope'), ('tests_passed', 1),
                       ('actual_ELF_bodies', {'parent': 'body'}), ('raw_resources', {'parent': 'resource'})]:
        check(rejected(check_failure_prefix_scope, [partial, {**partial, key: value}]),
              'incomplete independent-source scope cannot assert later successful evidence: ' + key)
    return {'schema': 'pr158.session-g.ts-bind.verifier-self-check.v2', 'audit_verified': True,
            'product_executed': False, 'real_artifact_loaded': False, 'candidate_accepted': False,
            'checks': ['caller-only original gates and no cost transfer', 'Waiters alignment unknown',
                       'stderr E0277 despite empty JSON diagnostics', 'actual package cwd and Cargo/source binding',
                       'last effective codegen/features', 'build 101 and missing completion preserved',
                       'whole-output stripped porcelain and exact three-path overlay', 'only old/fixed published identity mappings']}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--inputs', type=Path); parser.add_argument('--repo', type=Path)
    parser.add_argument('--output', type=Path, required=True); parser.add_argument('--self-check', action='store_true')
    args = parser.parse_args()
    if args.output.exists(): parser.error('preserve prior output; choose a new path')
    if not args.self_check and (args.inputs is None or args.repo is None):
        parser.error('original two-profile input metadata and native Git repository are required')
    inputs = None
    try:
        inputs = None if args.self_check else json.loads(args.inputs.read_text())
        report = self_check() if args.self_check else audit(inputs, args.repo)
    except Exception as error:
        report = {'schema': 'pr158.session-g.ts-bind.independent-resource-review.v2', 'audit_verified': False,
                  'candidate_accepted': False, 'error': {'type': type(error).__name__, 'message': str(error)},
                  'original_inputs': inputs, 'input_metadata_path': str(args.inputs) if args.inputs else None,
                  'decision': 'hold; independent evidence audit did not complete; original inputs remain unchanged'}
    report.update(assertions_exercised=CHECKS, verifier_sha256=sha(Path(__file__).read_bytes()),
                  generated_at_utc=datetime.now(timezone.utc).isoformat())
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(report, indent=2) + '\n')
    print(json.dumps({key: report[key] for key in ('audit_verified', 'assertions_exercised', 'caller_resource_gates_passed',
          'lifecycle_tests_passed', 'actual_logical_test_ELFs', 'error') if key in report} | {'output': str(args.output)}))
    return 0 if report['audit_verified'] else 1


if __name__ == '__main__': raise SystemExit(main())
