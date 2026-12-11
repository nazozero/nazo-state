#!/usr/bin/env python3
"""Independent offline audit of the exact-source HLL stream artifact.

No product, service, build or measurement is executed. Inputs are a new study's
original artifact plus its externally obtained digest/size and exact study SHA.
This verifier does not import the measured runner. Reused raw-row/histogram and
durability checks originate from the previously completed offline review; no
old artifact, old candidate source overlay or old measurements are loaded.
"""
import argparse
from collections import Counter
from datetime import datetime, timezone
from functools import cache
import hashlib
import json
import math
from pathlib import Path, PurePosixPath
import re
import statistics
import subprocess
import zipfile

BASE = '3207c15d75d926846fde6d3e368d4de81a4dca3d'
BASE_TREE = 'c91a238e945668baa3a291efc6ee47609bcacc4b'
CANDIDATE = '7ad07880cfc1fae6214840613ccb15e5967c8adf'
CANDIDATE_TREE = 'aaf5110d10631e5b1c809465c834d5833f45ddb5'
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
MEMORY = ['hll-cached-dense', 'hll-cached-sparse', 'hll-refresh', 'hll-pfadd-existing',
          'hll-missing', 'kv-get', 'kv-set']
CELLS = [(s, m, w) for s in ['native', 'commands', 'tcp']
         for m, workloads in [('memory', MEMORY), ('write', ['hll-refresh', 'kv-set']),
                              ('sync', ['hll-refresh', 'kv-set'])] for w in workloads]
PRODUCTS = {'baseline': {'commit': BASE, 'tree': BASE_TREE},
            'hll-stream': {'commit': CANDIDATE, 'tree': CANDIDATE_TREE}}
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
    check(sum(n for _, n in bins) == row['samples'], 'histogram sample total')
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

def check_durability(e, builds):
    verified = []
    for name in sorted(n for n in e.names if n.startswith('durability/') and n.endswith('/report.json')):
        report = e.json(name)
        check(report['passed'] and report['not_performance'] and report['power_loss_proof'] is False, 'untimed durability scope')
        check(report['manifest'] in builds.values(), 'durability source identity')
        check({(c['surface'], c['mode']) for c in report['cases']} ==
              {(s, m) for s in ['native', 'commands', 'tcp'] for m in ['write', 'sync']}, 'six durability combinations')
        for case in report['cases']:
            check(case['passed'] and case['snapshot_bytes_exact'] and case['rng_encoding_verified'] == (case['surface'] == 'native'), 'durability exactness scope')
            values, snapshots = [], []
            for invocation in case['invocations']:
                check(invocation['exit_code'] == 0, 'durability invocation exit')
                value = invocation['result']
                check(value['series_samples_verified'] == 17 and value['topk_count_verified'] == 100039 and value['kv_tail_verified'], 'durability fixture')
                path = PurePosixPath(name).parent / (case['surface'] + '-' + case['mode']) / (invocation['phase'] + '.snapshot')
                raw = e.read(path)
                check(sha(raw) == invocation['snapshot_sha256'] and len(raw) == invocation['snapshot_bytes'], 'snapshot raw hash and length')
                snapshots.append(raw); values.append({k: v for k, v in value.items() if k != 'setup'})
            check(len(snapshots) == 2 and snapshots[0] == snapshots[1] and values[0] == values[1], 'exact reopened snapshots')
            verified.append({'build': next(k for k, v in builds.items() if v == report['manifest']),
                             'surface': case['surface'], 'mode': case['mode'], 'reopen_kind': case['reopen_kind'],
                             'rng_encoding_verified': case['rng_encoding_verified'], 'snapshot_sha256': sha(snapshots[0])})
    check(len(verified) == 12, 'both builds twelve generic ACK controls')
    return verified

HELPER_PROVENANCE = {'source': 'offline-review/verify_followups.py', 'sha256': '6a733ecd8e542c191f9477993bcd1ed7650e3d614121b3e8de008f834339f294', 'reused_functions': ['check', 'sha', 'close', 'positive', 'source_key', 'git', 'check_row', 'recompute', 'check_durability'], 'raw_history_loaded': False}

HELPER_PROVENANCE['adaptations'] = {'recompute': 'Finite overflow and unavailable absolute metrics remain unknown; no pair is deleted and no gate is changed.'}


