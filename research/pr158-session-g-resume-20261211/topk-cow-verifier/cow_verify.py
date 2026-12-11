#!/usr/bin/env python3
"""Independent offline audit of the exact-source TopK Cow staged artifact.

No product, service, build or measurement is executed. Inputs are a new study's
original artifact plus its externally obtained digest/size and exact study SHA.
This verifier does not import the measured runner. Reused raw-row/histogram and
durability checks originate from the previously completed offline review; no
old artifact, old candidate source overlay or old measurements are loaded.
"""
import argparse
import ast
import copy
from collections import Counter
from datetime import datetime, timezone
from functools import cache
import hashlib
import json
import math
from pathlib import Path, PurePosixPath
import re
import statistics
import struct
import subprocess
import tempfile
import zipfile

BASE = '6f3e7a0807aafeb78c6c3f14b57a4218d0695649'
BASE_TREE = 'fa11bf84d1a857e89fd0af390f655de7fd4ccb36'
CANDIDATE = '7529fb48c9a787aeac1809adf4234bb0f0e5631d'
CANDIDATE_TREE = '7e7671beffa79867e57b5a0be6f64da6ce76a976'
STUDY = '7bebb3cc3c2371602341802437f131cb05daaa2a'
STUDY_TREE = 'ccf1b73007b43c1229883533c0a85ec74d8d8c58'
PHASE = 'topk-cow-screen-and-conditional-full'
DRIVER = '1068c4c3392a9737c6031b34d447265da477571333227a1b0c9080e6bca0ca15'
PROFILE = 'research-o3-lto-off-cgu128-debug0'
CORE = sorted('fixed-clock json key-watch persistence probabilistic search timeseries vector'.split())
SERVER = sorted('default probabilistic sentinel timeseries vector'.split())
BOUNDS = {'commands_per_second': [.95, 1.05], 'cpu_ns_per_command': [.95, 1.05],
          'p99_us': [.85, 1.15], 'rss_kib': [.95, 1.05], 'pss_kib': [.95, 1.05]}
METRICS = ['commands_per_second', 'primary_commands_per_second', 'p99_us',
           'cpu_ns_per_command', 'rss_kib', 'pss_kib']
ORDER = [['candidate', 'control'], ['control', 'candidate'], ['control', 'candidate'],
         ['candidate', 'control'], ['candidate', 'control'], ['control', 'candidate']]
MEMORY = ['topk-collision-high', 'topk-collision-small', 'topk-matched', 'topk-decay-one', 'kv-get', 'kv-set']
SERVICE_CELLS = [(s, m, w) for s in ['native', 'commands', 'tcp']
    for m, workloads in [('memory', MEMORY), ('write', ['topk-collision-high', 'topk-decay-one', 'kv-set']),
                         ('sync', ['topk-collision-high', 'topk-decay-one', 'kv-set'])] for w in workloads]
SCREEN_COMMON = [('native', 'memory', 'topk-collision-small'), ('native', 'memory', 'topk-matched'),
    ('commands', 'memory', 'topk-collision-small'), ('commands', 'memory', 'topk-matched'),
    ('native', 'sync', 'topk-decay-one'), ('tcp', 'sync', 'topk-collision-high'),
    ('native', 'memory', 'kv-get'), ('native', 'memory', 'kv-set')]
MECHANISMS = [('mechanism-native', 'memory', 'topk-cow-wide-borrowed'),
              ('mechanism-owned', 'memory', 'topk-cow-direct-owned')]
REMAINDER = [cell for cell in SERVICE_CELLS if cell not in SCREEN_COMMON]
SCREEN = SCREEN_COMMON + MECHANISMS
CELLS = SERVICE_CELLS + MECHANISMS
PRODUCTS = {'baseline': {'commit': BASE, 'tree': BASE_TREE},
            'topk-cow': {'commit': CANDIDATE, 'tree': CANDIDATE_TREE}}
SOURCE_MANIFEST = 'docs/convergence/source-manifest.json'
CHECKS = 0


def check(condition, message):
    global CHECKS
    CHECKS += 1
    if not condition:
        raise AssertionError(message)

def sha(data):
    return hashlib.sha256(data).hexdigest()

def close(left, right, message):
    check(math.isclose(left, right, rel_tol=1e-12, abs_tol=0), message)

def positive(value):
    return value is not None and math.isfinite(value) and value > 0

def source_key(source):
    return json.dumps(source, sort_keys=True)

@cache

def git(repo, *args):
    return subprocess.check_output(['git', '-C', str(repo), *args], timeout=90)

def check_row(e, row, plan):
    a = plan['arguments']; b = plan['manifests'][row['role']]
    check(row['source'] == b['source'], 'row source')
    expected = (plan['manifests']['control']['binaries']['wire-driver'] if row['surface'] == 'tcp'
                else b['binaries']['native-driver' if row['surface'] == 'native' else 'commands-driver'])
    check(row['driver_sha256'] == expected['sha256'], 'row measured binary identity')
    check(row['profile'] == PROFILE and not row['debug_assertions'], 'row optimized profile')
    check(row['final_state_verified'] and row['samples'] > 0, 'functional oracle')
    check(row['mode'] == row['effective_mode'], 'durability mode')
    check(row['commands'] == row['samples'] * row['batch_commands'], 'command denominator')
    check(row['completed_batches'] == row['samples'] + a['warmup_batches'], 'warmup denominator')
    check(row['minimum_samples_met'] == (row['samples'] >= a['min_samples']), 'sample gate')
    check(row['time_target_met'] == (row['seconds'] >= a['ms'] / 1000), 'time gate')
    check(row['p99_reportable'] == (row['samples'] >= 1000 and not row['debug_assertions']), 'quantile reportability')
    close(row['commands_per_second'], row['commands'] / row['seconds'], 'throughput math')
    close(row['primary_commands_per_second'], row['primary_commands'] / row['seconds'], 'primary throughput')
    check(row['cpu_total_ns'] == row['process_sample_after']['cpu_ns'] - row['process_sample_before']['cpu_ns'], 'CPU delta')
    close(row['cpu_ns_per_command'], row['cpu_total_ns'] / row['commands'], 'CPU math')
    close(row['cpu_ns_per_primary_command'], row['cpu_total_ns'] / row['primary_commands'], 'primary CPU math')
    for metric in ['rss_kib', 'pss_kib', 'peak_rss_kib']:
        check(row[metric] == row['process_sample_after'][metric], 'memory accounting')
    hist = e.read(e.local(row['histogram']))
    check(sha(hist) == row['histogram_sha256'], 'histogram hash')
    bins = [tuple(map(int, line.split())) for line in hist.splitlines()]
    check(bins == sorted(bins) and len({x[0] for x in bins}) == len(bins) and all(n > 0 for _, n in bins), 'histogram shape')
    for upper, _ in bins:
        shift = max(upper.bit_length() - 11, 0)
        mask = (1 << shift) - 1
        check(0 <= upper < (1 << 64) and upper & mask == mask, 'ordinary histogram canonical nonnegative upper bound')
    check(sum(n for _, n in bins) == row['samples'], 'histogram sample total')
    minimum_total_ns = sum((upper - ((1 << max(upper.bit_length() - 11, 0)) - 1)) * n for upper, n in bins)
    check(math.isfinite(row['seconds']) and row['seconds'] > 0
          and minimum_total_ns <= math.ceil(row['seconds'] * 1e9) + 1, 'ordinary nonoverlapping sample lower bounds fit total elapsed time')
    for percentile in [50, 99]:
        rank = (row['samples'] * percentile + 99) // 100
        for upper, n in bins:
            rank -= n
            if rank <= 0:
                check(upper / 1000 == row[f'p{percentile}_us'], 'independent histogram quantile')
                break
    check(e.json(str(PurePosixPath(e.local(row['histogram'])).parent / 'result.json')) == row, 'raw row duplicate receipt')
    if row['mode'] != 'memory':
        check(row['reopen'] == {'reopen_verified': True, 'final_checksum': row['final_checksum']}, 'reopen final state')
        check(row['wal_bound_profile'] == 'source-v1' and a['wal_bound_profile'] == 'source-v1', 'WAL contract')
        check(8 <= row['wal_file_bytes'] <= a['max_wal_mib'] * 1024 * 1024, 'WAL total cap')
        check(row['wal_file_bytes'] <= row['wal_setup_bound'] + row['completed_batches'] * row['wal_bound_per_batch'], 'WAL source-derived bound')

def recompute(rows):
    pairs = {(r['block'], r['role']): r for r in rows}; blocks = sorted({r['block'] for r in rows})
    check(len(pairs) == len(rows) == len(blocks) * 2, 'complete unique paired observations')
    def divide(candidate, control):
        if not positive(control) or not positive(candidate):
            return None
        value = candidate / control
        return value if math.isfinite(value) else None
    ratios = {metric: [divide(pairs[block, 'candidate'][metric], pairs[block, 'control'][metric])
                       for block in blocks] for metric in METRICS}
    medians = {m: statistics.median(v) if all(x is not None for x in v) else None for m, v in ratios.items()}
    sample_time = all(r['minimum_samples_met'] and r['time_target_met'] for r in rows)
    p99 = all(r['p99_reportable'] for r in rows)
    valid = sample_time and p99 and all(positive(medians[m]) for m in BOUNDS)
    failed = [m for m, (lo, hi) in BOUNDS.items() if not positive(medians[m]) or not lo <= medians[m] <= hi]
    return {'ratios': ratios, 'paired_medians': medians, 'blocks': blocks, 'valid': valid,
            'all_sample_and_time_gates_met': sample_time, 'all_p99_reportable': p99,
            'aa_failed_metrics': failed, 'aa_passed': valid and not failed,
            'absolute_medians': {role: {metric: (
                statistics.median(row[metric] for row in rows if row['role'] == role)
                if all(row[metric] is not None and math.isfinite(row[metric]) for row in rows if row['role'] == role)
                else None) for metric in METRICS} for role in ['control', 'candidate']}}

def check_durability(e, builds, require_complete=True):
    verified = []
    expected_reports = {'durability/control-baseline/report.json': 'baseline',
                        'durability/topk-cow/report.json': 'topk-cow'}
    reports = sorted(n for n in e.names if n.startswith('durability/') and n.endswith('/report.json'))
    check(set(reports) <= set(expected_reports), 'only the two preregistered original durability report identities')
    if require_complete:
        check(set(reports) == set(expected_reports), 'exactly baseline and candidate durability reports')
    expected_cases = [(surface, mode) for surface in ('native', 'commands', 'tcp') for mode in ('write', 'sync')]
    helper = sha(e.read('harness/tools/redis_compat/pr158_session_g/durability.py'))
    for name in reports:
        report = e.json(name); label = expected_reports[name]
        check(report['passed'] and report['not_performance'] and report['power_loss_proof'] is False, 'untimed durability scope')
        check(label in builds and report['manifest'] == builds[label], 'exact assigned durability arm, not merely either build')
        check(report['control_source_sha256'] == helper, 'actual unchanged durability helper bytes')
        check([(case['surface'], case['mode']) for case in report['cases']] == expected_cases,
              'exact six unique ordered durability surface/mode combinations')
        for case in report['cases']:
            check(case['passed'] and case['not_performance'] and case['snapshot_bytes_exact']
                  and case['rng_encoding_verified'] == (case['surface'] == 'native'), 'durability exactness scope')
            check([item['phase'] for item in case['invocations']] == ['setup', 'verify'], 'one setup then one actual reopen verification')
            check(case['reopen_kind'] == ('server SIGKILL then reopen' if case['surface'] == 'tcp'
                                         else 'normal driver exit then reopen'), 'declared actual reopen mechanism')
            driver_role = 'wire-driver' if case['surface'] == 'tcp' else 'native-driver' if case['surface'] == 'native' else 'commands-driver'
            values, snapshots, storage = [], [], []
            for invocation in case['invocations']:
                check(invocation['exit_code'] == 0, 'durability invocation exit')
                value = invocation['result']
                check(json.loads(invocation['stdout']) == value and isinstance(invocation['stderr'], str), 'actual preserved durability stdout/stderr')
                check(value['durability_control'] and value['not_performance']
                      and value['setup'] is (invocation['phase'] == 'setup'), 'actual setup versus verification reply identity')
                check(value['series_samples_verified'] == 17 and value['topk_count_verified'] == 100039 and value['kv_tail_verified'], 'durability fixture')
                command = invocation['command']
                check(len(command) == 5 and command[0] == builds[label]['binaries'][driver_role]['path']
                      and command[1] == ('tcp' if case['surface'] == 'tcp' else case['mode'])
                      and command[3:] == ['durability-' + invocation['phase'], '0'], 'actual role/scope/phase executable command')
                if case['surface'] != 'tcp': storage.append(command[2])
                else: check(command[2].isdigit() and 1 <= int(command[2]) <= 65535, 'actual reopened TCP endpoint')
                path = PurePosixPath(name).parent / (case['surface'] + '-' + case['mode']) / (invocation['phase'] + '.snapshot')
                raw = e.read(path)
                check(sha(raw) == invocation['snapshot_sha256'] and len(raw) == invocation['snapshot_bytes'], 'snapshot raw hash and length')
                snapshots.append(raw); values.append({key: item for key, item in value.items() if key != 'setup'})
            check(not storage or len(set(storage)) == 1, 'embedded setup and verify reopen the same persisted directory')
            check(snapshots[0] == snapshots[1] and values[0] == values[1], 'exact reopened snapshots and visible state')
            verified.append({'build': label, 'surface': case['surface'], 'mode': case['mode'],
                'reopen_kind': case['reopen_kind'], 'rng_encoding_verified': case['rng_encoding_verified'],
                'snapshot_sha256': sha(snapshots[0])})
    if require_complete: check(len(verified) == 12, 'both exact builds twelve generic ACK controls')
    return verified


