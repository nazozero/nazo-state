#!/usr/bin/env python3
"""Offline audit of the exact HLL-restored and TopK-endpoints CI artifacts.

Reads original ZIPs and immutable Git objects. Never builds or executes workloads.
All calculations start from raw rows/histograms, not the recorded paired summary.
"""
import argparse
from collections import Counter, defaultdict
from datetime import datetime, timezone
import hashlib
from functools import cache
import json
import math
from pathlib import Path, PurePosixPath
import re
import statistics
import subprocess
import zipfile

BASE = '3207c15d75d926846fde6d3e368d4de81a4dca3d'
BASE_TREE = 'c91a238e945668baa3a291efc6ee47609bcacc4b'
DRIVER = '1068c4c3392a9737c6031b34d447265da477571333227a1b0c9080e6bca0ca15'
PROFILE = 'research-o3-lto-off-cgu128-debug0'
CORE = sorted('fixed-clock json key-watch persistence probabilistic search timeseries vector'.split())
SERVER = sorted('default probabilistic sentinel timeseries vector'.split())
BOUNDS = {'commands_per_second': [.95, 1.05], 'cpu_ns_per_command': [.95, 1.05],
          'p99_us': [.85, 1.15], 'rss_kib': [.95, 1.05], 'pss_kib': [.95, 1.05]}
METRICS = ['commands_per_second', 'primary_commands_per_second', 'p99_us',
           'cpu_ns_per_command', 'rss_kib', 'pss_kib']
SPECS = {
    'hll-restored': {
        'run': 48781112904, 'artifact': 16522572602, 'bytes': 7764588,
        'sha256': 'c66b296e1b645b000eed740d4bae3fed3a04ad48aa989b7436eb8d038f850f03',
        'harness': 'cf95c20ee92f00dc7ee46ec387b15a048a8bea16',
        'control': 'baseline', 'candidate': 'hll-restored',
        'products': {'baseline': BASE, 'hll-restored': 'ba452da7de0f9959eac6b16e0ad019e5a9db978c'},
        'pairs': 6, 'seed': 15807, 'ab_ms': 3000,
        'order': [['candidate', 'control'], ['control', 'candidate'], ['control', 'candidate'],
                  ['candidate', 'control'], ['candidate', 'control'], ['control', 'candidate']],
        'memory': ['hll-cached-dense', 'hll-cached-sparse', 'hll-refresh', 'hll-pfadd-existing',
                   'hll-missing', 'kv-get', 'kv-set'],
        'persistent': ['hll-refresh', 'kv-set'],
    },
    'topk-endpoints': {
        'run': 48782200838, 'artifact': 16523641841, 'bytes': 7088407,
        'sha256': '1caff1031d57a3d32db9c8f1593eaa9cf801fbf1e5540eb3c12ab00e79a32a09',
        'harness': 'cc179a3257344c941528ca6349372aaea4efc945',
        'control': 'topk-cache', 'candidate': 'topk-endpoints',
        'products': {'topk-cache': '6f3e7a0807aafeb78c6c3f14b57a4218d0695649',
                     'topk-endpoints': '4540bcad7ca718b87b9b03d1bcb7a20dcf34866f'},
        'pairs': 4, 'seed': 15813, 'ab_ms': 1500,
        'order': [['control', 'candidate'], ['candidate', 'control']] * 2,
        'memory': ['topk-collision-high', 'topk-collision-small', 'topk-matched',
                   'topk-decay-one', 'kv-get', 'kv-set'],
        'persistent': ['topk-collision-high', 'topk-decay-one', 'kv-set'],
    },
}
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

