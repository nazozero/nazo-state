#!/usr/bin/env python3
"""Recompute the four original Session G ZIPs using only Python's standard library.

No extraction, Git repository, network, compiler, service or benchmark is used.
--output names a JSON file containing every cell, pair and raw observation.
Archive verification succeeding does not mean the recorded experiments passed.
"""
import argparse
from collections import Counter, defaultdict
import hashlib
import json
import math
from pathlib import Path, PurePosixPath
import re
import statistics
import sys
import zipfile

ARCHIVES = {
    'cloud-smoke-48762154898.zip': {
        'sha256': '4c3f46e6a74e679c8847fe69bbbccb1c22c89dcb6c877f83a3b4d47a77c67f12',
        'bytes': 618368, 'run': 48762154898, 'artifact': 16511587106,
        'expected_status': 'smoke_passed_not_performance'},
    'cloud-hll-full-48764248662.zip': {
        'sha256': 'c349f7a1c2b6d92e1ebb96c0a957a52e0ac4e6373cf2755cf3bcb93b3db3a57c',
        'bytes': 6172384, 'run': 48764248662, 'artifact': 16512548275,
        'expected_status': 'study_complete_with_inconclusive_cells'},
    'cloud-native-screen-48764248662.zip': {
        'sha256': '8d61ebcfdcff0578e3f3cfc572266f97906cc5b16267666cdd6b8428d57b4532',
        'bytes': 7063602, 'run': 48764248662, 'artifact': 16514025609,
        'expected_status': 'study_complete_with_inconclusive_cells'},
    'cloud-zero-first-48764248662.zip': {
        'sha256': '5802818578c9bd95a7aaa93dbb0bea9c50ff938b6f311d9b59dae26b4ba9cfcd',
        'bytes': 805625, 'run': 48764248662, 'artifact': 16513646132,
        'expected_status': 'failed_preserved'},
}
BASE = '3207c15d75d926846fde6d3e368d4de81a4dca3d'
BASE_TREE = 'c91a238e945668baa3a291efc6ee47609bcacc4b'
DRIVER = '1068c4c3392a9737c6031b34d447265da477571333227a1b0c9080e6bca0ca15'
PROFILE = 'research-o3-lto-off-cgu128-debug0'
CORE = sorted('fixed-clock json key-watch persistence probabilistic search timeseries vector'.split())
SERVER = sorted('default probabilistic sentinel timeseries vector'.split())
METRICS = ['commands_per_second', 'primary_commands_per_second', 'p99_us',
           'cpu_ns_per_command', 'rss_kib', 'pss_kib']
AA_BOUNDS = {'commands_per_second': [.95, 1.05], 'cpu_ns_per_command': [.95, 1.05],
             'p99_us': [.85, 1.15], 'rss_kib': [.95, 1.05], 'pss_kib': [.95, 1.05]}
# Product/manifest patch identities were frozen in the original source audit.
# They are checked against the ZIP bytes here, without asking a Git server.
SOURCE_PATCHES = {
    'baseline': 'e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855',
    'topk-cache': '5e3c26270539fc24d50716da93a4e539c7612a857bb2f429ed5498592184b49d',
    'twa': '9b80eea32a109f180b8e2732c57b06174a208f2b91560dd75c3bfda0680affa9',
    'gorilla': '859701a564e0522d10099417d6769f04b71c7a222893e2dc1fd4cb703fcbff33',
    'capacity': '10b2cb6ac5eb8e6db1edb13c21fcf21c0e23d92ce3c6cd01e5624b0dcf384800',
    'topk-zero': '7cb6acbba79857ce4ef7d37a000a27d2a6594aaf69dc162ba336a6f2bea42539',
    'hll': '331bef16c268544f05abd7a1db667d782953d7abaa49331addc85c7b70d607c3',
}
CHECKS = 0


class VerificationError(Exception):
    pass


def require(condition, message):
    global CHECKS
    CHECKS += 1
    if not condition:
        raise VerificationError(message)


def sha(data):
    return hashlib.sha256(data).hexdigest()


def close(actual, expected, message):
    require(math.isclose(actual, expected, rel_tol=1e-12, abs_tol=0.0), message)


def finite_positive(value):
    return value is not None and math.isfinite(value) and value > 0


def source_key(source):
    return json.dumps(source, sort_keys=True, separators=(',', ':'))