def check_durability_commands(e, builds, commands, result, first_timed, verified):
    for label in {item['build'] for item in verified}:
        output_label = 'control-baseline' if label == 'baseline' else 'topk-cow'
        selected = [(name, row) for name, row in commands.items()
                    if name.endswith('-durability-' + output_label + '/result.json')]
        check(len(selected) == 1 and selected[0][1]['complete'] and selected[0][1]['returncode'] == 0,
              'one original successful outer durability command per exact arm')
        name, row = selected[0]
        expected = [str(e.remote / 'harness/tools/redis_compat/pr158_session_g/durability.py'),
            '--manifest', str(e.remote / ('builds/' + label + '-full/manifest.json')),
            '--output', str(e.remote / ('durability/' + output_label)), '--storage', str(e.remote / 'storage'),
            '--server-cpus', str(result['cpu_allocation']['server']), '--client-cpus', str(result['cpu_allocation']['client']),
            '--surfaces', 'native', 'commands', 'tcp', '--modes', 'write', 'sync', '--budget-seconds', '120']
        check(row['argv'][1:] == expected, 'exact outer durability build/path/CPU/surface/mode binding')
        check(json.loads(e.receipt(row['stdout'])) == {'passed': True, 'not_performance': True, 'cases': 6},
              'real complete generic durability command result')
        if first_timed is not None:
            check(datetime.fromisoformat(row['finished']) <= first_timed,
                  'both exact-arm durability controls finish before the first performance command')


HELPER_PROVENANCE = {'source': 'offline-review/verify_followups.py', 'sha256': '6a733ecd8e542c191f9477993bcd1ed7650e3d614121b3e8de008f834339f294', 'reused_functions': ['check', 'sha', 'close', 'positive', 'source_key', 'git', 'check_row', 'recompute', 'check_durability'], 'raw_history_loaded': False}

HELPER_PROVENANCE['immediate_source'] = {'path': str(Path('/workspace/scratch/024e410a9d99/g-results/hll-stream-preparation/stream_verify.py')), 'sha256': '197708cb0eae7e167070661499f60abc1dc0d99a6089d87c2a8b367d6e071115', 'new_or_old_artifacts_loaded_during_preparation': False}
HELPER_PROVENANCE['adaptations'] = {'check_durability': 'Exact assigned arms, six unique cases, setup/verify phases, raw replies and command timing bindings strengthened after independent review.', 'check_row': 'Added canonical nonnegative histogram-upper-bound checks; ordinary operation/WAL checksum rules are separate TopK functions.', 'recompute': 'Finite overflow and unavailable absolute metrics remain unknown; no pair is deleted and no gate is changed.'}


class Evidence:
    def __init__(self, path, digest, size):
        check(path.stat().st_size == size, 'artifact byte length')
        with path.open('rb') as source:
            check(hashlib.file_digest(source, 'sha256').hexdigest() == digest, 'artifact SHA256')
        self.zip = zipfile.ZipFile(path)
        members = self.zip.namelist()
        check(len(members) == len(set(members)), 'duplicate ZIP member')
        self.members = set(members)
        self.read_members, self.small_cache, self.elf_proofs, self.expected_aliases = set(), {}, {}, {}
        declarations = [name for name in members if name == 'declaration.json' or name.endswith('/declaration.json')]
        check(len(declarations) == 1, 'one study declaration; preflight-only failure is not a completed study')
        self.prefix = declarations[0][:-len('declaration.json')]
        self.names = {name[len(self.prefix):] for name in members if name.startswith(self.prefix)}
        harness = self.json('harness-manifest.json')
        roots = {item['path'].split('/harness/')[0] for item in harness.values()}
        check(len(roots) == 1, 'one original output root')
        self.remote = PurePosixPath(next(iter(roots)))
        self.elf_index = self.json('elf-index.json') if 'elf-index.json' in self.names else {}

    def raw_member(self, name):
        if name in self.small_cache:
            return self.small_cache[name]
        raw = self.zip.read(name)  # zipfile verifies the member CRC at EOF.
        self.read_members.add(name)
        if len(raw) <= 1024 * 1024:
            self.small_cache[name] = raw
        return raw

    def read(self, name):
        return self.raw_member(self.prefix + str(name))

    def json(self, name):
        return json.loads(self.read(name))

    def local(self, recorded):
        relative = PurePosixPath(recorded).relative_to(self.remote)
        check('..' not in relative.parts, 'recorded path stays within original output')
        return str(relative)

    def receipt(self, record):
        name = self.local(record['path'])
        raw = self.read(name)
        check(sha(raw) == record['sha256'], 'receipt SHA256: ' + name)
        if 'bytes' in record:
            check(len(raw) == record['bytes'], 'receipt byte length: ' + name)
        return raw

    def elf(self, original, label):
        digest = original['sha256']
        check(re.fullmatch('[0-9a-f]{64}', digest) is not None and digest in self.elf_index,
              'required actual ELF body is indexed: ' + label)
        indexed = self.elf_index[digest]
        record = indexed['body']
        relative = self.local(record['path'])
        check(relative == 'elf-bodies/' + digest + '.elf' and record['sha256'] == digest,
              'content-addressed actual ELF body identity')
        check(label not in self.expected_aliases, 'one original ELF role alias')
        alias = {'label': label, 'original_output_path': original['path']}
        check(indexed['consumers'].count(alias) == 1, 'exact original output path/role maps to actual body')
        self.expected_aliases[label] = (digest, original['path'])
        if digest not in self.elf_proofs:
            member = self.prefix + relative
            value, length, magic = hashlib.sha256(), 0, b''
            with self.zip.open(member) as source:
                while True:
                    chunk = source.read(1024 * 1024)
                    if not chunk:
                        break
                    if not magic:
                        magic = chunk[:4]
                    value.update(chunk); length += len(chunk)
            self.read_members.add(member)  # CRC verified by zipfile at EOF.
            check(value.hexdigest() == digest and length == record['bytes'] and magic == b'\x7fELF',
                  'actual ELF complete body hash/size/magic')
            self.elf_proofs[digest] = {'sha256': digest, 'bytes': length, 'path': record['path'],
                                       'member_crc_verified': True, 'body_streamed_once': True}
        proof = self.elf_proofs[digest]
        check(proof['bytes'] == record['bytes'], 'same body receipt size')
        if 'bytes' in original:
            check(proof['bytes'] == original['bytes'], 'original executable size agrees with preserved body')
        return proof

    def finish_elf_index(self, result, completed):
        check(self.elf_index == result.get('elf_bodies', {}), 'raw ELF index and controller map agree')
        aliases = {}
        for digest, record in self.elf_index.items():
            for alias in record['consumers']:
                check(alias['label'] not in aliases, 'no duplicate ELF alias in index')
                aliases[alias['label']] = (digest, alias['original_output_path'])
        check(aliases == self.expected_aliases, 'no missing or extra unbound logical ELF aliases')
        check(set(self.elf_index) == set(self.elf_proofs), 'every indexed actual ELF verified once')
        actual = {name for name in self.names if name.startswith('elf-bodies/') and not name.endswith('/')}
        check(actual == {'elf-bodies/' + digest + '.elf' for digest in self.elf_index},
              'no omitted or unbound actual ELF body')
        if completed:
            check(len(aliases) == 10, 'two times four product executables plus two mechanism executables')
        return {'logical_aliases': aliases, 'unique_bodies': self.elf_proofs,
                'actual_bodies_required': True, 'no_optional_body_fallback': True}

    def finish_all_member_crc(self):
        # Do not call testzip(): every actual ELF was already streamed once.
        # Read only remaining logs/metadata to EOF so full ZIP CRC coverage is
        # retained without decompressing the large body members a second time.
        remaining = self.members - self.read_members
        for name in sorted(remaining):
            with self.zip.open(name) as source:
                while source.read(1024 * 1024):
                    pass
            self.read_members.add(name)
        check(self.read_members == self.members, 'every original artifact member reached CRC-checked EOF')
        return {'members': len(self.members), 'previously_unread_members': len(remaining),
                'duplicate_large_body_scan': False}


def patch_equivalent(observed, expected):
    # --full-index is independent of the object-store-dependent abbreviated
    # width. Every observed prefix must identify the exact full expected blob;
    # all other patch bytes must remain identical. No patch is applied.
    index = re.compile(rb'^index ([0-9a-f]+)\.\.([0-9a-f]+)([^\n]*)$', re.M)
    left, right = list(index.finditer(observed)), list(index.finditer(expected))
    check(len(left) == len(right), 'comparison patch index count')
    for actual, full in zip(left, right):
        check(full[1].startswith(actual[1]) and full[2].startswith(actual[2]) and actual[3] == full[3],
              'comparison patch exact blob prefixes')
    check(index.sub(b'index OLD..NEW', observed) == index.sub(b'index OLD..NEW', expected),
          'comparison patch all non-index bytes')