class Evidence:
    def __init__(self, path, spec):
        check(path.stat().st_size == spec['bytes'], 'artifact byte length')
        check(sha(path.read_bytes()) == spec['sha256'], 'artifact SHA256')
        self.zip = zipfile.ZipFile(path)
        members = self.zip.namelist()
        check(len(members) == len(set(members)), 'duplicate ZIP entry')
        check(self.zip.testzip() is None, 'ZIP CRC')
        self.prefix = next(n.split('/')[0] for n in members if '/declaration.json' in n) + '/'
        self.names = {n[len(self.prefix):] for n in members if n.startswith(self.prefix)}
        source = self.json(next(n for n in sorted(self.names) if n.startswith('sources/') and n.endswith('/source.json')))
        self.remote = PurePosixPath(source['whole_diff']['path'].split('/sources/')[0])
    def read(self, name):
        return self.zip.read(self.prefix + str(name))
    def json(self, name):
        return json.loads(self.read(name))
    def local(self, recorded):
        return str(PurePosixPath(recorded).relative_to(self.remote))
    def receipt(self, rec):
        raw = self.read(self.local(rec['path']))
        check(sha(raw) == rec['sha256'], 'receipt hash: ' + self.local(rec['path']))
        if 'bytes' in rec:
            check(len(raw) == rec['bytes'], 'receipt length')
        return raw

@cache
def git(repo, *args):
    return subprocess.check_output(['git', '-C', str(repo), *args], timeout=90)