def ratios_for(rows):
    blocks = sorted({row['block'] for row in rows})
    paired = {}
    for row in rows:
        identity = row['block'], row['role']
        require(identity not in paired, 'Duplicate pair member: ' + str(identity))
        paired[identity] = row
    ratios, unknown = {}, {}
    for metric in METRICS:
        values, reasons = [], []
        for block in blocks:
            a, b = paired.get((block, 'control')), paired.get((block, 'candidate'))
            value, reason = None, None
            if a is None or b is None:
                reason = 'missing_pair_member'
            elif not finite_positive(a[metric]):
                reason = 'zero_negative_or_nonfinite_control'
            elif not finite_positive(b[metric]):
                reason = 'zero_negative_or_nonfinite_candidate'
            else:
                value = b[metric] / a[metric]
                if not math.isfinite(value):
                    value, reason = None, 'nonfinite_ratio'
            values.append(value)
            if reason:
                reasons.append({'block': block, 'reason': reason})
        ratios[metric], unknown[metric] = values, reasons
    medians = {metric: statistics.median(values) if values and all(v is not None for v in values) else None
               for metric, values in ratios.items()}
    complete = bool(blocks) and len(paired) == 2 * len(blocks)
    valid = complete and all(row['minimum_samples_met'] and row['time_target_met'] and row['p99_reportable']
                             for row in rows) and all(finite_positive(medians[m]) for m in AA_BOUNDS)
    failed = [metric for metric, (low, high) in AA_BOUNDS.items()
              if not finite_positive(medians[metric]) or not low <= medians[metric] <= high]
    return {'blocks': blocks, 'ratios': ratios, 'paired_medians': medians, 'unknown_ratios': unknown,
            'complete_pairs': complete, 'valid_performance': valid,
            'all_sample_and_time_gates_met': complete and all(r['minimum_samples_met'] and r['time_target_met'] for r in rows),
            'all_p99_reportable': complete and all(r['p99_reportable'] for r in rows),
            'aa_failed_metrics': failed, 'aa_passed': valid and not failed}


class Archive:
    def __init__(self, path, expected):
        self.path, self.expected = path, expected
        with path.open('rb') as stream:
            hasher = hashlib.sha256()
            for chunk in iter(lambda: stream.read(1024 * 1024), b''):
                hasher.update(chunk)
            actual = hasher.hexdigest()
        require(actual == expected['sha256'], path.name + ': ZIP SHA256 differs')
        require(path.stat().st_size == expected['bytes'], path.name + ': ZIP byte length differs')
        self.zip = zipfile.ZipFile(path)
        self.names = set(self.zip.namelist())
        require(len(self.names) == len(self.zip.namelist()), path.name + ': duplicate ZIP member')
        self.declaration, self.result = self.json('declaration.json'), self.json('result.json')
        first = next(name for name in sorted(self.names) if name.startswith('sources/') and name.endswith('/source.json'))
        self.remote = PurePosixPath(self.json(first)['whole_diff']['path'].split('/sources/')[0])
        self.unavailable = []

    def bytes(self, name):
        return self.zip.read(str(name))

    def json(self, name):
        return json.loads(self.bytes(name))

    def locate(self, recorded):
        return str(PurePosixPath(recorded).relative_to(self.remote))

    def receipt(self, item, allow_absent=False):
        name = self.locate(item['path'])
        if name not in self.names:
            require(allow_absent, self.path.name + ': receipt body missing: ' + name)
            self.unavailable.append({'member': name, 'record': item, 'body_available': False})
            return None
        raw = self.bytes(name)
        require(sha(raw) == item['sha256'], self.path.name + ': receipt hash differs: ' + name)
        if 'bytes' in item:
            require(len(raw) == item['bytes'], self.path.name + ': receipt length differs: ' + name)
        return raw