def check_sources(e, declaration, result, study_sha, repo):
    check(study_sha == STUDY and git(repo, 'rev-parse', study_sha + '^{tree}').decode().strip() == STUDY_TREE,
          'exact published prospective study tree')
    frozen = json.loads(git(repo, 'show', study_sha + ':tools/redis_compat/pr158_session_g/cow-contract.json'))
    for key, value in frozen.items():
        check(declaration[key] == value, 'immutable declared contract field: ' + key)
    check(frozen['baseline'] == PRODUCTS['baseline'] and frozen['candidate'] == PRODUCTS['topk-cow'], 'exact published products')
    check(declaration['execution_enabled'] and declaration['phase'] == PHASE, 'enabled phase')
    ci = frozen['candidate_correctness_evidence']
    check(ci['scope'] == 'workflow_job' and ci['job_name'] == 'correctness' and ci['status'] == 'completed'
          and ci['conclusion'] == 'success' and ci['commit'] == CANDIDATE
          and ci['url'] == f"https://github.com/nazozero/nazo-state/actions/runs/{ci['run_id']}/job/{ci['job_id']}",
          'exact job-scoped correctness receipt; offline audit does not query CI')
    check(result['study_identity'] == {'commit': study_sha,
          'tree': git(repo, 'rev-parse', study_sha + '^{tree}').decode().strip()}, 'actual executed study identity')
    check(result['exact_products'] == PRODUCTS, 'controller exact product identities')
    harness = e.json('harness-manifest.json')
    for relative, record in harness.items():
        raw = e.receipt(record)
        path = e.local(record['path']).removeprefix('harness/')
        check(raw == git(repo, 'show', study_sha + ':' + path), 'immutable harness bytes: ' + path)
        if relative in frozen['inherited_files']:
            check(frozen['inherited_files'][relative] == {'sha256': sha(raw), 'bytes': len(raw)}, 'unchanged inherited helper')
    check(set(harness) == set(frozen['inherited_files']) | {
        'cow_cloud.py', 'cow_preflight.py', 'cow-contract.json', 'cow-contract.md',
        'cow_mechanism.py', 'cow_mechanism.rs', 'cow_oracle.rs', 'cow_parent_6f3.rs', 'README.md'},
        'complete transitive frozen harness')
    check(frozen['inherited_files']['driver.rs']['sha256'] == DRIVER, 'repaired driver identity')
    check(git(repo, 'show', '-s', '--format=%P', CANDIDATE).decode().strip() == BASE, 'new exact candidate parent')
    changed = git(repo, 'diff', '--name-only', BASE, CANDIDATE).decode().splitlines()
    check(sorted(changed) == sorted(frozen['candidate_changed_paths']), 'exact declared changed paths')
    protected = {}
    for path in frozen['wal_unchanged_paths']:
        a, b = git(repo, 'rev-parse', BASE + ':' + path), git(repo, 'rev-parse', CANDIDATE + ':' + path)
        check(a == b, 'unchanged source-v1 dependency: ' + path)
        protected[path] = a.decode().strip()
    check(frozen['profile'] == PROFILE and frozen['core_features_exact'] == CORE and frozen['server_features_exact'] == SERVER,
          'frozen full feature/profile union')
    builds, registry, source_records = {}, {}, []
    source_files = sorted(name for name in e.names if name.startswith('sources/') and name.endswith('/source.json'))
    for name in source_files:
        source = e.json(name); label = source['name']; build_key = PurePosixPath(name).parent.name
        check(label in PRODUCTS and label not in builds and build_key == label + '-full', 'unique full source arm')
        exact = PRODUCTS[label]
        check(source['commit'] == exact['commit'] and source['tree'] == exact['tree']
              and git(repo, 'rev-parse', exact['commit'] + '^{tree}').decode().strip() == exact['tree'], 'source exact committed tree')
        check(source['clean'] and not source['patch_applied'] and not source['source_manifest_rewritten'], 'original clean source')
        check(source['repository_at_build'] == str(e.remote / 'source'), 'same absolute build source path')
        original = e.receipt(source['source_manifest'])
        check(original == git(repo, 'show', exact['commit'] + ':' + SOURCE_MANIFEST), 'original full manifest bytes')
        manifest_rows = json.loads(original)['files']
        if label == 'topk-cow':
            for path in changed:
                if path != SOURCE_MANIFEST:
                    blob = git(repo, 'show', exact['commit'] + ':' + path)
                    check(manifest_rows[path] == {'bytes': len(blob), 'sha256': sha(blob)}, 'new product manifest row')
        comparison = e.receipt(source['comparison_patch'])
        patch_equivalent(comparison, git(repo, 'diff', '--binary', '--full-index', BASE, exact['commit']))
        tracked = git(repo, 'ls-tree', '-r', '--name-only', exact['commit']).decode().splitlines()
        metadata = {path for path in tracked if PurePosixPath(path).name in ('Cargo.toml', 'Cargo.lock', 'rust-toolchain', 'rust-toolchain.toml')
                    or '.cargo' in PurePosixPath(path).parts and PurePosixPath(path).name in ('config', 'config.toml')}
        check(set(source['cargo_metadata']) == metadata, 'complete Cargo metadata closure')
        for path, record in source['cargo_metadata'].items():
            check(e.receipt(record) == git(repo, 'show', exact['commit'] + ':' + path), 'original Cargo metadata bytes')
        build_name = 'builds/' + build_key + '/manifest.json'
        if build_name not in e.names:
            source_records.append({'label': label, 'source_verified': True, 'build_completed': False})
            continue
        build = e.json(build_name)
        check(build['complete'] and not build['native_only'] and build['reused_cargo_json'] is None, 'full fresh first-party build')
        check(build['source'] == {'head': exact['commit'], 'tree': exact['tree'], 'diff_sha256': sha(b''), 'untracked': {}}, 'exact clean build identity')
        check(build['repository'] == str(e.remote / 'source') and e.read('builds/' + build_key + '/source.patch') == b'', 'no build overlay')
        check(build['profile'] == PROFILE and build['driver_source_sha256'] == DRIVER, 'actual build profile and driver')
        check('release: 1.100.0' in build['rustc'].splitlines()
              and 'host: x86_64-unknown-linux-gnu' in build['rustc'].splitlines()
              and build['rustc'].strip() == result['toolchain']['rustc'].strip()
              and build['cargo'] == result['toolchain']['cargo'].strip(), 'exact common compiler/cargo declaration')
        for key, value in {'CARGO_INCREMENTAL': '0', 'CARGO_BUILD_JOBS': '2', 'CARGO_PROFILE_RELEASE_OPT_LEVEL': '3',
                           'CARGO_PROFILE_RELEASE_LTO': 'off', 'CARGO_PROFILE_RELEASE_DEBUG': '0',
                           'CARGO_PROFILE_RELEASE_CODEGEN_UNITS': '128'}.items():
            check(build['environment'][key] == value, 'build environment: ' + key)
        cargo = [json.loads(line) for line in e.read('builds/' + build_key + '/cargo.jsonl').splitlines()]
        artifacts = [row for row in cargo if row.get('reason') == 'compiler-artifact']
        check(artifacts == build['artifacts'], 'complete original Cargo artifact records')
        for target, features in [('nazo_state', CORE), ('nazo_state_server', SERVER), ('nazo-state-server', SERVER)]:
            rows = [row for row in artifacts if row['target']['name'] == target]
            check(len(rows) == 1, 'one actual first-party target')
            row = rows[0]
            check(sorted(row['features']) == features and not row['fresh'], 'actual complete compiled feature union')
            check(row['profile']['opt_level'] == '3' and row['profile']['debuginfo'] == 0
                  and not row['profile']['debug_assertions'] and not row['profile']['test'], 'actual optimized Cargo profile')
        check(build['commands'][0][1:4] == ['clean', '--release', '--offline'], 'first-party clean before each arm')
        check(set(build['binaries']) == {'native-driver', 'commands-driver', 'wire-driver', 'server'}, 'four full-build executables')
        binaries = {}
        for role, record in build['binaries'].items():
            check(re.fullmatch('[0-9a-f]{64}', record['sha256']) is not None, 'ELF identity format')
            body = e.elf(record, build_key + '/' + role)
            binaries[role] = {'sha256': record['sha256'], 'body_available_for_offline_hash': True,
                              'body': body, 'original_manifest_unchanged': True}
        for role in ['native-driver', 'commands-driver', 'wire-driver']:
            links = [command for command in build['commands'] if command[-2:] == ['-o', build['binaries'][role]['path']]]
            check(len(links) == 1, 'one original driver link command')
            command = links[0]
            check(command[-3] == str(e.remote / 'harness/tools/redis_compat/pr158_session_g/driver.rs'), 'actual linked driver source path')
            for option in ['opt-level=3', 'lto=off', 'codegen-units=128', 'debuginfo=0']:
                check(option in command, 'driver link profile')
            if role != 'wire-driver':
                check('nazo_state=' + build['libraries']['nazo_state']['path'] in command, 'actual native link provenance')
            if role == 'commands-driver':
                check('nazo_state_server=' + build['libraries']['nazo_state_server']['path'] in command, 'actual command link provenance')
        recorded = result['builds'].get(build_key)
        check(recorded is not None and e.receipt(recorded['manifest']) == e.read(build_name)
              and recorded['source'] == source, 'original report build receipt and source state')
        relocation = result['relocations'][build_key]
        check(relocation == {'original_repository': str(e.remote / 'source'),
              'current_repository': str(e.remote / ('frozen-source-' + label)), 'commit': exact['commit'],
              'tree': exact['tree'], 'original_manifest_unchanged': True}, 'explicit exact-source relocation')
        builds[label] = build; registry[source_key(build['source'])] = label
        source_records.append({'label': label, 'commit': exact['commit'], 'tree': exact['tree'],
            'source_verified': True, 'build_completed': True, 'source_manifest_sha256': sha(original),
            'original_manifest_entries_equal_git': len(manifest_rows), 'relocation': relocation,
            'actual_core_features': CORE, 'actual_server_features': SERVER, 'binaries': binaries})
    if result.get('complete'):
        check(set(builds) == set(PRODUCTS), 'complete panel has exactly both full product arms')
    return builds, registry, source_records, protected, frozen