def check_sources(e, d, spec, repo):
    builds, registry, source_records = {}, {}, []
    for item in e.json('harness-manifest.json').values():
        raw = e.receipt(item)
        path = e.local(item['path']).removeprefix('harness/')
        check(raw == git(repo, 'show', spec['harness'] + ':' + path), 'harness immutable Git bytes: ' + path)
    for filename in sorted(n for n in e.names if n.startswith('sources/') and n.endswith('/source.json')):
        s = e.json(filename); label = s['name']; build_label = PurePosixPath(filename).parent.name
        check(s['baseline_head'] == BASE and s['baseline_tree'] == BASE_TREE, 'baseline identity')
        check([[r['parent'], r['commit'], r['paths']] for r in s['recipes']] == d['recipes'][label], 'source recipes')
        touched = set()
        for recipe in s['recipes']:
            raw = e.receipt(recipe['patch']); touched.update(recipe['paths'])
            check(git(repo, 'rev-parse', recipe['commit'] + '^').decode().strip() == recipe['parent'], 'recipe parent')
            # Git's automatic abbreviated-index width depends on repository size.
            # The archived native Git patches use eight digits; pin that rendering
            # while still comparing every patch byte to the immutable commits.
            check(raw == git(repo, 'diff', '--binary', '--abbrev=8', recipe['parent'], recipe['commit'], '--', *recipe['paths']), 'exact recipe patch')
        patch = e.receipt(s['whole_diff'])
        check(set(re.findall(r'^diff --git a/([^\n]+) b/', patch.decode(), re.M)) ==
              touched | ({'docs/convergence/source-manifest.json'} if touched else set()), 'unexpected source diff')
        product_chunks = [chunk for chunk in re.split(rb'(?=^diff --git )', patch, flags=re.M)
                          if chunk and not chunk.startswith(b'diff --git a/docs/convergence/source-manifest.json ')]
        expected_product_diff = git(repo, 'diff', '--binary', '--abbrev=8', BASE, spec['products'][label], '--', *sorted(touched)) if touched else b''
        check(b''.join(product_chunks) == expected_product_diff, 'actual build whole patch product bytes versus immutable final commit')
        manifest = json.loads(e.receipt(s['source_manifest']))
        expected_manifest = json.loads(git(repo, 'show', spec['products'][label] + ':docs/convergence/source-manifest.json'))
        check(manifest == expected_manifest, 'complete source manifest parsed contents')
        for path in touched:
            blob = git(repo, 'show', spec['products'][label] + ':' + path)
            check(manifest['files'][path] == {'bytes': len(blob), 'sha256': sha(blob)}, 'product bytes versus manifest')
        for path, item in s['cargo_metadata'].items():
            check(e.receipt(item) == git(repo, 'show', BASE + ':' + path), 'unchanged Cargo metadata')
        b = e.json('builds/' + build_label + '/manifest.json')
        check(b['complete'] and not b['native_only'] and b['reused_cargo_json'] is None, 'actual full clean build')
        check(b['source'] == {'head': BASE, 'tree': BASE_TREE, 'diff_sha256': sha(patch), 'untracked': {}}, 'build source')
        check(e.read('builds/' + build_label + '/source.patch') == patch, 'build patch')
        check(b['profile'] == PROFILE and b['driver_source_sha256'] == DRIVER, 'build profile/driver')
        check(b['repository'] == str(e.remote / 'source'), 'same absolute source path')
        check('rustc 1.100.0 (0ef1bc386 2026-11-09)' in b['rustc'], 'compiler version')
        for key, value in {'CARGO_INCREMENTAL': '0', 'CARGO_BUILD_JOBS': '2', 'CARGO_PROFILE_RELEASE_OPT_LEVEL': '3',
                           'CARGO_PROFILE_RELEASE_LTO': 'off', 'CARGO_PROFILE_RELEASE_DEBUG': '0',
                           'CARGO_PROFILE_RELEASE_CODEGEN_UNITS': '128'}.items():
            check(b['environment'][key] == value, 'compiler contract: ' + key)
        cargo = [json.loads(line) for line in e.read('builds/' + build_label + '/cargo.jsonl').splitlines()]
        actual_artifacts = [x for x in cargo if x.get('reason') == 'compiler-artifact']
        check(actual_artifacts == b['artifacts'], 'Cargo raw records vs frozen manifest')
        for name, features in [('nazo_state', CORE), ('nazo_state_server', SERVER), ('nazo-state-server', SERVER)]:
            targets = [a for a in actual_artifacts if a['target']['name'] == name]
            check(len(targets) == 1, 'exact first-party target record')
            a = targets[0]
            check(sorted(a['features']) == features and not a['fresh'], 'actual features/freshness: ' + name)
            check(a['profile']['opt_level'] == '3' and a['profile']['debuginfo'] == 0
                  and not a['profile']['debug_assertions'] and not a['profile']['test'], 'actual optimized profile')
        check(b['commands'][0][1:4] == ['clean', '--release', '--offline'], 'first-party clean')
        binary_records = {}
        for name, rec in b['binaries'].items():
            available = e.local(rec['path']) in e.names
            if available:
                e.receipt(rec)
            binary_records[name] = {'sha256': rec['sha256'], 'body_available_for_offline_hash': available}
        builds[label] = b; registry[source_key(b['source'])] = label
        source_records.append({'label': label, 'public_commit': spec['products'][label],
                               'derived_index_tree': s['derived_index_tree'], 'whole_patch_sha256': sha(patch),
                               'actual_core_features': CORE, 'actual_server_features': SERVER,
                               'binaries': binary_records, 'manifest_files_verified': len(manifest['files'])})
    check(set(builds) == set(spec['products']), 'exact two product builds')
    return builds, registry, source_records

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
    ratios = {m: [(pairs[i, 'candidate'][m] / pairs[i, 'control'][m]
                   if positive(pairs[i, 'control'][m]) and positive(pairs[i, 'candidate'][m]) else None)
                  for i in blocks] for m in METRICS}
    medians = {m: statistics.median(v) if all(x is not None for x in v) else None for m, v in ratios.items()}
    sample_time = all(r['minimum_samples_met'] and r['time_target_met'] for r in rows)
    p99 = all(r['p99_reportable'] for r in rows)
    valid = sample_time and p99 and all(positive(medians[m]) for m in BOUNDS)
    failed = [m for m, (lo, hi) in BOUNDS.items() if not positive(medians[m]) or not lo <= medians[m] <= hi]
    return {'ratios': ratios, 'paired_medians': medians, 'blocks': blocks, 'valid': valid,
            'all_sample_and_time_gates_met': sample_time, 'all_p99_reportable': p99,
            'aa_failed_metrics': failed, 'aa_passed': valid and not failed,
            'absolute_medians': {role: {m: statistics.median(r[m] for r in rows if r['role'] == role) for m in METRICS}
                                 for role in ['control', 'candidate']}}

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

