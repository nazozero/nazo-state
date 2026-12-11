"""Read-only recomputation of the frozen Native-screen artifact. No driver runs."""
import copy
import hashlib
import json
import math
from pathlib import Path
import re
import statistics
import subprocess

ROOT = Path('/workspace/scratch/82f6a664f763')
DATA = ROOT / 'validation/cloud-native-screen-48764248662'
OUT = ROOT / 'validation/cloud-summary-repair-20261211'
REPO = ROOT / 'g-cloud'
BASE = '3207c15d75d926846fde6d3e368d4de81a4dca3d'
MANIFEST = 'docs/convergence/source-manifest.json'
METRICS = ['commands_per_second', 'primary_commands_per_second', 'p99_us',
           'cpu_ns_per_command', 'rss_kib', 'pss_kib']
REMOTE = Path('/home/runner/work/_temp/pr158-session-g-native-screen')


def read(path):
    return json.loads(path.read_text())


def digest(data):
    return hashlib.sha256(data).hexdigest()


def git(*args):
    return subprocess.check_output(['git', *args], cwd=REPO)


def mapped(path):
    return DATA / Path(path).relative_to(REMOTE)


def verify_receipt(receipt):
    raw = mapped(receipt['path']).read_bytes()
    assert digest(raw) == receipt['sha256'], receipt['path']
    if 'bytes' in receipt:
        assert len(raw) == receipt['bytes'], receipt['path']
    return raw


def sections(patch):
    return {match.group(1): match.group(0) for match in
            re.finditer(r'^diff --git a/([^\n]+) b/[^\n]+\n(?:(?!^diff --git ).)*',
                        patch, re.MULTILINE | re.DOTALL)}


declaration = read(DATA / 'declaration.json')
result = read(DATA / 'result.json')
report = {'kind': 'independent-saved-data-recomputation', 'new_measurements': False,
          'artifact': str(DATA), 'artifact_result_sha256': digest((DATA / 'result.json').read_bytes()),
          'source_checks': {}, 'stage_checks': [], 'promotions': {},
          'limits': ['Original runner ELF files are excluded from this downloaded artifact; '
                     'the audit verifies recorded hashes and their cross-links, not ELF bytes.',
                     'All observations are from one hosted Native-screen runner. '
                     'No absolute values or ratios are combined with other runner jobs.']}
for item in read(DATA / 'harness-manifest.json').values():
    verify_receipt(item)