def source_checks(archive):
    builds, registry, records = {}, {}, []
    for name in sorted(archive.names):
        if not (name.startswith('sources/') and name.endswith('/source.json')):
            continue
        source = archive.json(name)
        label = source['name']
        require(source['baseline_head'] == BASE and source['baseline_tree'] == BASE_TREE, 'Source baseline differs')
        patch = archive.receipt(source['whole_diff'])
        require(sha(patch) == SOURCE_PATCHES[label], label + ': frozen whole product patch differs')
        recipes = [[x['parent'], x['commit'], x['paths']] for x in source['recipes']]
        require(recipes == archive.declaration['recipes'][label], label + ': recipe differs from declaration')
        products = set()
        for recipe in source['recipes']:
            archive.receipt(recipe['patch'])
            products.update(recipe['paths'])
        changed = set(re.findall(r'^diff --git a/([^\n]+) b/', patch.decode(), re.MULTILINE))
        require(changed == products | ({'docs/convergence/source-manifest.json'} if products else set()),
                label + ': unannounced source file changed')
        smoke_v1 = archive.path.name == 'cloud-smoke-48762154898.zip'
        archive.receipt(source['source_manifest'], allow_absent=smoke_v1)
        for item in source.get('cargo_metadata', source.get('cargo_root', {})).values():
            archive.receipt(item, allow_absent=smoke_v1)
        stage = PurePosixPath(name).parent.name
        build = archive.json('builds/' + stage + '/manifest.json')
        require(build['complete'] and build['source']['head'] == BASE and build['source']['tree'] == BASE_TREE,
                label + ': incomplete or different source build')
        require(build['source']['diff_sha256'] == sha(patch) and build['source']['untracked'] == {}, 'Build source identity differs')
        require(archive.bytes('builds/' + stage + '/source.patch') == patch, 'Build and selected source patches differ')
        require(build['profile'] == PROFILE and build['driver_source_sha256'] == DRIVER, 'Build profile/driver differs')
        require(build['repository'] == str(archive.remote / 'source'), 'Build source path differs within runner')
        require(build['reused_cargo_json'] is None, 'Unexpected reused first-party Cargo receipt')
        expected_targets = [('nazo_state', CORE)] + ([] if build['native_only'] else
                            [('nazo_state_server', SERVER), ('nazo-state-server', SERVER)])
        for target, features in expected_targets:
            values = [x for x in build['artifacts'] if x.get('target', {}).get('name') == target]
            require(bool(values), 'Missing Cargo target: ' + target)
            require(all(sorted(x['features']) == features and not x['fresh'] for x in values), 'Feature/freshness differs: ' + target)
            require(all(x['profile']['opt_level'] == '3' and x['profile']['debuginfo'] == 0 and
                        not x['profile']['debug_assertions'] for x in values), 'Cargo profile differs: ' + target)
        for key, value in {'CARGO_INCREMENTAL': '0', 'CARGO_BUILD_JOBS': '2', 'CARGO_PROFILE_RELEASE_OPT_LEVEL': '3',
                           'CARGO_PROFILE_RELEASE_LTO': 'off', 'CARGO_PROFILE_RELEASE_DEBUG': '0',
                           'CARGO_PROFILE_RELEASE_CODEGEN_UNITS': '128'}.items():
            require(build['environment'][key] == value, 'Compiler environment differs: ' + key)
        require(build['commands'][0][1:4] == ['clean', '--release', '--offline'], 'Missing first-party clean')
        builds[label] = build
        registry[source_key(build['source'])] = label
        binary_records = {}
        for binary, item in build['binaries'].items():
            member = archive.locate(item['path'])
            available = member in archive.names
            if available:
                require(sha(archive.bytes(member)) == item['sha256'], 'ELF hash differs')
            binary_records[binary] = {'record': item, 'body_available': available}
        records.append({'name': label, 'source_record': source, 'source_identity': build['source'],
                        'profile': build['profile'], 'actual_feature_targets': expected_targets,
                        'recorded_binary_identities': binary_records, 'whole_patch_verified': True})
    return builds, registry, records