def audit(label, spec, directory, repo):
    e = Evidence(directory / (label + '.zip'), spec); d = e.json('declaration.json'); result = e.json('result.json')
    check(d['baseline'] == {'commit': BASE, 'tree': BASE_TREE}, 'declared baseline')
    check(d['driver_sha256'] == DRIVER and d['profile'] == PROFILE, 'frozen driver/profile')
    check(d['aa_bounds_inclusive'] == BOUNDS and d['pairs'] == spec['pairs'] and d['seed'] == spec['seed'], 'frozen statistical contract')
    check(d['schedule_per_cell'] == spec['order'], 'frozen pairing order')
    check(result['status'] == 'study_complete_with_inconclusive_cells', 'historical end state')
    builds, registry, sources = check_sources(e, d, spec, repo)
    command_count = 0
    for name in sorted(n for n in e.names if n.startswith('commands/') and n.endswith('/result.json')):
        command = e.json(name)
        check(command['complete'] and command['returncode'] == 0, 'controller command exit: ' + name)
        for stream in ['stdout', 'stderr']:
            e.receipt(command[stream])
        command_count += 1
    stages = {s['name']: s for s in result['stages']}; cells = []; counts = Counter(); reopen = Counter(); index = {}
    for filename in sorted(n for n in e.names if n.startswith('runs/') and n.endswith('/runs.jsonl')):
        path = PurePosixPath(filename).parent; name = path.name; plan = e.json(path / 'plan.json'); a = plan['arguments']
        rows = [json.loads(line) for line in e.read(filename).splitlines()]; smoke = name.startswith('smoke-'); aa = name.startswith('aa-')
        kind = 'smoke' if smoke else 'AA' if aa else 'AB'
        pairs = 1 if smoke else spec['pairs']; window = 1 if smoke else 1000 if aa else spec['ab_ms']
        check(a['blocks'] == pairs and len(rows) == pairs * 2, 'exact planned row count')
        check(a['seed'] == spec['seed'] and a['ms'] == window, 'exact planned seed/window')
        check(a['min_samples'] == (1 if smoke else 1000) and a['max_ms'] == 15000 and a['max_wal_mib'] == 512
              and a['warmup_batches'] == (1 if smoke else 4), 'sample/resource policy')
        check(plan['driver_sha256'] == DRIVER, 'plan driver hash')
        order = spec['order'][:1] if smoke else spec['order']; shape = [rows[0][k] for k in ['surface', 'mode', 'workload']]
        schedule = [[i, role, shape] for i, pair in enumerate(order) for role in pair]
        check(plan['schedule'] == schedule, 'exact original invocation schedule')
        check(all(b in builds.values() for b in plan['manifests'].values()), 'plan exact frozen builds')
        if smoke or aa:
            check(plan['manifests']['control'] == plan['manifests']['candidate'], 'AA/smoke same ELF')
        if not smoke:
            check(plan['manifests']['control'] == builds[spec['control']], 'control identity')
            check(plan['manifests']['candidate'] == builds[spec['control'] if aa else spec['candidate']], 'candidate identity')
        for row, scheduled in zip(rows, schedule):
            check([row['block'], row['role'], [row[k] for k in ['surface', 'mode', 'workload']]] == scheduled, 'raw order')
            check_row(e, row, plan)
            if row['mode'] != 'memory':
                reopen['|'.join([registry[source_key(row['source'])], row['surface'], row['mode'], row['workload']])] += 1
        computed = recompute(rows); original = e.json(path / 'summary.json')
        check(len(original) == 1, 'single-cell summary')
        summary = original[0]
        for key in ['ratios', 'paired_medians', 'blocks', 'all_sample_and_time_gates_met', 'all_p99_reportable']:
            check(summary[key] == computed[key], 'independent summary recomputation: ' + key)
        check(summary['all_pairs_complete'], 'summary complete pairs')
        if not smoke:
            check(stages[name]['valid'] == computed['valid'], 'performance validity')
            if aa:
                check(stages[name]['passed'] == computed['aa_passed'] and stages[name]['failed_metrics'] == computed['aa_failed_metrics'], 'recorded AA decision')
        regression = [m for m in BOUNDS if (computed['paired_medians'][m] < BOUNDS[m][0] if m == 'commands_per_second'
                      else computed['paired_medians'][m] > BOUNDS[m][1])] if kind == 'AB' and computed['valid'] else []
        cell = {'name': name, 'kind': kind, 'surface': shape[0], 'mode': shape[1], 'workload': shape[2],
                'rows': len(rows), 'raw_sha256': sha(e.read(filename)), 'recomputed': computed,
                'regressions_beyond_declared_tolerance': regression}
        cells.append(cell); index[kind, *shape] = cell
        counts[kind + '_cells'] += 1; counts[kind + '_rows'] += len(rows); counts['all_rows'] += len(rows)
    expected_shapes = {(s, m, w) for s in ['native', 'commands', 'tcp'] for m in ['memory', 'write', 'sync']
                       for w in (spec['memory'] if m == 'memory' else spec['persistent'])}
    check({key[1:] for key in index if key[0] == 'AA'} == expected_shapes, 'complete prespecified AA panel')
    unresolved = []
    for shape in sorted(expected_shapes):
        aa = index['AA', *shape]; passed = aa['recomputed']['aa_passed']; has_ab = ('AB', *shape) in index
        check(passed == has_ab, 'AB iff that exact cell passed AA')
        if not passed:
            skipped = stages['ab-full-' + label + '-' + '-'.join(shape)]
            check(skipped['skipped'] and skipped['summary'] is None and not skipped['valid'], 'explicit skipped receipt')
            unresolved.append({'surface': shape[0], 'mode': shape[1], 'workload': shape[2],
                               'failed_metrics': aa['recomputed']['aa_failed_metrics'],
                               'aa_paired_medians': aa['recomputed']['paired_medians']})
    check(len(result['inconclusive_cells']) == len(unresolved), 'complete unresolved roster')
    controls = check_durability(e, builds)
    return {'label': label, 'artifact': spec, 'counts': dict(counts), 'command_receipts_verified': command_count,
            'all_rows_have_raw_histograms_and_functional_oracles': True,
            'sources': sources, 'untimed_generic_durability_controls': controls,
            'persistent_measurement_rows': sum(reopen.values()), 'reopen_groups': dict(sorted(reopen.items())),
            'unresolved': unresolved, 'cells': cells,
            'negative_cells': [c['name'] for c in cells if c['regressions_beyond_declared_tolerance']],
            'decision': 'hold: valid regressions remain; no whole-path Pareto acceptance',
            'scope': {'cpu_tcp': 'service process only; client CPU not measured',
                      'p99': 'complete batch nearest-rank histogram upper bound',
                      'physical_host_isolation': 'not independently proven; original plans explicitly do not infer it',
                      'ELF_bodies': 'not included; original runner hashes and Cargo linkage checked, not offline rehashed',
                      'sync_unresolved': 'preserved; no AB invented', 'power_loss_proof': False}}

def main():
    parser = argparse.ArgumentParser(); parser.add_argument('--artifacts', type=Path, required=True)
    parser.add_argument('--repo', type=Path, required=True); parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args(); reports = [audit(label, spec, args.artifacts, args.repo) for label, spec in SPECS.items()]
    output = {'schema': 'pr158.session-g.followups.offline-review.v1', 'generated_utc': datetime.now(timezone.utc).isoformat(),
              'checks': CHECKS, 'passed': True, 'reports': reports}
    args.output.write_text(json.dumps(output, ensure_ascii=False, indent=2) + '\n')
    print(json.dumps({'passed': True, 'checks': CHECKS, 'summaries': [{k: r[k] for k in ['label', 'counts', 'persistent_measurement_rows', 'negative_cells', 'decision']} for r in reports]}, ensure_ascii=False))

if __name__ == '__main__':
    main()