baseline_manifest_bytes = git('show', f'{BASE}:{MANIFEST}')
baseline_manifest = json.loads(baseline_manifest_bytes)
assert (DATA / 'sources/baseline-native/source-manifest.json').read_bytes() == baseline_manifest_bytes
builds = {}
for directory in sorted((DATA / 'sources').iterdir()):
    source = read(directory / 'source.json')
    name = source['name']
    expected_manifest = copy.deepcopy(baseline_manifest)
    actual_patch = verify_receipt(source['whole_diff']).decode()
    expected_product_sections = {}
    touched = set()
    for recipe in source['recipes']:
        parent, commit, paths = recipe['parent'], recipe['commit'], recipe['paths']
        assert git('show', '-s', '--format=%P', commit).decode().strip() == parent
        assert set(git('diff', '--name-only', parent, commit).decode().splitlines()) == set(paths) | {MANIFEST}
        # The hosted object store chose eight hex digits; the smaller local
        # object store defaults to seven. Pin formatting, not source content.
        assert verify_receipt(recipe['patch']) == git('diff', '--binary', '--abbrev=8', parent, commit, '--', *paths)
        for path in paths:
            raw = git('show', f'{commit}:{path}')
            expected_manifest['files'][path] = {'bytes': len(raw), 'sha256': digest(raw)}
            product = git('diff', '--binary', '--abbrev=8', BASE, commit, '--', path).decode()
            expected_product_sections.update(sections(product))
            touched.add(path)
    actual_sections = sections(actual_patch)
    assert set(actual_sections) == touched | ({MANIFEST} if touched else set()), directory.name
    assert {p: actual_sections[p] for p in touched} == expected_product_sections, directory.name
    assert json.loads(verify_receipt(source['source_manifest'])) == expected_manifest, directory.name
    for path, metadata in source['cargo_metadata'].items():
        assert verify_receipt(metadata) == git('show', f'{BASE}:{path}')
    build = read(DATA / 'builds' / directory.name / 'manifest.json')
    assert build['complete'] and build['native_only'] and build['reused_cargo_json'] is None
    assert build['repository'] == str(REMOTE / 'source')
    assert build['source']['head'] == BASE and build['source']['tree'] == declaration['baseline']['tree']
    assert build['source']['diff_sha256'] == digest(actual_patch.encode())
    assert build['source']['untracked'] == {}
    assert (DATA / 'builds' / directory.name / 'source.patch').read_bytes() == actual_patch.encode()
    assert build['driver_source_sha256'] == declaration['driver_sha256']
    assert build['profile'] == declaration['profile']
    assert build['commands'][0][1:4] == ['clean', '--release', '--offline']
    environment = build['environment']
    for key, value in {'CARGO_INCREMENTAL': '0', 'CARGO_BUILD_JOBS': '2',
                       'CARGO_PROFILE_RELEASE_OPT_LEVEL': '3', 'CARGO_PROFILE_RELEASE_LTO': 'off',
                       'CARGO_PROFILE_RELEASE_DEBUG': '0', 'CARGO_PROFILE_RELEASE_CODEGEN_UNITS': '128'}.items():
        assert environment[key] == value
    assert environment['CARGO_TARGET_DIR'] == str(REMOTE / 'private-target')
    core = [a for a in build['artifacts'] if a['target']['name'] == 'nazo_state' and a['target']['kind'] == ['lib']]
    assert len(core) == 1 and not core[0]['fresh']
    assert sorted(core[0]['features']) == declaration['core_features_exact']
    assert core[0]['profile']['opt_level'] == '3'
    assert core[0]['profile']['debuginfo'] == 0 and not core[0]['profile']['debug_assertions']
    builds[name] = build
    report['source_checks'][name] = {'whole_patch_sha256': digest(actual_patch.encode()),
        'products': sorted(touched), 'cargo_metadata_files': len(source['cargo_metadata']),
        'full_manifest_rows': len(expected_manifest['files']), 'core_features': core[0]['features'],
        'core_fresh': core[0]['fresh'], 'profile': build['profile'],
        'native_driver_recorded_sha256': build['binaries']['native-driver']['sha256'], 'passed': True}

stage_index = {s['name']: s for s in result['stages']}
comparison = {}
raw_rows = 0
histograms = 0
for runfile in sorted((DATA / 'runs').glob('*/runs.jsonl')):
    name = runfile.parent.name
    plan = read(runfile.parent / 'plan.json')
    rows = [json.loads(line) for line in runfile.read_text().splitlines()]
    original = read(runfile.parent / 'summary.json')[0]
    smoke = name.startswith('smoke-')
    aa = name.startswith('aa-')
    args = plan['arguments']
    schedule = plan['schedule']
    assert len(rows) == (2 if smoke else 8)
    assert [x[1] for x in schedule] == (['control', 'candidate'] if smoke else
        ['control', 'candidate', 'candidate', 'control', 'control', 'candidate', 'candidate', 'control'])
    assert args['ms'] == (1 if smoke else 1000 if aa else 1500)
    assert args['seed'] == declaration['seed']
    assert plan['driver_sha256'] == declaration['driver_sha256']
    by_block = {}
    for row, identity in zip(rows, schedule):
        assert [row['block'], row['role'], [row['surface'], row['mode'], row['workload']]] == identity
        assert row['surface'] == 'native' and row['mode'] == 'memory'
        manifest = plan['manifests'][row['role']]
        assert manifest in builds.values()
        assert row['source'] == manifest['source']
        assert row['driver_sha256'] == manifest['binaries']['native-driver']['sha256']
        assert row['profile'] == declaration['profile'] and not row['debug_assertions']
        assert row['final_state_verified']
        assert row['completed_batches'] == row['samples'] + args['warmup_batches']
        assert row['commands'] == row['samples'] * row['batch_commands']
        assert math.isclose(row['commands_per_second'], row['commands'] / row['seconds'], rel_tol=1e-14)
        assert math.isclose(row['cpu_ns_per_command'], row['cpu_total_ns'] / row['commands'], rel_tol=1e-14)
        history = mapped(row['histogram']).read_bytes()
        assert digest(history) == row['histogram_sha256']
        bins = [tuple(map(int, line.split())) for line in history.decode().splitlines()]
        assert sum(n for _, n in bins) == row['samples']
        for percentile in [50, 99]:
            rank = (row['samples'] * percentile + 99) // 100
            for upper, count in bins:
                rank -= count
                if rank <= 0:
                    assert upper / 1000 == row[f'p{percentile}_us']
                    break
        by_block.setdefault(row['block'], {})[row['role']] = row
        histograms += 1
    ratios = {metric: [by_block[b]['candidate'][metric] / by_block[b]['control'][metric]
                        for b in sorted(by_block)] for metric in METRICS}
    medians = {metric: statistics.median(values) for metric, values in ratios.items()}
    assert original['ratios'] == ratios and original['paired_medians'] == medians, name
    valid = all(r['minimum_samples_met'] and r['time_target_met'] and r['p99_reportable']
                and all(math.isfinite(r[m]) and r[m] > 0 for m in METRICS) for r in rows)
    failed = [m for m, (lo, hi) in declaration['aa_bounds_inclusive'].items() if not lo <= medians[m] <= hi]
    if not smoke:
        assert stage_index[name]['valid'] == valid
        if aa:
            assert stage_index[name]['failed_metrics'] == failed
            assert stage_index[name]['passed'] == (valid and not failed)
    check = {'name': name, 'rows': len(rows), 'smoke': smoke, 'valid_performance': False if smoke else valid,
             'raw_sha256': digest(runfile.read_bytes()), 'medians': medians,
             'aa_failed_metrics': failed if aa else [], 'ratios': ratios}
    report['stage_checks'].append(check)
    comparison[name] = check
    raw_rows += len(rows)