def check_wal_formula(row, plan):
    args = plan['arguments']; workload = row['workload']
    points = args['points'] or (128 if workload.startswith('ts-append-') else 1024)
    if workload in ('kv-set', 'hll-refresh'):
        setup, batch = 1024 * 1024, 256
    elif workload.startswith('hll-'):
        elements = {'hll-cached-dense': 4096, 'hll-pfadd-existing': 4096, 'hll-cached-sparse': 128, 'hll-missing': 0}[workload]
        setup, batch = ((elements + 13) // 14 + 6) * 20000, 0
    elif workload == 'kv-get':
        setup, batch = 8192, 0
    elif workload == 'ts-upsert-irregular':
        setup = points * 8192 + 16 * points * (points + 1)
        batch = 2 * min(8, points) * (8192 + 32 * points)
    elif workload == 'topk-collision-high':
        setup, batch = 1048576, 512
    elif workload in ('topk-collision-small', 'topk-matched', 'topk-decay-one'):
        frame = 4096 + (256 if workload == 'topk-matched' else 1) * 4 * 8
        setup, batch = 3 * frame, frame * (2 if workload == 'topk-decay-one' else 1)
    else:
        raise AssertionError('undeclared workload bound: ' + workload)
    check((row['wal_setup_bound'], row['wal_bound_per_batch']) == (setup, batch), 'independently derived WAL formula')
    cap = args['max_samples']
    if row['mode'] != 'memory' and batch:
        cap = min(cap, max(1, (args['max_wal_mib'] * 1024 * 1024 - setup - args['warmup_batches'] * batch) // batch))
    check(row['maximum_samples'] == cap and row['samples'] <= cap, 'original sample/WAL capacity bound')



def audit_common_stage(e, path, stages, builds, registry, result):
    name = path.name
    plan = e.json(path / 'plan.json'); args = plan['arguments']
    raw = e.read(path / 'runs.jsonl')
    rows = [json.loads(line) for line in raw.splitlines()]
    smoke, aa = name.startswith('smoke-'), name.startswith('aa-')
    kind = 'smoke' if smoke else 'AA' if aa else 'AB'
    check(smoke or aa or name.startswith('ab-'), 'declared stage kind')
    check(name in stages, 'controller recorded stage')
    recorded = stages[name]
    shape = tuple(recorded[key] for key in ['surface', 'mode', 'workload'])
    check(smoke or shape in SERVICE_CELLS, 'declared ordinary comparison cell')
    pairs, window = (1, 1) if smoke else (6, 1000 if aa else 3000)
    check(args['blocks'] == pairs and args['seed'] == 15807 and args['ms'] == window, 'original pair count/seed/window')
    check(args['min_samples'] == (1 if smoke else 1000) and args['max_samples'] == (1 if smoke else 100000000)
          and args['max_ms'] == 15000 and args['max_wal_mib'] == 512
          and args['warmup_batches'] == (1 if smoke else 4) and args['increment'] == 1024
          and args['timeout'] == 90 and args['wal_bound_profile'] == 'source-v1', 'unchanged sample and resource contract')
    check(plan['driver_sha256'] == DRIVER, 'plan driver hash')
    check(plan['helper_sha256'] == sha(e.read('harness/tools/redis_compat/pr158_performance/run.py')), 'transitive process helper hash')
    check(args['server_cpus'] == [result['cpu_allocation']['server']]
          and args['client_cpus'] == [result['cpu_allocation']['client']], 'fixed per-role CPU allocation')
    order = ORDER[:1] if smoke else ORDER
    schedule = [[block, role, list(shape)] for block, pair in enumerate(order) for role in pair]
    check(plan['schedule'] == schedule, 'complete declared balanced schedule')
    check(all(manifest in builds.values() for manifest in plan['manifests'].values()), 'plan uses only exact frozen arms')
    check(set(plan['manifests']) == {'control', 'candidate'}, 'exact pair roles')
    if smoke or aa:
        check(plan['manifests']['control'] == plan['manifests']['candidate'], 'smoke/AA same original manifest')
    if not smoke:
        check(plan['manifests']['control'] == builds['baseline'], 'baseline control identity')
        check(plan['manifests']['candidate'] == builds['baseline' if aa else 'topk-cow'], 'proper AA/AB candidate identity')
    check(len(rows) <= len(schedule), 'no extra observations')
    reopen = Counter()
    for row, scheduled in zip(rows, schedule):
        check([row['block'], row['role'], [row[key] for key in ['surface', 'mode', 'workload']]] == scheduled,
              'original raw schedule order')
        check_row(e, row, plan)
        check_common_operation(row, smoke)
        check_wal_formula(row, plan)
        if row['mode'] != 'memory':
            reopen['|'.join([registry[source_key(row['source'])], *shape])] += 1
    base = {'name': name, 'kind': kind, 'surface': shape[0], 'mode': shape[1], 'workload': shape[2],
            'raw_rows': len(rows), 'expected_rows': len(schedule), 'raw_sha256': sha(raw),
            'reopen_groups': dict(reopen), 'regressions_beyond_declared_tolerance': []}
    if len(rows) < len(schedule) or str(path / 'summary.json') not in e.names:
        check(not result.get('complete'), 'complete study cannot contain a partial raw stage')
        return {**base, 'status': 'incomplete_verified_prefix', 'valid': False, 'recomputed': None,
                'qualification': 'Every available complete row was checked; no absent pair or summary was invented.'}
    computed = recompute(rows)
    summary = e.json(path / 'summary.json')
    check(len(summary) == 1, 'single raw summary')
    summary = summary[0]
    for key in ['ratios', 'paired_medians', 'blocks', 'all_sample_and_time_gates_met', 'all_p99_reportable']:
        check(summary[key] == computed[key], 'independent raw recomputation: ' + key)
    check(summary['all_pairs_complete'], 'summary paired completeness')
    for metric in METRICS:
        check(summary['metric_attribution'][metric] == ('unknown' if computed['paired_medians'][metric] is None else 'known'),
              'unknown ratio attribution remains explicit')
    if smoke:
        check(recorded['not_performance'] and recorded['timing_ignored'] and recorded['passed'], 'smoke remains non-performance')
    else:
        check(recorded['valid'] == computed['valid'], 'original stage validity')
        if aa:
            check(recorded['passed'] == computed['aa_passed'] and recorded['failed_metrics'] == computed['aa_failed_metrics'],
                  'original AA gate recomputed')
        independent = json.loads(e.receipt(recorded['independent_gate']))
        check(recorded['independent_gate_status'] == 'verified' and independent['pairs'] == list(range(6))
              and independent['ratios'] == computed['ratios'] and independent['medians'] == computed['paired_medians']
              and independent['valid'] == computed['valid'] and independent['failed_aa_metrics'] == computed['aa_failed_metrics'],
              'controller secondary gate versus independent raw calculation')
    regressions = []
    if kind == 'AB' and computed['valid']:
        regressions = [metric for metric in BOUNDS if (
            computed['paired_medians'][metric] < BOUNDS[metric][0] if metric == 'commands_per_second'
            else computed['paired_medians'][metric] > BOUNDS[metric][1])]
    return {**base, 'status': 'verified_complete', 'valid': computed['valid'], 'recomputed': computed,
            'regressions_beyond_declared_tolerance': regressions}



def check_common_operation(row, smoke):
    workload = row['workload']
    if workload not in MEMORY:
        check(smoke, 'only smoke may use unrelated TS/HLL controls')
        return
    batch = 2 if workload in ('topk-decay-one', 'kv-set') else 1
    check(row['batch_commands'] == batch and row['primary_commands'] == row['commands']
          == row['samples'] * batch, 'actual ordinary command/primary denominator')
    check(row['points'] == 0, 'ordinary TopK/KV has no TS sample fixture')
    if workload.startswith('topk-'):
        amount = 1 if workload in ('topk-collision-small', 'topk-matched') else 1024
        initial = amount if workload == 'topk-decay-one' else 100000
        check(row['increment'] == amount and row['initial_count'] == initial, 'actual ordinary TopK fixture')
        owner = initial + (row['completed_batches'] if workload == 'topk-matched' else 0)
        check(owner <= 0xffffffff and row['final_checksum'] == (owner * 0x100000001b3) & ((1 << 64) - 1),
              'independent owner/intruder final-count checksum')
    else:
        value = 0xcbf29ce484222325
        for byte in b'x' * 32:
            value = ((value ^ byte) * 0x100000001b3) & ((1 << 64) - 1)
        check(row['increment'] == row['initial_count'] == 0 and row['final_checksum'] == value,
              'independent ordinary final KV value checksum')


def check_histogram(e, row):
    raw = e.read(e.local(row['histogram']))
    check(sha(raw) == row['histogram_sha256'], 'full histogram bytes hash')
    bins = [tuple(map(int, line.split())) for line in raw.splitlines()]
    check(bool(bins) and all(len(pair) == 2 for pair in bins), 'nonempty two-column histogram')
    check(all(0 <= upper < (1 << 64) and count > 0 for upper, count in bins)
          and all(left[0] < right[0] for left, right in zip(bins, bins[1:])), 'strict ordered positive histogram bins')
    for upper, _ in bins:
        shift = max(upper.bit_length() - 11, 0)
        mask = (1 << shift) - 1
        check(upper & mask == mask, 'histogram upper bound belongs to the frozen logarithmic geometry')
    check(sum(count for _, count in bins) == row['samples'], 'all histogram observations retained')
    minimum_total_ns = sum((upper - ((1 << max(upper.bit_length() - 11, 0)) - 1)) * count for upper, count in bins)
    check(math.isfinite(row['seconds']) and row['seconds'] > 0
          and minimum_total_ns <= math.ceil(row['seconds'] * 1e9) + 1, 'nonoverlapping operation lower bounds fit measured elapsed time')
    for percentile in (50, 99):
        rank = (row['samples'] * percentile + 99) // 100
        for upper, count in bins:
            rank -= count
            if rank <= 0:
                check(upper / 1000 == row[f'p{percentile}_us'], 'independent exact nearest-rank histogram quantile')
                break
    return {'bins': len(bins), 'samples': row['samples'], 'sha256': sha(raw),
            'p50_us': row['p50_us'], 'p99_us': row['p99_us']}


def fixture_fingerprint(value, seed):
    # Independently expressed MurmurHash2 over the frozen public byte layout.
    mask, multiplier = (1 << 32) - 1, 0x5bd1e995
    result = seed ^ len(value)
    at = 0
    while at + 4 <= len(value):
        word = int.from_bytes(value[at:at + 4], 'little')
        word = word * multiplier & mask
        word ^= word >> 24
        word = word * multiplier & mask
        result = (result * multiplier & mask) ^ word
        at += 4
    if at < len(value):
        result ^= int.from_bytes(value[at:], 'little')
        result = result * multiplier & mask
    result ^= result >> 13
    result = result * multiplier & mask
    return result ^ (result >> 15)


def fixture_bytes(width, completed, seed=0x0123456789abcdef):
    check(width in (1, 256) and 0 <= completed <= 100000004, 'bounded declared mechanism fixture')
    owner = b'heavy-owner'
    fingerprint = fixture_fingerprint(owner, 1919)
    check(fingerprint != fixture_fingerprint(b'collision-item', 1919), 'distinct fixture fingerprints')
    # The immutable driver also tests its exact original Rust powf expression
    # for +0 before every invocation. Here every register/heap byte is derived
    # independently; complete RNG state is the only changing encoded field.
    random = (seed + 4 * completed * 0x9e3779b97f4a7c15) & ((1 << 64) - 1)
    buckets = struct.pack('<II', fingerprint, 100000) * (width * 4)
    header = b'\xffK' + struct.pack('<IIIQQI', 1, width, 4, 0x3feccccccccccccd, random, len(buckets))
    member = struct.pack('<IIBI', fingerprint, 100000, 1, len(owner)) + owner
    return header + buckets + member


def check_mechanism_builds(e, builds, result, frozen, commands):
    verified, receipts = {}, []
    for label, product in builds.items():
        path = 'builds/' + label + '-full/mechanism.json'
        if path not in e.names:
            continue
        raw = e.read(path); binding = json.loads(raw)
        check(binding['schema'] == 'pr158.session-g.topk-cow.mechanism-build.v1' and binding['complete'],
              'complete separate mechanism build identity')
        check(binding['source'] == product['source'] and binding['profile'] == product['profile'] == PROFILE
              and binding['rustc'] == product['rustc'] and binding['core_features_exact'] == CORE,
              'mechanism linked to exact product/profile/compiler')
        product_path = 'builds/' + label + '-full/manifest.json'
        check(e.receipt(binding['product_manifest']) == e.read(product_path)
              and binding['product_manifest']['path'] == str(e.remote / product_path),
              'separate receipt binds untouched original product manifest')
        check(binding['native_library_at_link'] == product['libraries']['nazo_state'], 'native library link-time identity')
        check(set(binding['source_files']) == set(frozen['supplement_files']), 'complete supplemental transitive source set')
        for name, record in binding['source_files'].items():
            source = e.receipt(record)
            check(record['path'] == str(e.remote / ('harness/tools/redis_compat/pr158_session_g/' + name))
                  and frozen['supplement_files'][name] == {'bytes': len(source), 'sha256': sha(source)},
                  'same exact supplemental source bytes in both arms')
        compiler = binding['compiler_command']
        check(compiler[-3:] == [str(e.remote / 'harness/tools/redis_compat/pr158_session_g/cow_mechanism.rs'),
                               '-o', binding['binary']['path']] and '--edition=2024' in compiler,
              'actual supplemental source/output link command')
        for setting in ('opt-level=3', 'lto=off', 'codegen-units=128', 'debuginfo=0'):
            check(setting in compiler, 'supplement optimized profile: ' + setting)
        check('nazo_state=' + product['libraries']['nazo_state']['path'] in compiler,
              'actual native first-party library linkage')
        compile_rows = [(name, row) for name, row in commands.items() if name.endswith('-compile-mechanism-' + label + '/result.json')]
        check(len(compile_rows) == 1 and compile_rows[0][1]['complete'] and compile_rows[0][1]['returncode'] == 0
              and compile_rows[0][1]['argv'] == compiler, 'one successful original supplemental compile command')
        body = e.elf(binding['binary'], label + '/mechanism-driver')
        recorded = result['mechanism_builds'][label]
        check(recorded['manifest'] == str(e.remote / path) and e.receipt(recorded) == raw,
              'controller supplemental manifest receipt')
        tests = [(name, row) for name, row in commands.items() if name.endswith('-mechanism-correctness-' + label + '/result.json')]
        test = tests[0][1] if len(tests) == 1 else None
        correct = bool(test and test.get('complete') and test.get('returncode') == 0)
        if correct:
            check(test['argv'] == [binding['binary']['path'], 'self-test'], 'actual self-test executable binding')
            check(json.loads(e.receipt(test['stdout'])) == {'supplement_correctness': True,
                  'complete_state_checks': 264, 'not_performance': True}, 'real per-arm 264-state self-test receipt')
            check(datetime.fromisoformat(compile_rows[0][1]['finished']) <= datetime.fromisoformat(test['started']),
                  'real self-test follows its completed link')
        if result.get('complete') or any(stage['name'].startswith(('aa-', 'ab-')) for stage in result['stages']):
            check(correct, 'both supplemental correctness gates precede any performance observation')
        verified[label] = binding
        receipts.append({'label': label, 'binding_sha256': sha(raw), 'body': body,
                         'self_test_passed': correct, 'self_test_checks': 264 if correct else 0,
                         'self_test_command': tests[0][0] if tests else None})
    if result.get('complete') or any(stage['name'].startswith(('aa-', 'ab-')) for stage in result['stages']):
        check(set(verified) == set(PRODUCTS) and all(item['self_test_passed'] for item in receipts),
              'two real product-linked supplemental self-tests completed before timing')
    return verified, receipts


def check_mechanism_row(e, row, plan, frozen, binding, phase):
    workload = row['workload']
    native = workload == 'topk-cow-wide-borrowed'
    check(workload in ('topk-cow-wide-borrowed', 'topk-cow-direct-owned'), 'declared mechanism workload')
    surface, width = ('mechanism-native', 256) if native else ('mechanism-owned', 1)
    expected_fixture = {'fixture_k': 1, 'fixture_width': width, 'fixture_depth': 4,
        'fixture_decay_bits': 0x3feccccccccccccd, 'fixture_count': 100000,
        'fixture_amount': 1, 'fixture_seed': 0x0123456789abcdef}
    check(all(row[key] == value for key, value in expected_fixture.items()), 'every actual mechanism fixture and seed field')
    check(row['surface'] == surface and row['mode'] == 'memory' and row['source'] == binding['source']
          and row['profile'] == PROFILE and not row['debug_assertions'], 'mechanism exact source and scope')
    check(row['not_end_to_end_service'] is (not native) and row['operation'] ==
          ('native_sketch_update' if native else 'direct_owned_topk_add'), 'Native complete Put versus retained owned add')
    fixture = frozen['mechanism_fixture']
    check(row['measurement_scope'] == fixture['timed_unit'][workload] and row['cpu_scope'] == fixture['cpu_scope']
          and row['memory_scope'] == fixture['memory_scope'], 'explicit operation CPU and memory scope')
    record = plan['manifests'][row['role']]
    check(row['mechanism_manifest'] == record['path'] and row['mechanism_manifest_sha256'] == record['sha256'],
          'row original supplemental manifest identity')
    check(row['supplement_source_files'] == binding['source_files']
          and row['driver_sha256'] == binding['binary']['sha256'], 'row immutable common supplement/actual ELF')
    milliseconds = 1000 if phase == 'aa' else 3000
    check(row['command'] == [binding['binary']['path'], workload, str(milliseconds)], 'actual mechanism invocation unit/window')
    samples = row['samples']
    check(isinstance(samples, int) and not isinstance(samples, bool) and 0 < samples <= 100000000,
          'mechanism successful operation count')
    check(row['batch_commands'] == 1 and row['commands'] == row['primary_commands'] == samples
          and row['completed_batches'] == samples + 4, 'exact complete-operation and warmup denominators')
    check(math.isfinite(row['seconds']) and row['seconds'] > 0, 'actual positive mechanism elapsed interval')
    check(row['minimum_samples_met'] == (samples >= 1000)
          and row['time_target_met'] == (row['seconds'] >= milliseconds / 1000)
          and row['p99_reportable'] == (samples >= 1000 and not row['debug_assertions']), 'raw mechanism sample/time gates')
    check(row['cpu_total_ns'] == row['process_sample_after']['cpu_ns'] - row['process_sample_before']['cpu_ns'] >= 0,
          'mechanism process CPU delta excludes post-finish oracle by frozen barrier code')
    for key in ('commands_per_second', 'primary_commands_per_second'):
        close(row[key], samples / row['seconds'], 'independent mechanism throughput')
    for key in ('cpu_ns_per_command', 'cpu_ns_per_primary_command'):
        close(row[key], row['cpu_total_ns'] / samples, 'independent mechanism CPU per operation')
    for key in ('rss_kib', 'pss_kib', 'peak_rss_kib'):
        check(row[key] == row['process_sample_after'][key], 'mechanism process memory accounting')
    check(row['reopen'] is None and row['wal_file_bytes'] is None, 'memory diagnostics claim no persistence reopen')
    check(row['final_state_verified'] is True, 'immutable successful driver verifies every eviction reply and full parent replay')
    actual = e.receipt(row['final_actual']); expected = e.receipt(row['final_expected'])
    analytical = fixture_bytes(width, row['completed_batches'])
    check(actual == expected == analytical and len(actual) == row['final_encoded_bytes'],
          'complete actual/parent-replayed/independently constructed final encoded state equality')
    initial_actual = e.read(e.local(row['final_actual']['path'] + '.initial'))
    initial_expected = e.read(e.local(row['final_expected']['path'] + '.initial'))
    check(initial_actual == initial_expected == fixture_bytes(width, 0), 'complete initial bytes and exact seed independently checked')
    check(actual[:22] == initial_actual[:22] and actual[30:] == initial_actual[30:],
          'all non-RNG header, resident bucket, heap, count and item bytes unchanged')
    random = struct.unpack_from('<Q', actual, 22)[0]
    check(random == (0x0123456789abcdef + 4 * row['completed_batches'] * 0x9e3779b97f4a7c15) & ((1 << 64) - 1),
          'full 64-bit RNG wrapping continuation including warmup')
    histogram = check_histogram(e, row)
    directory = PurePosixPath(e.local(row['histogram'])).parent
    check(e.json(directory / 'result.json') == row, 'complete original supplemental row duplicate')
    check(not any(str(directory / name) in e.names for name in ('failure.json', 'final-actual.bin.warmup', 'final-expected.bin.warmup')),
          'successful mechanism observation cannot hide a preserved warmup or operation failure')
    return {'complete_encoded_bytes': len(actual), 'initial_sha256': sha(initial_actual),
            'final_sha256': sha(actual), 'rng_state_hex': f'{random:016x}',
            'replayed_operations_including_warmup': row['completed_batches'], 'histogram': histogram,
            'oracle': 'all bytes independently constructed; parent replay file exact; successful frozen driver guards every reply',
            'scope': 'real Native open/add/full Put' if native else 'retained owned add only'}


def finish_comparison_stage(e, path, recorded, rows, base):
    computed = recompute(rows)
    summary = e.json(path / 'summary.json')
    check(len(summary) == 1, 'one supplemental summary')
    summary = summary[0]
    for key in ('ratios', 'paired_medians', 'blocks', 'all_sample_and_time_gates_met', 'all_p99_reportable'):
        check(summary[key] == computed[key], 'supplement independent raw math: ' + key)
    check(summary['all_pairs_complete'], 'supplement complete raw pairs')
    for metric in METRICS:
        check(summary['metric_attribution'][metric] == ('unknown' if computed['paired_medians'][metric] is None else 'known'),
              'supplement unknown values not discarded')
    check(recorded['valid'] == computed['valid'], 'supplement original stage validity')
    if base['kind'] == 'AA':
        check(recorded['passed'] == computed['aa_passed'] and recorded['failed_metrics'] == computed['aa_failed_metrics'],
              'supplement original AA gate')
    independent = json.loads(e.receipt(recorded['independent_gate']))
    check(recorded['independent_gate_status'] == 'verified' and independent['pairs'] == list(range(6))
          and independent['ratios'] == computed['ratios'] and independent['medians'] == computed['paired_medians']
          and independent['valid'] == computed['valid'] and independent['failed_aa_metrics'] == computed['aa_failed_metrics'],
          'supplement controller gate independently reproduced')
    regressions = []
    if base['kind'] == 'AB' and computed['valid']:
        regressions = [metric for metric in BOUNDS if
            (computed['paired_medians'][metric] < BOUNDS[metric][0] if metric == 'commands_per_second'
             else computed['paired_medians'][metric] > BOUNDS[metric][1])]
    return {**base, 'status': 'verified_complete', 'valid': computed['valid'], 'recomputed': computed,
            'regressions_beyond_declared_tolerance': regressions}


def audit_mechanism_stage(e, path, stages, bindings, result, frozen):
    name = path.name; plan = e.json(path / 'plan.json'); arguments = plan['arguments']
    check(name in stages and name.startswith(('aa-', 'ab-')), 'declared mechanism comparison stage')
    recorded = stages[name]; shape = tuple(recorded[key] for key in ('surface', 'mode', 'workload'))
    check(shape in MECHANISMS and recorded['supplementary_mechanism']
          and recorded['not_end_to_end_service'] is (shape[0] == 'mechanism-owned'), 'exact mechanism stage scope')
    aa = name.startswith('aa-'); phase = 'aa' if aa else 'ab'
    check(arguments == {'phase': phase, 'cpus': [result['cpu_allocation']['server']], 'workload': shape[2]},
          'fixed supplemental CPU/window/workload contract')
    check(plan['schema'] == 'pr158.session-g.topk-cow.mechanism-plan.v1' and plan['supplemental_only'],
          'separate supplemental original plan')
    basepath = 'harness/tools/redis_compat/pr158_session_g/'
    check(plan['contract_sha256'] == sha(e.read(basepath + 'cow-contract.json'))
          and plan['runner_sha256'] == sha(e.read(basepath + 'cow_mechanism.py'))
          and plan['shared_runner_sha256'] == sha(e.read(basepath + 'run.py'))
          and plan['helper_sha256'] == sha(e.read('harness/tools/redis_compat/pr158_performance/run.py')),
          'complete actual supplemental/common process source linkage')
    schedule = [[block, role, list(shape)] for block, pair in enumerate(ORDER) for role in pair]
    check(plan['schedule'] == schedule and set(plan['bindings']) == set(plan['manifests']) == {'control', 'candidate'},
          'six balanced common-seed supplemental pairs')
    for role in ('control', 'candidate'):
        label = 'baseline' if role == 'control' or aa else 'topk-cow'
        binding = bindings[label]
        check(plan['bindings'][role] == binding and json.loads(e.receipt(plan['manifests'][role])) == binding,
              'AA baseline/baseline or AB exact baseline/candidate supplemental binding')
    raw = e.read(path / 'runs.jsonl'); rows = [json.loads(line) for line in raw.splitlines()]
    check(len(rows) <= 12, 'no extra supplemental observation')
    states = []
    for row, scheduled in zip(rows, schedule):
        check([row['block'], row['role'], [row[key] for key in ('surface', 'mode', 'workload')]] == scheduled,
              'supplement raw temporal schedule')
        states.append(check_mechanism_row(e, row, plan, frozen, plan['bindings'][row['role']], phase))
    base = {'name': name, 'kind': 'AA' if aa else 'AB', 'surface': shape[0], 'mode': shape[1], 'workload': shape[2],
            'raw_rows': len(rows), 'expected_rows': 12, 'raw_sha256': sha(raw), 'reopen_groups': {},
            'complete_state_checks': states, 'regressions_beyond_declared_tolerance': [],
            'not_end_to_end_service': shape[0] == 'mechanism-owned'}
    if len(rows) < 12 or str(path / 'summary.json') not in e.names:
        check(not result.get('complete'), 'complete screen cannot contain partial mechanism rows')
        return {**base, 'status': 'incomplete_verified_prefix', 'valid': False, 'recomputed': None,
                'qualification': 'Every available full observation is checked; missing observations stay missing.'}
    return finish_comparison_stage(e, path, recorded, rows, base)


def stage_name(kind, shape):
    return '-'.join([kind, 'topk-cow', *shape])


def evaluate_cells(shapes, index, stages, require_finished=False):
    invalid, adverse, unresolved, negative, inconclusive = [], [], [], [], []
    all_finished = True
    for shape in shapes:
        aa_name, ab_name = stage_name('aa', shape), stage_name('ab', shape)
        aa, ab = index.get(('AA', *shape)), index.get(('AB', *shape))
        aa_complete = bool(aa and aa['status'] == 'verified_complete')
        if not aa_complete:
            invalid.append(ab_name)
            unresolved.append({'cell': list(shape), 'reason': 'unexecuted_or_incomplete_AA'})
            all_finished = False
            check(not require_finished, 'completed phase missing complete raw AA: ' + aa_name)
            check(ab is None, 'no AB observation before a complete AA')
            continue
        if not aa['recomputed']['aa_passed']:
            inconclusive.append(aa_name)
            check(ab is None, 'failed/unknown AA authorizes no AB observations')
            skipped = stages.get(ab_name)
            if skipped is not None:
                check(skipped['skipped'] and skipped['summary'] is None and not skipped['valid']
                      and skipped['aa_stage'] == aa_name, 'explicit cell-specific skipped AB')
            else:
                all_finished = False
                check(not require_finished, 'completed phase must retain skipped AB declaration')
            invalid.append(ab_name)
            unresolved.append({'cell': list(shape), 'reason': 'invalid_or_noisy_AA',
                'failed_metrics': aa['recomputed']['aa_failed_metrics'],
                'aa_paired_medians': aa['recomputed']['paired_medians']})
            continue
        if not ab or ab['status'] != 'verified_complete':
            invalid.append(ab_name)
            unresolved.append({'cell': list(shape), 'reason': 'unexecuted_or_incomplete_AB'})
            all_finished = False
            check(not require_finished, 'completed phase lacks complete AB after valid AA: ' + ab_name)
            continue
        check(not stages.get(ab_name, {}).get('skipped'), 'measured complete AB cannot also be declared skipped')
        if not ab['valid']:
            inconclusive.append(ab_name); invalid.append(ab_name)
            unresolved.append({'cell': list(shape), 'reason': 'invalid_AB',
                'ab_paired_medians': ab['recomputed']['paired_medians']})
        elif ab['regressions_beyond_declared_tolerance']:
            metrics = ab['regressions_beyond_declared_tolerance']
            adverse.append({'stage': ab_name, 'metrics': metrics})
            negative.append({'cell': list(shape), 'metrics': metrics,
                'paired_medians': ab['recomputed']['paired_medians'],
                'ratios': ab['recomputed']['ratios'], 'absolute_medians': ab['recomputed']['absolute_medians']})
    assessment = {'invalid_or_unresolved': invalid, 'valid_adverse_cells': adverse,
                  'all_valid_and_no_adverse': not invalid and not adverse, 'automatic_acceptance': False}
    return {'assessment': assessment, 'all_finished': all_finished, 'unresolved': unresolved,
            'negative': negative, 'inconclusive': inconclusive}


def independently_screen(evaluation, index):
    primary = index.get(('AB', *MECHANISMS[0]))
    medians = primary['recomputed']['paired_medians'] if primary and primary['valid'] else None
    win = bool(medians and (medians['commands_per_second'] > 1.05 or medians['cpu_ns_per_command'] < .95
                           or medians['p99_us'] < .85))
    assessment = evaluation['assessment']
    allowed = bool(evaluation['all_finished'] and assessment['all_valid_and_no_adverse'] and win)
    return {**assessment, 'mechanism_primary_win': win, 'continue_to_preregistered_28': allowed,
        'reason': 'screen_gate_passed' if allowed else 'critical_unknown_or_valid_regression'
                  if not assessment['all_valid_and_no_adverse'] else 'borrowed_mechanism_benefit_not_established',
        'ten_cells_are_not_final_acceptance': True}


def read_commands(e):
    commands, failures = {}, []
    previous = None
    directories = {str(PurePosixPath(name).parent) for name in e.names if name.startswith('commands/')
                   and PurePosixPath(name).name in ('command.json', 'result.json')}
    for directory in sorted(directories):
        start_name, name = directory + '/command.json', directory + '/result.json'
        original = e.json(start_name) if start_name in e.names else None
        row = e.json(name) if name in e.names else None
        if original is None or row is None:
            present = row if row is not None else original
            observed = {**present, 'complete': False, 'returncode': present.get('returncode') if row else None,
                '_audit_evidence_status': 'result_without_start' if original is None else 'start_without_result',
                '_missing_original_member': start_name if original is None else name,
                '_available_output_members': [directory + '/' + channel for channel in ('stdout', 'stderr')
                                              if directory + '/' + channel in e.names]}
            # Missing finish/elapsed values remain absent; no completion time
            # or successful status is fabricated for a killed writer/process.
            commands[name] = observed; failures.append(name); previous = None
            continue
        commands[name] = row
        for key in ('argv', 'cwd', 'started', 'timeout_seconds'):
            check(row[key] == original[key], 'original command identity retained: ' + key)
        check(original['complete'] is False, 'pre-execution command receipt remains unchanged')
        start, finish = datetime.fromisoformat(row['started']), datetime.fromisoformat(row['finished'])
        check(start <= finish and row['elapsed_seconds'] >= 0 and 0 < row['timeout_seconds'] <= 6600,
              'command original timing/budget receipt')
        if previous is not None:
            check(previous <= start, 'hosted controller child commands are serial')
        previous = finish
        for channel in ('stdout', 'stderr'):
            e.receipt(row[channel])
        if not row.get('complete') or row.get('returncode') != 0:
            failures.append(name)
    return commands, failures


def check_cpu_roles(result):
    allocation = result['cpu_allocation']
    check(allocation['server'] != allocation['client'] and allocation['server_reactors'] == 1,
          'distinct server/client CPU representatives and one reactor')
    groups = []
    for notation, representative in allocation['topology'].items():
        cpus = set()
        for span in notation.split(','):
            ends = list(map(int, span.split('-')))
            check(len(ends) in (1, 2) and ends[0] >= 0, 'reported CPU sibling set notation')
            cpus.update(range(ends[0], ends[-1] + 1))
        check(representative in cpus, 'reported CPU representative belongs to its sibling set')
        groups.append(cpus)
    chosen = [[group for group in groups if cpu in group] for cpu in (allocation['server'], allocation['client'])]
    check(all(len(rows) == 1 for rows in chosen) and not chosen[0][0] & chosen[1][0],
          'reported server/client physical sibling groups are disjoint')
    return {'allocation': allocation, 'reported_sibling_groups_disjoint': True,
            'physical_host_exclusivity': False}


def check_review_binding(e, frozen):
    base = 'harness/tools/redis_compat/pr158_session_g/'
    check(len(frozen['static_reviews']) == 2 and len({row['reviewer'] for row in frozen['static_reviews']}) == 2
          and all(row['status'] == 'complete_no_static_blocker' for row in frozen['static_reviews']),
          'two genuine recorded static review roles are bound')
    expected_names = {'cow_cloud.py', 'cow_preflight.py', 'cow_mechanism.py', 'cow_mechanism.rs',
                      'cow_oracle.rs', 'cow_parent_6f3.rs'}
    check(set(frozen['static_review_sources']) == expected_names, 'complete reviewed runtime source set')
    for name, expected in frozen['static_review_sources'].items():
        raw = e.read(base + name)
        check(expected == {'sha256': sha(raw), 'bytes': len(raw)}, 'exact reviewed runtime bytes')
    members = [name for name in e.members if name.endswith('pr158-session-g-topk-cow-preflight.json')]
    check(len(members) == 1, 'actual hosted preflight receipt is present once')
    preflight = json.loads(e.raw_member(members[0]))
    check(preflight['passed'] and preflight['execution_enabled'] and not preflight['product_executed']
          and preflight['candidate'] == PRODUCTS['topk-cow']
          and preflight['contract_sha256'] == sha(e.read(base + 'cow-contract.json'))
          and all(row['passed'] for row in preflight['checks']), 'actual enabled hosted pure preflight passed')
    return {'preflight_checks': len(preflight['checks']), 'preflight_member': members[0],
            'reviews': frozen['static_reviews'], 'offline_CI_API_requeried': False}


def audit(args):
    e = Evidence(args.artifact, args.artifact_sha256, args.artifact_bytes)
    declaration, result = e.json('declaration.json'), e.json('result.json')
    check(declaration['aa_bounds_inclusive'] == BOUNDS and declaration['pairs'] == 6
          and declaration['seed'] == 15807 and declaration['schedule_per_cell'] == ORDER
          and declaration['window_ms'] == {'aa': 1000, 'ab': 3000}, 'frozen six-pair AA/AB measurement contract')
    for key, cells in (('screen_common_cells_in_order', SCREEN_COMMON), ('mechanism_cells_in_order', MECHANISMS),
                       ('complete_service_cells_in_order', SERVICE_CELLS), ('conditional_continuation_cells_in_order', REMAINDER)):
        check(declaration[key] == [list(shape) for shape in cells], 'exact preregistered roster: ' + key)
    check(result['phase'] == PHASE and result['automatic_acceptance'] is False, 'actual staged phase forbids automatic adoption')
    commands, command_failures = read_commands(e)
    builds, registry, sources, protected, frozen = check_sources(e, declaration, result, args.study_sha, args.repo)
    reviews = check_review_binding(e, frozen)
    cpu_roles = check_cpu_roles(result)
    bindings, self_tests = check_mechanism_builds(e, builds, result, frozen, commands)
    if result.get('complete'):
        check(not command_failures, 'complete study has no unsuccessful controller command')
    stages = {stage['name']: stage for stage in result['stages']}
    check(len(stages) == len(result['stages']), 'no duplicate controller stages')
    timed_commands = [row for name, row in commands.items() if
                      any(name.endswith('-' + stage + '/result.json') for stage in stages if stage.startswith(('aa-', 'ab-')))]
    first_timed = None
    if timed_commands:
        first_timed = min(datetime.fromisoformat(row['started']) for row in timed_commands)
        check(len(self_tests) == 2 and all(item['self_test_passed'] for item in self_tests),
              'two real supplemental correctness gates are available before timing')
        for item in self_tests:
            check(datetime.fromisoformat(commands[item['self_test_command']]['finished']) <= first_timed,
                  'both actual 264-state self-tests precede first performance command')
    cells, verification_errors, counts, index = [], [], Counter(), {}
    for name in sorted(n for n in e.names if n.startswith('runs/') and n.endswith('/runs.jsonl')):
        path = PurePosixPath(name).parent
        try:
            if stages[path.name]['surface'].startswith('mechanism-'):
                cell = audit_mechanism_stage(e, path, stages, bindings, result, frozen)
            else:
                cell = audit_common_stage(e, path, stages, builds, registry, result)
            cells.append(cell)
            identity = (cell['kind'], cell['surface'], cell['mode'], cell['workload'])
            if cell['kind'] != 'smoke':
                check(identity not in index, 'each comparison cell is measured at most once')
                index[identity] = cell
            counts[cell['kind'] + '_cells'] += 1; counts[cell['kind'] + '_rows'] += cell['raw_rows']
            counts['all_rows'] += cell['raw_rows']
        except (AssertionError, KeyError, ValueError, TypeError) as error:
            raw = e.read(name)
            verification_errors.append({'stage': path.name, 'type': type(error).__name__, 'error': str(error),
                                        'raw_sha256': sha(raw), 'raw_bytes': len(raw)})
    screen_evaluation = evaluate_cells(SCREEN, index, stages,
        require_finished=bool(result.get('screen_complete') and not verification_errors))
    screen = independently_screen(screen_evaluation, index)
    continuation = result.get('continuation', {})
    triggered = continuation.get('triggered', False)
    if result.get('screen_complete') and not verification_errors:
        check(result['screen'] == screen, 'entire controller screen decision independently reconstructed from raw rows')
    if triggered:
        check(result.get('screen_complete') and screen['continue_to_preregistered_28'],
              'actual continuation has complete independent ten-cell authorization')
        check(continuation['same_binaries'] and continuation['no_reruns']
              and continuation['common_screen_observations_reused'] == [stage_name('ab', shape) for shape in SCREEN_COMMON],
              'original eight common observations reused with exact original ELF bindings')
    else:
        check(not any(tuple(stage.get(key) for key in ('surface', 'mode', 'workload')) in REMAINDER
                      for name, stage in stages.items() if name.startswith(('aa-', 'ab-'))),
              'no untriggered conditional comparison stage or implicit expansion')
        if result.get('complete') and not verification_errors:
            check(result.get('screen_complete') and not screen['continue_to_preregistered_28']
                  and result['status'] == 'screen_complete_HOLD_continuation_not_triggered'
                  and not result['full_service_complete'] and continuation['triggered'] is False
                  and continuation['reason'] == screen['reason']
                  and continuation['not_executed_cells'] == [list(shape) for shape in REMAINDER],
                  'complete screen HOLD preserves all unauthorized/unexecuted 28 cells')
    authorized = SCREEN + (REMAINDER if triggered else [])
    expected_stage_order = [stage_name(kind, shape) for shape in authorized for kind in ('aa', 'ab')]
    actual_stage_order = [stage['name'] for stage in result['stages'] if stage['name'].startswith(('aa-', 'ab-'))]
    check(actual_stage_order == expected_stage_order[:len(actual_stage_order)], 'actual no-rerun causal stage order')
    if result.get('complete'):
        check(actual_stage_order == expected_stage_order, 'completed authorized roster includes all AA/skipped or measured AB stages')
    evaluation = evaluate_cells(SCREEN_COMMON + REMAINDER + MECHANISMS if triggered else SCREEN,
        index, stages, require_finished=bool(result.get('complete') and not verification_errors))
    if result.get('full_service_complete') and not verification_errors:
        check(triggered and result['final_review'] == evaluation['assessment'], 'all 36 common plus two mechanism final assessment')
        expected_status = ('full_study_complete_for_independent_review' if evaluation['assessment']['all_valid_and_no_adverse']
                           else 'full_study_complete_HOLD')
        check(result.get('complete') and result['status'] == expected_status, 'exact full-study termination status')
    if result.get('complete') and triggered:
        check(result.get('full_service_complete'), 'triggered completed study includes every authorized remainder cell')
    if result.get('complete') and not verification_errors:
        check({entry['stage'] for entry in result['inconclusive_cells']} == set(evaluation['inconclusive']),
              'all noisy/unknown/invalid AA and AB records retained')
        check(counts['AA_cells'] == (38 if triggered else 10)
              and counts['smoke_cells'] == 24 and counts['smoke_rows'] == 48, 'complete authorized panel and both smoke controls')
    finished = {stage['name'] for stage in result['stages'] if stage.get('skipped') or
                stage.get('complete') and stage.get('independent_gate_status') == 'verified'}
    declared_order = [stage_name(kind, shape) for shape in
                      SCREEN_COMMON + (REMAINDER if triggered else []) + MECHANISMS for kind in ('aa', 'ab')]
    uncompleted = [name for name in declared_order if name not in finished]
    check(result['uncompleted_authorized_stages'] == uncompleted,
          'all unfinished authorized stages explicitly preserved in declared order')
    generic = [name for name in e.names if name.startswith('durability/') and name.endswith('/report.json')]
    durability = check_durability(e, builds, bool(result.get('complete'))) if generic or result.get('complete') else []
    check_durability_commands(e, builds, commands, result, first_timed, durability)
    unresolved = list(evaluation['unresolved'])
    if len(durability) != 12:
        unresolved.append({'scope': 'generic_durability', 'reason': 'both complete full-arm reports not available',
                           'available_reports': sorted(generic)})
    if not result.get('complete'):
        unresolved.append({'scope': 'study', 'reason': 'controller did not complete its authorized phase'})
    if not triggered:
        unresolved.append({'scope': 'remaining_28', 'reason': 'frozen screen did not authorize continuation',
                           'unexecuted_cells': [list(shape) for shape in REMAINDER]})
    elf = e.finish_elf_index(result, bool(result.get('complete')))
    crc = e.finish_all_member_crc()
    reopens = Counter()
    for cell in cells:
        reopens.update(cell['reopen_groups'])
    failures = [{'path': name, 'record': e.json(name)} for name in sorted(e.names) if name.endswith('/failure.json')]
    if result.get('complete'):
        check(not failures, 'complete successful measurement roster hides no functional failure record')
    eligible = bool(result.get('complete') and result.get('full_service_complete') and triggered
                    and screen['continue_to_preregistered_28'] and not unresolved
                    and not evaluation['negative'] and not verification_errors and not command_failures and not failures)
    return {'schema': 'pr158.session-g.topk-cow.offline-review.v1', 'audit_verified': not verification_errors,
        'study_complete': bool(result.get('complete')), 'full_service_complete': bool(result.get('full_service_complete')),
        'study_status': result['status'], 'candidate_accepted': False, 'eligible_for_independent_review': eligible,
        'decision': 'eligible for independent source/integration review; not automatic acceptance' if eligible
                    else 'hold: screen or complete-service evidence is adverse, unresolved, incomplete or unauthorized',
        'artifact': {'run_id': args.run_id, 'artifact_id': args.artifact_id, 'sha256': args.artifact_sha256,
                     'bytes': args.artifact_bytes, 'path': str(args.artifact)},
        'study_sha': args.study_sha, 'products': PRODUCTS, 'source_records': sources,
        'source_v1_unchanged_objects': protected, 'review_binding': reviews, 'CPU_roles': cpu_roles,
        'command_receipts': [{'path': name, 'complete': row['complete'], 'returncode': row['returncode'],
                              'evidence_status': row.get('_audit_evidence_status', 'original_start_and_result'),
                              'missing_member': row.get('_missing_original_member')}
                             for name, row in commands.items()], 'command_failures': command_failures,
        'supplement_correctness': self_tests, 'actual_ELF_evidence': elf, 'original_artifact_CRC': crc,
        'functional_failures': failures, 'verification_errors': verification_errors, 'counts': dict(counts),
        'cells': cells, 'independent_screen': screen, 'continuation_triggered': triggered,
        'negative_cells': evaluation['negative'], 'unresolved': unresolved,
        'uncompleted_authorized_stages': uncompleted, 'persistent_measurement_rows': sum(reopens.values()),
        'reopen_groups': dict(reopens), 'untimed_generic_durability_controls': durability,
        'scope': {'ordinary_TopK': 'per-operation eviction replies and final owner/intruder counts; not full encoded RNG bytes per measured window',
                  'supplement_Native': 'real Native open/add/full encoded Put; complete bytes, parent replay and independently derived RNG',
                  'supplement_owned': 'retained fully owned TopK add only; no Native/persistence/TCP cost claim',
                  'supplement_eviction': 'successful exact immutable driver asserts every reply; no per-operation reply trace was emitted',
                  'CPU_TCP': 'server process only; client CPU not measured',
                  'CPU_supplement': 'driver process loop/clock/histogram included; post-finish full oracle replay excluded',
                  'P99': 'complete declared operation or batch, exact nearest-rank histogram upper bound',
                  'physical_host_exclusivity': False, 'power_loss_proof': False, 'old_artifacts_loaded': False},
        'helper_provenance': HELPER_PROVENANCE}


def self_check():
    exercised = []
    check(len(SERVICE_CELLS) == len(set(SERVICE_CELLS)) == 36 and len(SCREEN_COMMON) == 8
          and len(REMAINDER) == 28 and not set(SCREEN_COMMON) & set(REMAINDER)
          and set(SCREEN_COMMON + REMAINDER) == set(SERVICE_CELLS) and len(SCREEN) == 10,
          'exact independent 8 plus 28 service roster and two diagnostic scopes')
    check(len(ORDER) == 6 and sum(pair[0] == 'control' for pair in ORDER) == 3, 'balanced six paired orders')
    exercised.append('exact 10 screen and conditional 28 roster with six balanced pairs')
    old, new = b'a' * 40, b'b' * 40
    full = b'diff --git a/f b/f\nindex ' + old + b'..' + new + b' 100644\n-old\n+new\n'
    abbreviated = full.replace(old, old[:7]).replace(new, new[:8])
    patch_equivalent(abbreviated, full)
    def rejected(function, *arguments):
        try:
            function(*arguments)
        except (AssertionError, KeyError, ValueError):
            return True
        return False
    check(rejected(patch_equivalent, abbreviated.replace(b'+new', b'+wrong'), full), 'patch corruption rejected')
    exercised.append('exact patch equivalence including abbreviated Git indices and corruption rejection')
    rows = [{'block': block, 'role': role, 'minimum_samples_met': True, 'time_target_met': True,
             'p99_reportable': True, **{metric: 100.0 for metric in METRICS}}
            for block in range(6) for role in ('control', 'candidate')]
    plain = recompute(rows); check(plain['valid'] and plain['aa_passed'], 'synthetic equal complete pairs')
    for value in (0, None, -1, float('inf')):
        altered = copy.deepcopy(rows); altered[0]['cpu_ns_per_command'] = value
        computed = recompute(altered)
        check(not computed['valid'] and computed['paired_medians']['cpu_ns_per_command'] is None
              and len(computed['ratios']['cpu_ns_per_command']) == 6, 'all unknown/negative raw pairs retained')
    altered = copy.deepcopy(rows)
    for row in altered:
        if row['role'] == 'candidate': row['cpu_ns_per_command'] = 106
    computed = recompute(altered)
    check(computed['valid'] and not computed['aa_passed'] and computed['aa_failed_metrics'] == ['cpu_ns_per_command'],
          'valid negative CPU never dropped')
    exercised.append('independent pair medians, negative CPU and all unknown forms without pair deletion')
    plan = {'arguments': {'points': None, 'max_samples': 100000000, 'max_wal_mib': 512, 'warmup_batches': 4}}
    for workload, setup, batch, cap in (
        ('kv-get', 8192, 0, 100000000), ('kv-set', 1048576, 256, 2093052),
        ('topk-collision-high', 1048576, 512, 1046524), ('topk-collision-small', 12384, 4128, 130048),
        ('topk-matched', 36864, 12288, 43683), ('topk-decay-one', 12384, 8256, 65022)):
        row = {'workload': workload, 'mode': 'write', 'wal_setup_bound': setup,
               'wal_bound_per_batch': batch, 'maximum_samples': cap, 'samples': 1000}
        check_wal_formula(row, plan)
        row['wal_bound_per_batch'] += 1
        check(rejected(check_wal_formula, row, plan), 'changed WAL formula cannot be accepted')
    exercised.append('six ordinary source-v1 setup/batch/cap values and changed-bound counterexamples')
    index, stages = {}, {}
    for shape in SCREEN:
        for kind in ('AA', 'AB'):
            computed = copy.deepcopy(plain)
            if kind == 'AB' and shape == MECHANISMS[0]:
                computed['paired_medians']['commands_per_second'] = 1.1
            name = stage_name(kind.lower(), shape)
            index[kind, *shape] = {'name': name, 'kind': kind, 'status': 'verified_complete', 'valid': True,
                'recomputed': computed, 'regressions_beyond_declared_tolerance': []}
            stages[name] = {'name': name}
    evaluation = evaluate_cells(SCREEN, index, stages, True)
    gate = independently_screen(evaluation, index)
    check(gate['continue_to_preregistered_28'] and not gate['automatic_acceptance'], 'ten-cell success only authorizes remainder')
    for metric in BOUNDS:
        changed = copy.deepcopy(index)
        changed['AB', *MECHANISMS[1]]['regressions_beyond_declared_tolerance'] = [metric]
        evaluated = evaluate_cells(SCREEN, changed, stages, True)
        check(not independently_screen(evaluated, changed)['continue_to_preregistered_28'] and evaluated['negative'],
              'owned or any other valid adverse result blocks continuation')
    changed = copy.deepcopy(index)
    changed['AB', *MECHANISMS[0]]['recomputed']['paired_medians']['commands_per_second'] = 1.0
    changed['AB', *MECHANISMS[1]]['recomputed']['paired_medians']['commands_per_second'] = 2.0
    check(not independently_screen(evaluate_cells(SCREEN, changed, stages, True), changed)['continue_to_preregistered_28'],
          'owned diagnostic win cannot replace borrowed primary mechanism benefit')
    changed, skipped = copy.deepcopy(index), copy.deepcopy(stages)
    shape = SCREEN_COMMON[0]; del changed['AB', *shape]
    changed['AA', *shape]['recomputed']['aa_passed'] = False
    changed['AA', *shape]['recomputed']['aa_failed_metrics'] = ['cpu_ns_per_command']
    skipped[stage_name('ab', shape)] = {'skipped': True, 'summary': None, 'valid': False,
                                       'aa_stage': stage_name('aa', shape)}
    evaluated = evaluate_cells(SCREEN, changed, skipped, True)
    check(evaluated['all_finished'] and evaluated['unresolved']
          and not independently_screen(evaluated, changed)['continue_to_preregistered_28'],
          'complete screen with failed AA is legitimate HOLD, not authorized 28')
    check(rejected(evaluate_cells, SCREEN, index, skipped, True),
          'measured complete AB cannot be hidden behind a skipped declaration')
    exercised.append('screen PASS, every adverse metric, owned-only win and complete AA-unknown HOLD')

    class MemoryEvidence:
        remote = PurePosixPath('/synthetic-only')
        def __init__(self): self.files = {}
        @property
        def names(self): return set(self.files)
        def read(self, name): return self.files[str(name)]
        def json(self, name): return json.loads(self.read(name))
        def local(self, value): return str(PurePosixPath(value).relative_to(self.remote))
        def receipt(self, record):
            raw = self.read(self.local(record['path']))
            check(sha(raw) == record['sha256'] and len(raw) == record['bytes'], 'synthetic full receipt')
            return raw
        def put(self, name, raw):
            self.files[name] = raw
            return {'path': str(self.remote / name), 'sha256': sha(raw), 'bytes': len(raw)}
    incomplete = MemoryEvidence()
    start = {'argv': ['inert'], 'cwd': '/synthetic-only', 'started': '2026-12-11T00:00:00+00:00',
             'timeout_seconds': 10, 'complete': False}
    incomplete.put('commands/000-interrupted/command.json', json.dumps(start).encode())
    incomplete.put('commands/000-interrupted/stdout', b'partial output')
    commands, failed = read_commands(incomplete)
    pending = commands['commands/000-interrupted/result.json']
    check(failed == ['commands/000-interrupted/result.json'] and not pending['complete']
          and pending['returncode'] is None and 'finished' not in pending and 'elapsed_seconds' not in pending
          and pending['_audit_evidence_status'] == 'start_without_result', 'orphan original command remains explicitly unfinished without invented finish')
    # Build two completely synthetic source-bound correctness reports. These
    # files are only verifier fixtures and are never product or study results.
    durable = MemoryEvidence()
    helper = b'inert synthetic durability source identity'
    durable.put('harness/tools/redis_compat/pr158_session_g/durability.py', helper)
    builds = {label: {'source': {'head': label}, 'binaries': {role: {'path': '/synthetic-only/' + label + '/' + role}
               for role in ('native-driver', 'commands-driver', 'wire-driver')}} for label in PRODUCTS}
    report_names = {'baseline': 'durability/control-baseline/report.json', 'topk-cow': 'durability/topk-cow/report.json'}
    for label, report_name in report_names.items():
        report = {'passed': True, 'not_performance': True, 'power_loss_proof': False,
                  'manifest': builds[label], 'control_source_sha256': sha(helper), 'cases': []}
        for surface in ('native', 'commands', 'tcp'):
            for mode in ('write', 'sync'):
                case = {'surface': surface, 'mode': mode, 'passed': True, 'not_performance': True,
                        'snapshot_bytes_exact': True, 'rng_encoding_verified': surface == 'native',
                        'reopen_kind': 'server SIGKILL then reopen' if surface == 'tcp' else 'normal driver exit then reopen',
                        'invocations': []}
                role = 'wire-driver' if surface == 'tcp' else 'native-driver' if surface == 'native' else 'commands-driver'
                for phase in ('setup', 'verify'):
                    raw = (label + '-' + surface + '-' + mode + '-snapshot').encode()
                    value = {'durability_control': True, 'setup': phase == 'setup', 'not_performance': True,
                        'series_samples_verified': 17, 'topk_count_verified': 100039, 'kv_tail_verified': True}
                    invocation = {'phase': phase, 'exit_code': 0, 'result': value,
                        'stdout': json.dumps(value), 'stderr': '', 'snapshot_sha256': sha(raw), 'snapshot_bytes': len(raw),
                        'command': [builds[label]['binaries'][role]['path'], 'tcp' if surface == 'tcp' else mode,
                            '12345' if surface == 'tcp' else '/synthetic-only/storage', 'durability-' + phase, '0']}
                    durable.put(str(PurePosixPath(report_name).parent / (surface + '-' + mode) / (phase + '.snapshot')), raw)
                    case['invocations'].append(invocation)
                report['cases'].append(case)
        durable.put(report_name, json.dumps(report).encode())
    checked = check_durability(durable, builds)
    check(len(checked) == 12 and Counter(item['build'] for item in checked) == {'baseline': 6, 'topk-cow': 6},
          'two actual assigned arms each have six unique setup/verify controls')
    altered = copy.deepcopy(durable); report_name = report_names['topk-cow']; bad = altered.json(report_name)
    bad['manifest'] = builds['baseline']; altered.put(report_name, json.dumps(bad).encode())
    check(rejected(check_durability, altered, builds), 'duplicate same-arm durability cannot stand in for candidate')
    altered = copy.deepcopy(durable); bad = altered.json(report_name); bad['cases'][-1] = copy.deepcopy(bad['cases'][0])
    altered.put(report_name, json.dumps(bad).encode())
    check(rejected(check_durability, altered, builds), 'duplicate case cannot stand in for distinct mode/surface')
    altered = copy.deepcopy(durable); bad = altered.json(report_name)
    bad['cases'][0]['invocations'][1] = copy.deepcopy(bad['cases'][0]['invocations'][0])
    altered.put(report_name, json.dumps(bad).encode())
    check(rejected(check_durability, altered, builds), 'same setup repeated twice is not a persisted reopen')
    exercised.append('orphan start is incomplete; exact baseline/candidate, six unique cases and setup/verify durability counterexamples')
    check(fixture_fingerprint(b'', 0) == 0, 'empty MurmurHash2 base case')
    check(len(fixture_bytes(1, 0)) == 90 and len(fixture_bytes(256, 0)) == 8250, 'complete exact encoded byte lengths')
    check(struct.unpack_from('<Q', fixture_bytes(1, 1, (1 << 64) - 1), 22)[0] == 0x78dde6e5fd29f053,
          'independently fixed wrapping RNG test vector')
    for native in (True, False):
        e = MemoryEvidence(); width = 256 if native else 1
        workload = 'topk-cow-wide-borrowed' if native else 'topk-cow-direct-owned'
        actual = e.put('cell/final-actual.bin', fixture_bytes(width, 1004))
        expected = e.put('cell/final-expected.bin', fixture_bytes(width, 1004))
        e.put('cell/final-actual.bin.initial', fixture_bytes(width, 0))
        e.put('cell/final-expected.bin.initial', fixture_bytes(width, 0))
        hist = e.put('cell/histogram.txt', b'1023 1000\n')
        frozen = {'mechanism_fixture': {'timed_unit': {workload: 'synthetic scope'},
                                       'cpu_scope': 'synthetic cpu', 'memory_scope': 'synthetic memory'}}
        binding = {'source': {'head': 'synthetic'}, 'source_files': {},
                   'binary': {'path': '/synthetic-only/inert-not-executable', 'sha256': '0' * 64}}
        plan = {'manifests': {'control': {'path': '/synthetic-only/binding.json', 'sha256': '1' * 64}}}
        row = {'workload': workload, 'surface': 'mechanism-native' if native else 'mechanism-owned',
            'mode': 'memory', 'role': 'control', 'source': binding['source'], 'profile': PROFILE,
            'debug_assertions': False, 'not_end_to_end_service': not native,
            'operation': 'native_sketch_update' if native else 'direct_owned_topk_add',
            'measurement_scope': 'synthetic scope', 'cpu_scope': 'synthetic cpu', 'memory_scope': 'synthetic memory',
            'mechanism_manifest': plan['manifests']['control']['path'], 'mechanism_manifest_sha256': '1' * 64,
            'supplement_source_files': {}, 'driver_sha256': '0' * 64,
            'command': [binding['binary']['path'], workload, '1000'],
            'fixture_k': 1, 'fixture_width': width, 'fixture_depth': 4, 'fixture_decay_bits': 0x3feccccccccccccd,
            'fixture_count': 100000, 'fixture_amount': 1, 'fixture_seed': 0x0123456789abcdef,
            'samples': 1000, 'batch_commands': 1, 'commands': 1000, 'primary_commands': 1000,
            'completed_batches': 1004, 'seconds': 1.0, 'minimum_samples_met': True, 'time_target_met': True,
            'p99_reportable': True, 'cpu_total_ns': 100000000,
            'process_sample_before': {'cpu_ns': 0},
            'process_sample_after': {'cpu_ns': 100000000, 'rss_kib': 10, 'pss_kib': 8, 'peak_rss_kib': 12},
            'commands_per_second': 1000.0, 'primary_commands_per_second': 1000.0,
            'cpu_ns_per_command': 100000.0, 'cpu_ns_per_primary_command': 100000.0,
            'rss_kib': 10, 'pss_kib': 8, 'peak_rss_kib': 12, 'reopen': None, 'wal_file_bytes': None,
            'final_state_verified': True, 'final_actual': actual, 'final_expected': expected,
            'final_encoded_bytes': len(fixture_bytes(width, 1004)), 'histogram': hist['path'],
            'histogram_sha256': hist['sha256'], 'p50_us': 1.023, 'p99_us': 1.023}
        e.put('cell/result.json', json.dumps(row).encode())
        check_mechanism_row(e, row, plan, frozen, binding, 'aa')
        for offset in (0, 22, 34, len(fixture_bytes(width, 1004)) - 1):
            changed, other = copy.deepcopy(row), copy.deepcopy(e)
            corrupt = bytearray(fixture_bytes(width, 1004)); corrupt[offset] ^= 1
            changed['final_actual'] = other.put('cell/final-actual.bin', bytes(corrupt))
            changed['final_expected'] = other.put('cell/final-expected.bin', bytes(corrupt))
            other.put('cell/result.json', json.dumps(changed).encode())
            check(rejected(check_mechanism_row, other, changed, plan, frozen, binding, 'aa'),
                  'same corrupt actual and parent bytes rejected by independent full state oracle')
        other = copy.deepcopy(e)
        wrong_initial = bytearray(fixture_bytes(width, 0)); wrong_initial[22] ^= 1
        other.put('cell/final-actual.bin.initial', bytes(wrong_initial))
        other.put('cell/final-expected.bin.initial', bytes(wrong_initial))
        check(rejected(check_mechanism_row, other, row, plan, frozen, binding, 'aa'), 'same wrong initial seed bytes rejected independently')
        changed = copy.deepcopy(row); changed['fixture_seed'] += 1
        check(rejected(check_mechanism_row, e, changed, plan, frozen, binding, 'aa'), 'wrong actual seed rejected')
        changed = copy.deepcopy(row); changed['operation'] = 'ambiguous'
        check(rejected(check_mechanism_row, e, changed, plan, frozen, binding, 'aa'), 'ambiguous timed scope rejected')
        bad = copy.deepcopy(row); badhist = e.put('bad-histogram.txt', b'2048 1000\n')
        bad['histogram'], bad['histogram_sha256'] = badhist['path'], badhist['sha256']
        check(rejected(check_histogram, e, bad), 'noncanonical histogram upper bound rejected')
    exercised.append('both mechanism scope rows; complete encoded state, RNG wrap, same wrong replay and seed/scope/histogram counterexamples')
    with tempfile.TemporaryDirectory(prefix='topk-cow-verifier-selfcheck-') as temporary:
        path = Path(temporary) / 'synthetic.zip'
        body = b'\x7fELF' + b'inert synthetic bytes, never executed'
        digest = sha(body)
        aliases = [{'label': label, 'original_output_path': '/synthetic-only/builds/' + label}
                   for label in ('role-a', 'role-b')]
        body_record = {'path': '/synthetic-only/elf-bodies/' + digest + '.elf', 'sha256': digest, 'bytes': len(body)}
        index = {digest: {'body': body_record, 'consumers': aliases}}
        with zipfile.ZipFile(path, 'w', zipfile.ZIP_DEFLATED) as archive:
            archive.writestr('declaration.json', '{}')
            archive.writestr('harness-manifest.json', json.dumps({'dummy': {'path': '/synthetic-only/harness/dummy'}}))
            archive.writestr('elf-index.json', json.dumps(index))
            archive.writestr('elf-bodies/' + digest + '.elf', body)
            archive.writestr('unused.log', 'CRC coverage without a second ELF scan')
        e = Evidence(path, sha(path.read_bytes()), path.stat().st_size)
        for alias in aliases:
            e.elf({'path': alias['original_output_path'], 'sha256': digest, 'bytes': len(body)}, alias['label'])
        proof = e.finish_elf_index({'elf_bodies': index}, False)
        check(len(proof['unique_bodies']) == 1 and len(proof['logical_aliases']) == 2, 'unique actual body reused across logical aliases')
        check(rejected(e.finish_elf_index, {'elf_bodies': index}, True), 'incomplete ten-alias product set cannot claim completed study')
        check(e.finish_all_member_crc()['members'] == 5 and len(e.elf_proofs) == 1, 'full CRC coverage and actual body cached once')
        e.zip.close()
    exercised.append('inert synthetic archive: exact actual ELF body, deduplicated aliases, partial-set rejection and full CRC coverage')
    tree = ast.parse(Path(__file__).read_text())
    imports = {alias.name for node in ast.walk(tree) if isinstance(node, ast.Import) for alias in node.names}
    check(not imports & {'importlib', 'run', 'cow_cloud', 'cow_mechanism'}, 'verifier imports no measured summarizer or controller')
    check(not any(isinstance(node, ast.Attribute) and node.attr in ('Popen', 'run')
                  and isinstance(node.value, ast.Name) and node.value.id == 'subprocess' for node in ast.walk(tree)),
          'verifier has no product launch/build API; subprocess is native read-only Git only')
    return {'schema': 'pr158.session-g.topk-cow.verifier-self-check.v1', 'audit_verified': True,
        'not_performance': True, 'product_executed': False, 'new_artifact_audited': False,
        'candidate_accepted': False, 'checks': exercised, 'helper_provenance': HELPER_PROVENANCE,
        'qualification': 'Pure synthetic checks only. No current or historical research artifact was loaded.'}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--artifact', type=Path)
    parser.add_argument('--artifact-sha256')
    parser.add_argument('--artifact-bytes', type=int)
    parser.add_argument('--artifact-id', type=int)
    parser.add_argument('--run-id', type=int)
    parser.add_argument('--study-sha')
    parser.add_argument('--repo', type=Path)
    parser.add_argument('--output', required=True, type=Path)
    parser.add_argument('--self-check', action='store_true')
    args = parser.parse_args()
    if args.output.exists(): parser.error('use a new output path; retain earlier reports')
    args.output.parent.mkdir(parents=True, exist_ok=True)
    if not args.self_check and any(getattr(args, name) is None for name in
        ('artifact', 'artifact_sha256', 'artifact_bytes', 'artifact_id', 'run_id', 'study_sha', 'repo')):
        parser.error('original artifact path/digest/bytes/id, run id, exact published study SHA and native Git repo are required')
    try:
        report = self_check() if args.self_check else audit(args)
    except Exception as error:
        report = {'schema': 'pr158.session-g.topk-cow.offline-review.v1', 'audit_verified': False,
            'candidate_accepted': False, 'error': {'type': type(error).__name__, 'message': str(error)},
            'original_artifact_unchanged': True, 'decision': 'hold: independent audit did not complete',
            'input_mode': 'pure_synthetic_self_check' if args.self_check else 'original_artifact_audit',
            'study_sha': args.study_sha, 'artifact': {'path': str(args.artifact) if args.artifact else None,
                'sha256': args.artifact_sha256, 'bytes': args.artifact_bytes,
                'artifact_id': args.artifact_id, 'run_id': args.run_id}}
    report['assertions_exercised'] = CHECKS
    report['generated_at_utc'] = datetime.now(timezone.utc).isoformat()
    report['verifier_sha256'] = sha(Path(__file__).read_bytes())
    args.output.write_text(json.dumps(report, indent=2, ensure_ascii=False) + '\n')
    print(json.dumps({key: report[key] for key in ('audit_verified', 'study_complete', 'full_service_complete',
        'candidate_accepted', 'eligible_for_independent_review', 'assertions_exercised', 'counts', 'decision', 'error') if key in report}
        | {'output': str(args.output)}, ensure_ascii=False))
    return 0 if report['audit_verified'] else 1


if __name__ == '__main__':
    raise SystemExit(main())