class Evidence:
    def __init__(self, path, digest, size):
        check(path.stat().st_size == size, 'artifact byte length')
        with path.open('rb') as source:
            check(hashlib.file_digest(source, 'sha256').hexdigest() == digest, 'artifact SHA256')
        self.zip = zipfile.ZipFile(path)
        members = self.zip.namelist()
        check(len(members) == len(set(members)), 'duplicate ZIP member')
        check(self.zip.testzip() is None, 'original ZIP CRC')
        declarations = [name for name in members if name == 'declaration.json' or name.endswith('/declaration.json')]
        check(len(declarations) == 1, 'one study declaration; a preflight-only failure is not a study artifact')
        self.prefix = declarations[0][:-len('declaration.json')]
        self.names = {name[len(self.prefix):] for name in members if name.startswith(self.prefix)}
        harness = self.json('harness-manifest.json')
        roots = {item['path'].split('/harness/')[0] for item in harness.values()}
        check(len(roots) == 1, 'one original output root')
        self.remote = PurePosixPath(next(iter(roots)))

    def read(self, name):
        return self.zip.read(self.prefix + str(name))

    def json(self, name):
        return json.loads(self.read(name))

    def local(self, recorded):
        return str(PurePosixPath(recorded).relative_to(self.remote))

    def receipt(self, record):
        name = self.local(record['path'])
        raw = self.read(name)
        check(sha(raw) == record['sha256'], 'receipt SHA256: ' + name)
        if 'bytes' in record:
            check(len(raw) == record['bytes'], 'receipt byte length: ' + name)
        return raw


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
    frozen = json.loads(git(repo, 'show', study_sha + ':tools/redis_compat/pr158_session_g/stream-contract.json'))
    for key, value in frozen.items():
        check(declaration[key] == value, 'immutable declared contract field: ' + key)
    check(frozen['baseline'] == PRODUCTS['baseline'] and frozen['candidate'] == PRODUCTS['hll-stream'], 'exact published products')
    check(declaration['execution_enabled'] and declaration['phase'] == 'full-hll-stream', 'enabled phase')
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
        'stream_cloud.py', 'stream_preflight.py', 'stream-contract.json', 'stream-contract.md', 'README.md'},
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
        if label == 'hll-stream':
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
            available = e.local(record['path']) in e.names
            if available:
                check(e.receipt(record).startswith(b'\x7fELF'), 'available original ELF bytes')
            binaries[role] = {'sha256': record['sha256'], 'body_available_for_offline_hash': available}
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
    return builds, registry, source_records, protected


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
    elif workload == 'topk-collision-small':
        setup, batch = 3 * (4096 + 4 * 8), 4096 + 4 * 8
    else:
        raise AssertionError('undeclared workload bound: ' + workload)
    check((row['wal_setup_bound'], row['wal_bound_per_batch']) == (setup, batch), 'independently derived WAL formula')
    cap = args['max_samples']
    if row['mode'] != 'memory' and batch:
        cap = min(cap, max(1, (args['max_wal_mib'] * 1024 * 1024 - setup - args['warmup_batches'] * batch) // batch))
    check(row['maximum_samples'] == cap and row['samples'] <= cap, 'original sample/WAL capacity bound')



def audit_stage(e, path, stages, builds, registry, result):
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
    check(smoke or shape in CELLS, 'declared comparison cell')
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
        check(plan['manifests']['candidate'] == builds['baseline' if aa else 'hll-stream'], 'proper AA/AB candidate identity')
    check(len(rows) <= len(schedule), 'no extra observations')
    reopen = Counter()
    for row, scheduled in zip(rows, schedule):
        check([row['block'], row['role'], [row[key] for key in ['surface', 'mode', 'workload']]] == scheduled,
              'original raw schedule order')
        check_row(e, row, plan)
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


def audit(args):
    evidence = Evidence(args.artifact, args.artifact_sha256, args.artifact_bytes)
    declaration, result = evidence.json('declaration.json'), evidence.json('result.json')
    check(declaration['aa_bounds_inclusive'] == BOUNDS and declaration['pairs'] == 6
          and declaration['seed'] == 15807 and declaration['schedule_per_cell'] == ORDER
          and declaration['window_ms'] == {'aa': 1000, 'ab': 3000}
          and declaration['cells_in_order'] == [list(shape) for shape in CELLS], 'frozen 33-cell six-pair contract')
    check(result['phase'] == 'full-hll-stream' and result['automatic_acceptance'] is False, 'controller phase and review scope')
    builds, registry, sources, protected = check_sources(evidence, declaration, result, args.study_sha, args.repo)
    commands, command_failures = [], []
    for name in sorted(n for n in evidence.names if n.startswith('commands/') and n.endswith('/result.json')):
        command = evidence.json(name)
        for channel in ['stdout', 'stderr']:
            if isinstance(command.get(channel), dict):
                evidence.receipt(command[channel])
        commands.append({'path': name, 'complete': command.get('complete'), 'returncode': command.get('returncode')})
        if not command.get('complete') or command.get('returncode') != 0:
            command_failures.append(name)
    if result.get('complete'):
        check(not command_failures, 'complete study commands succeeded')
    stages = {stage['name']: stage for stage in result['stages']}
    check(len(stages) == len(result['stages']), 'no duplicate controller stage')
    cells, verification_errors, counts, index = [], [], Counter(), {}
    for name in sorted(n for n in evidence.names if n.startswith('runs/') and n.endswith('/runs.jsonl')):
        path = PurePosixPath(name).parent
        try:
            cell = audit_stage(evidence, path, stages, builds, registry, result)
            cells.append(cell)
            identity = (cell['kind'], cell['surface'], cell['mode'], cell['workload'])
            if cell['kind'] != 'smoke':
                check(identity not in index, 'one stage per comparison cell')
                index[identity] = cell
            counts[cell['kind'] + '_cells'] += 1
            counts[cell['kind'] + '_rows'] += cell['raw_rows']
            counts['all_rows'] += cell['raw_rows']
        except (AssertionError, KeyError, ValueError, TypeError) as error:
            verification_errors.append({'stage': path.name, 'type': type(error).__name__, 'error': str(error),
                                        'raw_sha256': sha(evidence.read(name)), 'raw_bytes': len(evidence.read(name))})
    unresolved, negative, expected_inconclusive = [], [], set()
    for shape in CELLS:
        aa, ab = index.get(('AA', *shape)), index.get(('AB', *shape))
        aa_complete = aa is not None and aa['status'] == 'verified_complete'
        passed = aa_complete and aa['recomputed']['aa_passed']
        aa_name, ab_name = ['-'.join([kind, 'full-hll-stream', *shape]) for kind in ['aa', 'ab']]
        if not aa_complete:
            unresolved.append({'cell': list(shape), 'reason': 'unexecuted_or_incomplete_AA'})
            if result.get('complete'):
                verification_errors.append({'stage': aa_name, 'error': 'complete panel missing verified complete AA'})
            continue
        if not passed:
            expected_inconclusive.add(aa_name)
            check(ab is None, 'no AB after failed AA')
            if result.get('complete') or ab_name in stages:
                skipped = stages[ab_name]
                check(skipped['skipped'] and skipped['summary'] is None and not skipped['valid']
                      and skipped['aa_stage'] == aa_name, 'explicit cell-specific skipped AB')
            unresolved.append({'cell': list(shape), 'reason': 'invalid_or_noisy_AA',
                'failed_metrics': aa['recomputed']['aa_failed_metrics'], 'aa_paired_medians': aa['recomputed']['paired_medians']})
        elif ab is None or ab['status'] != 'verified_complete':
            unresolved.append({'cell': list(shape), 'reason': 'unexecuted_or_incomplete_AB'})
            if result.get('complete'):
                verification_errors.append({'stage': ab_name, 'error': 'passed AA lacks complete AB'})
        elif not ab['valid']:
            expected_inconclusive.add(ab_name)
            unresolved.append({'cell': list(shape), 'reason': 'invalid_AB', 'ab_paired_medians': ab['recomputed']['paired_medians']})
        elif ab['regressions_beyond_declared_tolerance']:
            negative.append({'cell': list(shape), 'metrics': ab['regressions_beyond_declared_tolerance'],
                             'paired_medians': ab['recomputed']['paired_medians'],
                             'absolute_medians': ab['recomputed']['absolute_medians']})
    if result.get('complete'):
        check({entry['stage'] for entry in result['inconclusive_cells']} == expected_inconclusive, 'all AA/AB inconclusive records retained')
        check(counts['AA_cells'] == 33 and counts['smoke_cells'] == 24 and counts['smoke_rows'] == 48,
              'complete AA plus two full smoke panels')
        expected_status = 'study_complete_with_inconclusive_cells' if expected_inconclusive else 'study_complete_no_automatic_acceptance'
        check(result['status'] == expected_status and result['uncompleted_declared_stages'] == [], 'complete controller termination state')
    finished = {stage['name'] for stage in result['stages'] if stage.get('skipped') or
                stage.get('complete') and stage.get('independent_gate_status') == 'verified'}
    uncompleted = [f'{kind}-full-hll-stream-{surface}-{mode}-{workload}' for surface, mode, workload in CELLS for kind in ['aa', 'ab']
                   if f'{kind}-full-hll-stream-{surface}-{mode}-{workload}' not in finished]
    check(result.get('uncompleted_declared_stages', uncompleted) == uncompleted, 'declared unfinished-stage roster')
    generic_reports = [name for name in evidence.names if name.startswith('durability/') and name.endswith('/report.json')]
    durability = check_durability(evidence, builds) if result.get('complete') or len(generic_reports) == 2 else []
    if not durability:
        unresolved.append({'scope': 'generic_durability', 'reason': 'both complete full-arm reports not available',
                           'available_reports': sorted(generic_reports)})
    wins = []
    for cell in cells:
        if cell['kind'] != 'AB' or not cell['valid'] or cell['workload'] not in ['hll-cached-dense', 'hll-cached-sparse']:
            continue
        medians = cell['recomputed']['paired_medians']
        if medians['commands_per_second'] > 1.05 or medians['cpu_ns_per_command'] < .95 or medians['p99_us'] < .85:
            wins.append({'cell': [cell['surface'], cell['mode'], cell['workload']], 'paired_medians': medians})
    eligible = bool(result.get('complete') and not unresolved and not negative and wins and not verification_errors)
    diagnostic = result.get('fixed_full_diagnostic')
    if diagnostic is not None:
        check(diagnostic['candidate'] == 'hll-stream' and diagnostic['control'] == 'baseline'
              and diagnostic['comparison_cells'] == 33 and diagnostic['accepted'] is False,
              'fixed full diagnostic scope')
        if not verification_errors:
            check(diagnostic['eligible_for_independent_review'] == eligible, 'independent candidate review eligibility')
    reopens = Counter()
    for cell in cells:
        reopens.update(cell['reopen_groups'])
    failures = [{'path': name, 'record': evidence.json(name)} for name in sorted(evidence.names) if name.endswith('/failure.json')]
    return {'schema': 'pr158.session-g.hll-stream.offline-review.v1', 'audit_verified': not verification_errors,
            'study_complete': bool(result.get('complete')), 'study_status': result['status'],
            'candidate_accepted': False, 'eligible_for_independent_review': eligible,
            'decision': 'eligible for independent source/integration review; not automatic acceptance' if eligible
                        else 'hold: incomplete, unresolved, invalid, or regressing cells remain; see all retained evidence',
            'artifact': {'run_id': args.run_id, 'artifact_id': args.artifact_id, 'sha256': args.artifact_sha256,
                         'bytes': args.artifact_bytes, 'path': str(args.artifact)},
            'study_sha': args.study_sha, 'products': PRODUCTS, 'source_records': sources,
            'source_v1_unchanged_objects': protected, 'command_receipts': commands,
            'command_failures': command_failures, 'functional_failures': failures,
            'verification_errors': verification_errors, 'counts': dict(counts), 'cells': cells,
            'negative_cells': negative, 'unresolved': unresolved, 'uncompleted_declared_stages': uncompleted,
            'primary_wins': wins, 'persistent_measurement_rows': sum(reopens.values()),
            'reopen_groups': dict(reopens), 'untimed_generic_durability_controls': durability,
            'scope': {'CPU_TCP': 'server process only; client CPU not measured',
                      'P99': 'complete-batch nearest-rank histogram upper bound',
                      'ELF': 'Check bodies only when included; otherwise retain original hash/link receipts without claiming offline byte verification',
                      'physical_host_exclusivity': 'not proved by a hosted VM or serial commands',
                      'power_loss_proof': False, 'old_artifacts_loaded': False},
            'helper_provenance': HELPER_PROVENANCE}


def self_check():
    checks = []
    check(len(CELLS) == len(set(CELLS)) == 33 and len(ORDER) == 6 and sum(pair[0] == 'control' for pair in ORDER) == 3,
          'fixed complete balanced panel')
    checks.append('33 cells and six balanced pairs')
    old, new = b'a' * 40, b'b' * 40
    full = b'diff --git a/f b/f\nindex ' + old + b'..' + new + b' 100644\n-old\n+new\n'
    abbreviated = full.replace(old, old[:7]).replace(new, new[:8])
    patch_equivalent(abbreviated, full)
    try:
        patch_equivalent(abbreviated.replace(b'+new', b'+wrong'), full)
    except AssertionError:
        pass
    else:
        raise AssertionError('changed patch content accepted')
    checks.append('full-index patch equivalence with corruption rejection')
    rows = [{'block': block, 'role': role, 'minimum_samples_met': True, 'time_target_met': True,
             'p99_reportable': True, **{metric: 100.0 for metric in METRICS}}
            for block in range(6) for role in ['control', 'candidate']]
    plain = recompute(rows)
    check(plain['valid'] and plain['aa_passed'], 'same raw pairs')
    rows[0]['cpu_ns_per_command'] = 0
    unknown = recompute(rows)
    check(not unknown['valid'] and unknown['paired_medians']['cpu_ns_per_command'] is None
          and len(unknown['ratios']['cpu_ns_per_command']) == 6, 'CPU zero unknown remains complete six-pair array')
    rows[0]['cpu_ns_per_command'] = None
    unavailable = recompute(rows)
    check(not unavailable['valid'] and unavailable['paired_medians']['cpu_ns_per_command'] is None
          and unavailable['absolute_medians']['control']['cpu_ns_per_command'] is None,
          'unavailable raw metric remains unknown without deleting its pair')
    rows[0]['cpu_ns_per_command'] = 100.0
    for row in rows:
        if row['role'] == 'candidate':
            row['cpu_ns_per_command'] = 106.0
    bad = recompute(rows)
    check(bad['valid'] and not bad['aa_passed'] and bad['aa_failed_metrics'] == ['cpu_ns_per_command'], 'regression gate unchanged')
    checks.append('raw median, CPU-unknown preservation and negative gate')
    plan = {'arguments': {'points': None, 'max_samples': 100000000, 'max_wal_mib': 512, 'warmup_batches': 4}}
    for workload in ['hll-refresh', 'kv-set']:
        check_wal_formula({'workload': workload, 'mode': 'write', 'wal_setup_bound': 1048576,
            'wal_bound_per_batch': 256, 'maximum_samples': 2093052, 'samples': 1000}, plan)
    checks.append('source-v1 fixed-driver WAL cap')
    return {'schema': 'pr158.session-g.hll-stream.verifier-self-check.v1', 'audit_verified': True,
            'not_performance': True, 'product_executed': False, 'new_artifact_audited': False,
            'checks': checks, 'helper_provenance': HELPER_PROVENANCE,
            'qualification': 'Static synthetic verifier checks only. No real new result has been claimed or audited.'}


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
    if args.output.exists():
        parser.error('use a new output path; preserve earlier reports')
    args.output.parent.mkdir(parents=True, exist_ok=True)
    if not args.self_check and any(getattr(args, name) is None for name in (
            'artifact', 'artifact_sha256', 'artifact_bytes', 'artifact_id', 'run_id', 'study_sha', 'repo')):
        parser.error('artifact path/digest/size/id, run id, exact study SHA and native Git repo are all required')
    try:
        report = self_check() if args.self_check else audit(args)
    except Exception as error:
        report = {'schema': 'pr158.session-g.hll-stream.offline-review.v1', 'audit_verified': False,
                  'candidate_accepted': False, 'error': {'type': type(error).__name__, 'message': str(error)},
                  'original_artifact_unchanged': True, 'decision': 'hold: independent audit did not complete'}
    report['assertions_exercised'] = CHECKS
    report['generated_at_utc'] = datetime.now(timezone.utc).isoformat()
    report['verifier_sha256'] = sha(Path(__file__).read_bytes())
    args.output.write_text(json.dumps(report, indent=2, ensure_ascii=False) + '\n')
    print(json.dumps({key: report[key] for key in ['audit_verified', 'study_complete', 'candidate_accepted',
          'eligible_for_independent_review', 'assertions_exercised', 'counts', 'decision', 'error'] if key in report}
          | {'output': str(args.output)}, ensure_ascii=False))
    return 0 if report['audit_verified'] else 1


if __name__ == '__main__':
    raise SystemExit(main())