for candidate, workloads in declaration['panels'].items():
    cells, wins = [], []
    for workload in workloads:
        prefix = f'native-{candidate}-native-memory-{workload}'
        aa = comparison['aa-' + prefix]
        ab = comparison.get('ab-' + prefix)
        passed = aa['valid_performance'] and not aa['aa_failed_metrics']
        assert (ab is not None) == passed
        if ab is None:
            cells.append(False)
            continue
        expected_control = builds[declaration['control'][candidate]]
        plan = read(DATA / 'runs' / ('ab-' + prefix) / 'plan.json')
        assert plan['manifests']['control'] == expected_control
        assert plan['manifests']['candidate'] == builds[candidate]
        med = ab['medians']
        cells.append(ab['valid_performance'] and med['commands_per_second'] >= .95 and
                     all(med[m] <= declaration['aa_bounds_inclusive'][m][1]
                         for m in ['cpu_ns_per_command', 'p99_us', 'rss_kib', 'pss_kib']))
        if workload in declaration['primary_cases'][candidate] and ab['valid_performance'] and (
            med['commands_per_second'] > 1.05 or med['cpu_ns_per_command'] < .95 or med['p99_us'] < .85):
            wins.append(workload)
    promotion = {'eligible_for_service': all(cells) and bool(wins),
                 'all_native_cells_valid': all(comparison.get(f'ab-native-{candidate}-native-memory-{w}', {}).get('valid_performance', False)
                                               for w in workloads),
                 'no_regression_beyond_tolerance': all(cells), 'primary_wins': wins, 'accepted': False}
    assert promotion == result['promotions'][candidate]
    report['promotions'][candidate] = promotion

report.update(raw_rows=raw_rows, histograms_verified=histograms, stage_directories=len(comparison),
              aa_cells=sum(n.startswith('aa-') for n in comparison),
              ab_cells=sum(n.startswith('ab-') for n in comparison),
              smoke_cells=sum(n.startswith('smoke-') for n in comparison),
              inconclusive_cells=result['inconclusive_cells'], all_checks_passed=True)
output = OUT / 'native-screen-independent-audit.json'
output.write_text(json.dumps(report, ensure_ascii=False, indent=2) + '\n')
print(json.dumps({k: report[k] for k in ['raw_rows', 'histograms_verified', 'stage_directories',
    'aa_cells', 'ab_cells', 'smoke_cells', 'promotions', 'inconclusive_cells', 'all_checks_passed']}, indent=2))
print('Evidence:', output, 'SHA256:', digest(output.read_bytes()))
for candidate, workloads in declaration['panels'].items():
    for workload in workloads:
        ab = comparison.get(f'ab-native-{candidate}-native-memory-{workload}')
        if ab is not None:
            m = ab['medians']
            print(candidate, workload, 'throughput', round(m['commands_per_second'], 6),
                  'p99', round(m['p99_us'], 6), 'cpu', round(m['cpu_ns_per_command'], 6))