def check_row(archive, row, plan, registry):
    args = plan['arguments']
    manifest = plan['manifests'][row['role']]
    require(row['source'] == manifest['source'], 'Raw row source differs from its role manifest')
    actual_source = registry[source_key(row['source'])]
    expected = (plan['manifests']['control']['binaries']['wire-driver'] if row['surface'] == 'tcp' else
                manifest['binaries']['native-driver' if row['surface'] == 'native' else 'commands-driver'])
    require(row['driver_sha256'] == expected['sha256'], 'Observed driver hash differs')
    require(row['profile'] == PROFILE and not row['debug_assertions'], 'Unexpected measured profile')
    require(row['final_state_verified'] and row['samples'] > 0, 'Missing functional/sample evidence')
    require(row['mode'] == row['effective_mode'], 'Requested/effective durability modes differ')
    require(row['commands'] == row['samples'] * row['batch_commands'], 'Command denominator differs')
    require(row['completed_batches'] == row['samples'] + args['warmup_batches'], 'Warmup denominator differs')
    require(row['minimum_samples_met'] == (row['samples'] >= args['min_samples']), 'Minimum-sample flag differs')
    require(row['time_target_met'] == (row['seconds'] >= args['ms'] / 1000), 'Duration flag differs')
    require(row['p99_reportable'] == (row['samples'] >= 1000 and not row['debug_assertions']), 'P99 reporting flag differs')
    close(row['commands_per_second'], row['commands'] / row['seconds'], 'Command throughput calculation differs')
    close(row['primary_commands_per_second'], row['primary_commands'] / row['seconds'], 'Primary throughput differs')
    require(row['cpu_total_ns'] == row['process_sample_after']['cpu_ns'] - row['process_sample_before']['cpu_ns'],
            'CPU delta differs from original samples')
    close(row['cpu_ns_per_command'], row['cpu_total_ns'] / row['commands'], 'CPU per command differs')
    close(row['cpu_ns_per_primary_command'], row['cpu_total_ns'] / row['primary_commands'], 'CPU per primary differs')
    for metric in ['rss_kib', 'pss_kib', 'peak_rss_kib']:
        require(row[metric] == row['process_sample_after'][metric], 'Memory sample attribution differs: ' + metric)
    raw_histogram = archive.bytes(archive.locate(row['histogram']))
    require(sha(raw_histogram) == row['histogram_sha256'], 'Histogram SHA256 differs')
    bins = [tuple(map(int, line.split())) for line in raw_histogram.decode().splitlines()]
    require(all(n > 0 for _, n in bins) and bins == sorted(bins), 'Histogram ordering/count differs')
    require(sum(n for _, n in bins) == row['samples'], 'Histogram sample count differs')
    for percentile in (50, 99):
        rank = (row['samples'] * percentile + 99) // 100
        for upper, count in bins:
            rank -= count
            if rank <= 0:
                require(upper / 1000 == row[f'p{percentile}_us'], 'Histogram quantile differs')
                break
    if row['mode'] != 'memory':
        require(row['reopen'] == {'reopen_verified': True, 'final_checksum': row['final_checksum']},
                'Reopened acknowledged state differs')
        require(row['wal_file_bytes'] is not None and row['wal_file_bytes'] >= 8, 'Missing recorded WAL length')
        require(row['wal_file_bytes'] <= args['max_wal_mib'] * 1024 * 1024, 'WAL exceeded declared total budget')
        require(row['wal_file_bytes'] <= row['wal_setup_bound'] + row['completed_batches'] * row['wal_bound_per_batch'],
                'WAL exceeded its original recorded setup/batch bound')
    return actual_source


def durability_checks(archive, builds, registry):
    cases = []
    for name in sorted(archive.names):
        if not (name.startswith('durability/') and name.endswith('/report.json')):
            continue
        report = archive.json(name)
        require(report['passed'] and report['not_performance'] and report['power_loss_proof'] is False, 'Untimed reopen report differs')
        require(report['manifest'] in builds.values(), 'Reopen build differs')
        source = registry[source_key(report['manifest']['source'])]
        surfaces = ['native'] if report['manifest']['native_only'] else ['native', 'commands', 'tcp']
        require({(x['surface'], x['mode']) for x in report['cases']} ==
                {(s, m) for s in surfaces for m in ['write', 'sync']}, 'Untimed reopen matrix incomplete')
        for case in report['cases']:
            require(case['passed'] and case['snapshot_bytes_exact'], 'Untimed reopened snapshot differs')
            require(case['rng_encoding_verified'] == (case['surface'] == 'native'), 'RNG scope differs')
            snapshots, outputs = [], []
            for invocation in case['invocations']:
                require(invocation['exit_code'] == 0, 'Durability invocation failed')
                value = invocation['result']
                require(value['series_samples_verified'] == 17 and value['topk_count_verified'] == 100039
                        and value['kv_tail_verified'], 'Untimed final-state fixture differs')
                filename = str(PurePosixPath(name).parent / (case['surface'] + '-' + case['mode']) /
                               (invocation['phase'] + '.snapshot'))
                raw = archive.bytes(filename)
                require(sha(raw) == invocation['snapshot_sha256'] and len(raw) == invocation['snapshot_bytes'],
                        'Untimed snapshot bytes/hash differ')
                snapshots.append(raw)
                outputs.append({k: v for k, v in value.items() if k != 'setup'})
            require(len(snapshots) == 2 and snapshots[0] == snapshots[1] and outputs[0] == outputs[1],
                    'Untimed before/reopen evidence differs')
            cases.append({'actual_source': source, 'source_identity': report['manifest']['source'],
                          'generic_ts_topk_kv_fixture_not_hll_workload': True,
                          'surface': case['surface'], 'mode': case['mode'], 'passed': True,
                          'snapshot_sha256': sha(snapshots[0]), 'snapshot_bytes': len(snapshots[0]),
                          'rng_encoding_verified': case['rng_encoding_verified'], 'reopen_kind': case['reopen_kind']})
    return cases


def archive_checks(archive):
    declaration, result = archive.declaration, archive.result
    require(result['status'] == archive.expected['expected_status'], 'Unexpected historical experiment status')
    require(declaration['baseline']['commit'] == BASE and declaration['baseline']['tree'] == BASE_TREE, 'Declared baseline differs')
    require(declaration['driver_sha256'] == DRIVER, 'Declared driver differs')
    require(declaration['aa_bounds_inclusive'] == AA_BOUNDS, 'Historical A/A thresholds differ')
    require(declaration['pairs'] == 4 and declaration['seed'] == 15813, 'Historical pair contract differs')
    require(declaration['schedule_per_cell'] == [['control', 'candidate'], ['candidate', 'control']] * 2,
            'Historical balanced order differs')
    for item in archive.json('harness-manifest.json').values():
        archive.receipt(item)
    builds, registry, sources = source_checks(archive)
    stages = {item['name']: item for item in result['stages']}
    cells, index, missing_summaries = [], {}, []
    reopen_groups = defaultdict(list)
    all_reopen_groups, kv_reopen_groups = defaultdict(list), defaultdict(list)
    totals = Counter()
    for filename in sorted(archive.names):
        if not (filename.startswith('runs/') and filename.endswith('/runs.jsonl')):
            continue
        directory = PurePosixPath(filename).parent
        name = directory.name
        plan = archive.json(str(directory / 'plan.json'))
        args = plan['arguments']
        rows = [json.loads(line) for line in archive.bytes(filename).decode().splitlines()]
        smoke, aa = name.startswith('smoke-'), name.startswith('aa-')
        require(smoke or aa or name.startswith('ab-'), 'Unknown cell kind')
        require(args['blocks'] == (1 if smoke else 4) and len(rows) == (2 if smoke else 8), 'Missing original observation')
        require(args['seed'] == 15813 and args['ms'] == (1 if smoke else 1000 if aa else 1500), 'Window/seed differs')
        require(plan['driver_sha256'] == DRIVER, 'Cell driver source differs')
        order = [['control', 'candidate']] if smoke else declaration['schedule_per_cell']
        expected_schedule = [[block, role, [rows[0]['surface'], rows[0]['mode'], rows[0]['workload']]]
                             for block, pair in enumerate(order) for role in pair]
        require(plan['schedule'] == expected_schedule, 'Original schedule differs')
        require(all(m in builds.values() for m in plan['manifests'].values()), 'Cell build receipt differs')
        if smoke or aa:
            require(plan['manifests']['control'] == plan['manifests']['candidate'], 'A/A or smoke arms differ')
        if not smoke:
            candidates = [candidate for candidate in declaration['control']
                          if name.startswith(('aa-native-' + candidate + '-', 'ab-native-' + candidate + '-',
                                              'aa-full-' + candidate + '-', 'ab-full-' + candidate + '-'))]
            require(len(candidates) == 1, 'Cannot identify declared candidate')
            candidate = candidates[0]
            control = declaration['control'][candidate]
            require(plan['manifests']['control'] == builds[control], 'Wrong actual A/A/A-B control source')
            if not aa:
                require(plan['manifests']['candidate'] == builds[candidate], 'Wrong actual A/B candidate source')
        actual_sources = []
        for row, scheduled in zip(rows, expected_schedule):
            require([row['block'], row['role'], [row['surface'], row['mode'], row['workload']]] == scheduled,
                    'Raw observation order/identity differs')
            source = check_row(archive, row, plan, registry)
            actual_sources.append(source)
            if row['mode'] != 'memory':
                totals['performance_oracle_reopens'] += 1
                reference = {'cell': name, 'block': row['block'], 'role_label': row['role'],
                             'surface': row['surface'], 'mode': row['mode'], 'workload': row['workload'],
                             'source_identity': row['source'], 'final_checksum': row['final_checksum']}
                all_reopen_groups[source].append(reference)
                if row['workload'].startswith('hll-'):
                    reopen_groups[source].append(reference)
                if row['workload'].startswith('kv-'):
                    kv_reopen_groups[source].append(reference)
        computed = ratios_for(rows)
        summary_name = str(directory / 'summary.json')
        recorded = None
        if summary_name in archive.names:
            summaries = archive.json(summary_name)
            require(len(summaries) == 1, 'More than one case summary')
            recorded = summaries[0]
            # The historical summarizer allowed a zero numerator, producing a
            # literal zero ratio in short smoke. Verify that original arithmetic
            # separately; never reinterpret it as known zero CPU cost.
            pairs = {(row['block'], row['role']): row for row in rows}
            legacy_ratios = {}
            for metric in METRICS:
                values = []
                for block in computed['blocks']:
                    denominator = pairs[block, 'control'][metric]
                    numerator = pairs[block, 'candidate'][metric]
                    require(denominator != 0, 'Existing old summary cannot have a zero denominator')
                    values.append(numerator / denominator)
                legacy_ratios[metric] = values
            legacy_medians = {metric: statistics.median(values) for metric, values in legacy_ratios.items()}
            require(recorded['ratios'] == legacy_ratios and recorded['paired_medians'] == legacy_medians,
                    'Historical arithmetic summary differs from its raw observations: ' + name)
            if legacy_ratios != computed['ratios']:
                require(smoke and all(legacy_ratios[m] == computed['ratios'][m]
                                     for m in METRICS if m != 'cpu_ns_per_command'),
                        'Unknown historical metric must not be silently accepted as performance')
            for key in ['blocks', 'all_sample_and_time_gates_met', 'all_p99_reportable']:
                require(recorded[key] == computed[key], 'Recorded summary differs from raw recomputation: ' + name + ':' + key)
        else:
            require(archive.path.name == 'cloud-zero-first-48764248662.zip' and
                    name == 'smoke-control-topk-cache-tcp-kv-set', 'Unexpected missing summary')
            require(smoke and all(row['cpu_ns_per_command'] == 0 for row in rows), 'Historical CPU-zero fixture differs')
            require(computed['ratios']['cpu_ns_per_command'] == [None] and
                    computed['paired_medians']['cpu_ns_per_command'] is None, 'CPU zero must stay unknown')
            missing_summaries.append(name)
        if not smoke:
            require(stages[name]['valid'] == computed['valid_performance'], 'Recorded scientific validity differs')
            if aa:
                require(stages[name]['passed'] == computed['aa_passed'] and
                        stages[name]['failed_metrics'] == computed['aa_failed_metrics'], 'Actual A/A gate differs')
        regression = []
        if not smoke and not aa and computed['valid_performance']:
            median = computed['paired_medians']
            regression = [metric for metric in AA_BOUNDS
                          if (median[metric] < .95 if metric == 'commands_per_second' else median[metric] > AA_BOUNDS[metric][1])]
        cell = {'name': name, 'kind': 'smoke' if smoke else 'AA' if aa else 'AB',
                'surface': rows[0]['surface'], 'mode': rows[0]['mode'], 'workload': rows[0]['workload'],
                'performance_claim_allowed': not smoke and computed['valid_performance'],
                'smoke_timing_has_no_performance_attribution': smoke,
                'raw_jsonl_sha256': sha(archive.bytes(filename)),
                'original_summary_available': recorded is not None,
                'original_recorded_summary': recorded,
                'actual_source_for_each_observation': actual_sources,
                'recomputed': computed, 'regressions_beyond_declared_tolerance': regression,
                'observations': rows}
        cells.append(cell)
        index[name] = cell
        totals['cells'] += 1
        totals['rows'] += len(rows)
        totals['histograms_verified'] += len(rows)
        totals['smoke_cells' if smoke else 'aa_cells' if aa else 'ab_cells'] += 1
        totals['smoke_rows' if smoke else 'performance_rows'] += len(rows)
        totals['unknown_smoke_metric_medians'] += sum(v is None for v in computed['paired_medians'].values()) if smoke else 0
    omitted_ab = []
    for name, cell in index.items():
        if cell['kind'] != 'AA':
            continue
        ab_name = 'ab-' + name.removeprefix('aa-')
        passed = cell['recomputed']['aa_passed']
        require((ab_name in index) == passed, 'Actual missing/executed AB differs from raw A/A gate')
        if not passed:
            require(stages[ab_name].get('skipped') is True, 'Missing explicit skipped-AB evidence')
            omitted_ab.append({'name': ab_name, 'aa_cell': name, 'aa_failed_metrics': cell['recomputed']['aa_failed_metrics'],
                               'all_sample_and_time_gates_met': cell['recomputed']['all_sample_and_time_gates_met'],
                               'all_p99_reportable': cell['recomputed']['all_p99_reportable']})
    derived_inconclusive = {name for name, cell in index.items() if cell['kind'] == 'AA' and not cell['recomputed']['aa_passed'] or
                            cell['kind'] == 'AB' and not cell['recomputed']['valid_performance']}
    require(derived_inconclusive == {x['stage'] for x in result.get('inconclusive_cells', [])}, 'Reported inconclusive cells differ')
    promotions = {}
    if result['phase'] == 'native-screen':
        for candidate, workloads in declaration['panels'].items():
            panel = [index.get(f'ab-native-{candidate}-native-memory-{workload}') for workload in workloads]
            valid = all(cell and cell['recomputed']['valid_performance'] for cell in panel)
            safe = bool(valid and all(not cell['regressions_beyond_declared_tolerance'] for cell in panel))
            wins = [cell['workload'] for cell in panel if cell and cell['recomputed']['valid_performance'] and
                    cell['workload'] in declaration['primary_cases'][candidate] and
                    (cell['recomputed']['paired_medians']['commands_per_second'] > 1.05 or
                     cell['recomputed']['paired_medians']['cpu_ns_per_command'] < .95 or
                     cell['recomputed']['paired_medians']['p99_us'] < .85)]
            promotion = {'eligible_for_service': safe and bool(wins), 'all_native_cells_valid': bool(valid),
                         'no_regression_beyond_tolerance': safe, 'primary_wins': wins, 'accepted': False}
            require(promotion == result['promotions'][candidate], 'Recorded Native screening outcome differs')
            promotions[candidate] = promotion
    historical_failure = None
    if archive.path.name == 'cloud-zero-first-48764248662.zip':
        require(set(builds) == {'topk-cache'} and all(cell['kind'] == 'smoke' for cell in cells),
                'Unexpected zero candidate execution in failed full study')
        require(missing_summaries == ['smoke-control-topk-cache-tcp-kv-set'], 'Historical failed cell differs')
        error_files = [name for name in archive.names if name.startswith('commands/') and name.endswith('/stderr')
                       and b'ZeroDivisionError' in archive.bytes(name)]
        require(len(error_files) == 1 and b'division by zero' in archive.bytes(error_files[0]),
                'Original arithmetic exception is absent')
        historical_failure = {'type': 'harness_summary_zero_denominator', 'original_stderr_member': error_files[0],
            'original_stderr_sha256': sha(archive.bytes(error_files[0])),
            'both_actual_cpu_ns_per_command': [0, 0], 'recomputed_cpu_ratio': None,
            'full_zero_candidate_built': False, 'full_zero_candidate_measured': False,
            'scope': 'This failed full-topk-zero job only; the separate Native-screen ZIP did execute TopK-zero.',
            'is_performance_counterexample': False, 'not_relabelled_as_product_failure': True}
    durability = durability_checks(archive, builds, registry)
    require(bool(durability) or archive.path.name == 'cloud-zero-first-48764248662.zip', 'Missing independent reopen controls')
    return {'archive': archive.path.name, 'archive_sha256': archive.expected['sha256'],
            'archive_bytes': archive.expected['bytes'], 'github_run_id': archive.expected['run'],
            'github_artifact_id': archive.expected['artifact'], 'phase': result['phase'],
            'experiment_status_preserved': result['status'], 'integrity_and_recomputation_passed': True,
            'source_build_records': sources, 'unavailable_recorded_bodies': archive.unavailable,
            'totals': dict(totals), 'cells': cells, 'missing_ab_due_to_actual_aa': omitted_ab,
            'recomputed_native_screening': promotions, 'historical_failure': historical_failure,
            'generic_acknowledged_reopen_controls': durability,
            'hll_workload_reopens_by_actual_source': {
                source: {'count': len(rows), 'by_surface_mode': dict(Counter(x['surface'] + '/' + x['mode'] for x in rows)),
                         'rows': rows} for source, rows in sorted(reopen_groups.items())},
            'kv_workload_reopens_by_actual_source': {
                source: {'count': len(rows), 'rows': rows} for source, rows in sorted(kv_reopen_groups.items())},
            'all_workload_reopens_by_actual_source': {
                source: {'count': len(rows), 'by_workload': dict(Counter(x['workload'] for x in rows)), 'rows': rows}
                for source, rows in sorted(all_reopen_groups.items())},
            'acceptance': 'No candidate is accepted by this offline verifier.'}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--evidence-dir', required=True, type=Path,
                        help='bundle directory or its raw/ directory, containing the four frozen ZIP names')
    parser.add_argument('--output', required=True, type=Path, help='new/replaced JSON report file')
    args = parser.parse_args()
    report = {'schema': 'pr158.session-g.first-study.offline-verification.v1',
              'stdlib_only': True, 'new_measurements': False, 'zip_extraction': False,
              'verifier_sha256': sha(Path(__file__).read_bytes()), 'verification_passed': False,
              'archives': [], 'limitations': [
                  'Raw ZIP hashes are pinned to the original GitHub Actions artifact digests.',
                  'Source/ELF identities, feature artifacts and their cross-links are checked. Omitted ELF bytes '
                  'cannot be independently rehashed, and source records do not substitute for unavailable full Git objects.',
                  'The first smoke ZIP omitted its source-manifest and Cargo-root bodies; their original hash records '
                  'are preserved and explicitly reported as unavailable.',
                  'P50/P99 are nearest-rank upper bounds from stored batch-latency histograms, not unquantized per-command latencies.',
                  'CPU zero in short smoke remains unknown. Smoke is functional evidence only.',
                  'No samples are removed, no noise is subtracted, and no absolute performance is pooled across runners.',
                  'Successful temporary WAL files are omitted. Recorded lengths, final-state checksums and reopen '
                  'receipts are audited; this is not a power-loss proof.',
                  'Generic reopen controls verify TimeSeries/TopK/KV fixtures. HLL workload reopens are counted '
                  'separately by actual source identity, never by the word candidate in an A/A role label.']}
    try:
        evidence_dir = args.evidence_dir
        if not all((evidence_dir / name).is_file() for name in ARCHIVES):
            evidence_dir = evidence_dir / 'raw'
        require(all((evidence_dir / name).is_file() for name in ARCHIVES),
                'All four original ZIPs must be together in --evidence-dir or its raw/ child')
        report['input_layout'] = 'raw-subdirectory' if evidence_dir != args.evidence_dir else 'flat'
        for filename, expected in ARCHIVES.items():
            archive = Archive(evidence_dir / filename, expected)
            try:
                report['archives'].append(archive_checks(archive))
            finally:
                archive.zip.close()
        aggregate = Counter()
        for archive in report['archives']:
            aggregate.update(archive['totals'])
        report['totals'] = dict(aggregate)
        report['generic_acknowledged_reopen_controls'] = sum(len(x['generic_acknowledged_reopen_controls']) for x in report['archives'])
        report['verification_passed'] = True
    except Exception as error:
        report['error'] = {'type': type(error).__name__, 'message': str(error)}
    report['checks_completed'] = CHECKS
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(report, ensure_ascii=False, indent=2, allow_nan=False) + '\n', encoding='utf8')
    summary = {key: report[key] for key in ['verification_passed', 'checks_completed']}
    summary.update(report.get('totals', {}))
    summary['generic_acknowledged_reopen_controls'] = report.get('generic_acknowledged_reopen_controls')
    summary['hll_workload_reopens_by_actual_source'] = {
        archive['archive']: {source: item['count'] for source, item in archive['hll_workload_reopens_by_actual_source'].items()}
        for archive in report['archives'] if archive['hll_workload_reopens_by_actual_source']}
    if 'error' in report:
        summary['error'] = report['error']
    print(json.dumps(summary, ensure_ascii=False, indent=2))
    print('Report:', args.output)
    return 0 if report['verification_passed'] else 1


if __name__ == '__main__':
    sys.exit(main())
