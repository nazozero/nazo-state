"""Read-only arithmetic/source audit of the fixed D/#49 75+8 CI artifacts.

No engine commands, compilation, network calls, or database replay occur here.
The artifact root must contain formal/, profile-followup/, the two original
ZIPs, and offline-recomputed/ produced by the fixed upstream analyzer.
"""
from pathlib import Path
from collections import Counter
import argparse
import hashlib
import json
import math
import re
import statistics
import subprocess
import zipfile

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('--artifact-root', required=True)
parser.add_argument('--source-repo', required=True)
parser.add_argument('--output', required=True)
args = parser.parse_args()
ROOT = Path(args.artifact_root)
REPO = Path(args.source_repo)
PIN = '64edb1cb2b4b1203873b284272819c745368bd77'
FINAL = 'fea801e0e62a8936300f9520768d37836c7986ab'
ART = ROOT / 'formal'
receipt = json.loads((ART / 'build-receipt.json').read_text())
sha = lambda b: hashlib.sha256(b).hexdigest()
near = lambda a, b: math.isclose(a, b, rel_tol=1e-10, abs_tol=1e-9)
assert receipt['git_head'] == PIN and receipt['git_status'] == ''
sources_checked = {}
for path, expected in receipt['source_sha256'].items():
    raw = subprocess.run(['git', '-C', str(REPO), 'show', f'{PIN}:{path}'], capture_output=True, check=True).stdout
    assert sha(raw) == expected, path
    sources_checked[path] = expected

histograms = 0
timed_operations = 0
warmup_operations = 0
all_rows = {}
for plan in ['main', 'lifecycle']:
    manifest = json.loads((ART / plan / 'manifest.json').read_text())
    complete = json.loads((ART / plan / 'COMPLETE.json').read_text())
    rows = [json.loads(s) for s in (ART / plan / 'runs.jsonl').read_text().splitlines()]
    expected_n = 75 if plan == 'main' else 8
    assert len(rows) == len(manifest['runs']) == complete['runs'] == expected_n
    assert complete['elf_sha256'] == manifest['receipt']['elf_sha256'] == receipt['elf_sha256']
    assert manifest['receipt'] == receipt
    all_rows[plan] = rows
    previous = None
    for index, (row, expected) in enumerate(zip(rows, manifest['runs']), 1):
        assert row['index'] == index and row['case'] == expected
        assert row['exit_code'] == 0
        assert row['finished_unix'] >= row['started_unix']
        if previous is not None:
            assert row['started_unix'] >= previous
        previous = row['finished_unix']
        result = row['result']
        m = result['measurement']
        expected_ops = 100000 if plan == 'main' else 32768
        assert m['completed'] == expected_ops and m['errors'] == 0
        assert sum(m['worker_completed']) == expected_ops
        assert m['writes'] + m['reads'] == expected_ops
        assert m['logical_writes'] == m['writes'] * (2 if expected['workload'] == 'tx2' else 1)
        assert near(m['operations_per_second'], expected_ops / m['seconds'])
        assert near(m['cpu_ns_per_operation'], m['cpu_seconds_total'] * 1e9 / expected_ops)
        assert near(m['mean_cpu_cores_total'], m['cpu_seconds_total'] / m['seconds'])
        assert near(m['seconds'], max(m['worker_finish_ns']) / 1e9)
        before, after = m['resources_before'], m['resources_after']
        cpu = after['client']['cpu_seconds'] - before['client']['cpu_seconds']
        if after['server'] is not None:
            cpu += after['server']['cpu_seconds'] - before['server']['cpu_seconds']
        assert near(m['cpu_seconds_total'], cpu)
        for side, snap in [('before', before), ('after', after)]:
            for metric in ['rss_kib', 'pss_kib']:
                total = snap['client'][metric] + (snap['server'][metric] if snap['server'] else 0)
                assert m[f'total_{metric}_{side}'] == total
        for part in ['measurement', 'warmup']:
            h = result[part]
            buckets = h['latency_histogram_upper_ns_count']
            n = h['completed']
            assert n == (expected_ops if part == 'measurement' else 1000)
            assert n == sum(v[1] for v in buckets) == h['latency_ns']['samples']
            assert all(type(v) is int and v > 0 for pair in buckets for v in pair)
            assert all(buckets[i - 1][0] < buckets[i][0] for i in range(1, len(buckets)))
            assert all(u % (1 << max(0, u.bit_length() - 11)) == (1 << max(0, u.bit_length() - 11)) - 1 for u, _ in buckets)
            for label, numerator, denominator in [('p50', 1, 2), ('p95', 19, 20), ('p99', 99, 100), ('p999', 999, 1000)]:
                rank = max(1, (numerator * n + denominator - 1) // denominator)
                cumulative = 0
                for upper, count in buckets:
                    cumulative += count
                    if cumulative >= rank:
                        assert upper == h['latency_ns'][label]
                        break
            assert buckets[-1][0] == h['latency_ns']['max']
            histograms += 1
        timed_operations += m['completed']
        warmup_operations += result['warmup']['completed']
        keys = 256 if plan == 'main' else 16384
        assert result['verification']['keys'] == result['recovery']['verified_keys'] == keys
        assert all(result[p]['all_payload_bytes'] and result[p]['cardinality_checked'] for p in ['verification', 'recovery'])

scenarios = [('write', 1, 64), ('write', 4, 64), ('write', 4, 4096), ('tx2', 4, 64), ('mixed50', 4, 64)]
expected = Counter((rep, eng, *case) for rep in range(3) for eng in ['baseline', 'candidate', 'kevy', 'redis', 'valkey'] for case in scenarios)
actual = Counter((r['case']['rep'], r['case']['engine'], r['case']['workload'], r['case']['workers'], r['case']['payload']) for r in all_rows['main'])
assert actual == expected
by = {(r['case']['rep'], r['case']['engine'], r['case']['workload'], r['case']['workers'], r['case']['payload']): r['result']['measurement'] for r in all_rows['main']}
paired = []
for work, workers, size in scenarios:
    item = {'workload': work, 'workers': workers, 'payload_bytes': size, 'metrics': {}}
    for label, getter, higher in [('throughput', lambda m: m['operations_per_second'], True), ('cpu_per_operation', lambda m: m['cpu_ns_per_operation'], False), ('p95', lambda m: m['latency_ns']['p95'], False), ('p99', lambda m: m['latency_ns']['p99'], False), ('p999', lambda m: m['latency_ns']['p999'], False)]:
        ratios = [getter(by[(rep, 'candidate', work, workers, size)]) / getter(by[(rep, 'baseline', work, workers, size)]) for rep in range(3)]
        item['metrics'][label] = {'same_rep_candidate_over_baseline': ratios, 'median_ratio': statistics.median(ratios), 'regression_repetitions': sum(v < 1 if higher else v > 1 for v in ratios)}
    paired.append(item)

published_equal = {}
for name in ['summary.json', 'main_runs.csv', 'lifecycle_runs.csv']:
    raw = subprocess.run(['git', '-C', str(REPO), 'show', f'{FINAL}:research/persistence-minimum-cost/evidence/formal/{name}'], capture_output=True, check=True).stdout
    published_equal[name] = raw == (ROOT / 'offline-recomputed' / name).read_bytes()
assert all(published_equal.values())
profile = json.loads((ROOT / 'profile-followup/profiles/status.json').read_text())
profile_receipt = json.loads((ROOT / 'profile-followup/receipt.json').read_text())
assert profile_receipt['elf_sha256'] == profile['elf_sha256'] == receipt['elf_sha256']
profile_source = 'e8676080c37230c159f8a04925826ec27417c676'
assert profile_receipt['git_head']['stdout'].strip() == profile_source
assert profile_receipt['git_status']['stdout'] == ''
assert profile_receipt['production_and_benchmark_equal_to'] == PIN
for path, expected in profile_receipt['source_sha256'].items():
    raw = subprocess.run(['git', '-C', str(REPO), 'show', f'{profile_source}:{path}'], capture_output=True, check=True).stdout
    assert sha(raw) == expected, path
    if path != 'research/persistence-minimum-cost/profile.sh':
        original = subprocess.run(['git', '-C', str(REPO), 'show', f'{PIN}:{path}'], capture_output=True, check=True).stdout
        assert original == raw, path
profile_details = []
for case in profile['cases']:
    assert case['status'] == 'sampled' and case['record_exit'] == case['decode_exit'] == case['report_exit'] == 0
    p = ROOT / f'profile-followup/profiles/{case["engine"]}-4096.report.txt'
    parsed = []
    report_text = p.read_text()
    assert len(report_text.splitlines()) < 100
    assert int(re.search(r'^# Samples: (\d+)', report_text, re.M)[1]) == case['samples']
    assert '# Total Lost Samples: 0' in report_text
    for line in report_text.splitlines():
        m = re.match(r'^\s*([\d.]+)%\s+(\d+)\s+(\S+)\s+\[[^\]]+\]\s+(.*?)\s*$', line)
        if m:
            parsed.append({'percent': float(m[1]), 'samples': int(m[2]), 'dso': m[3], 'symbol_and_location': m[4]})
    visible_samples = sum(x['samples'] for x in parsed)
    assert 0 < visible_samples <= case['samples']
    for row in parsed:
        assert abs(row['percent'] - 100 * row['samples'] / case['samples']) <= .0051
        assert row['percent'] >= .5
    profile_details.append({'engine': case['engine'], 'samples': case['samples'], 'rows': len(parsed), 'visible_samples': visible_samples, 'samples_omitted_from_display': case['samples'] - visible_samples, 'display_percent_limit': .5, 'display_not_truncated_at_100_lines': True, 'top_symbols': parsed[:8]})
faults = json.loads((ART / 'faults.json').read_text())
assert len(faults['cases']) == 22 and all(c['passed'] for c in faults['cases'])
zip_checks = {}
for p in ROOT.glob('*.zip'):
    with zipfile.ZipFile(p) as archive:
        assert archive.testzip() is None
        assert all(not Path(v).is_absolute() and '..' not in Path(v).parts for v in archive.namelist())
        zip_checks[p.name] = {'sha256': sha(p.read_bytes()), 'bytes': p.stat().st_size, 'members': len(archive.infolist()), 'crc_verified': True}
out = {'verified': True, 'fixed_source': PIN, 'delivery': FINAL, 'source_blobs_checked': len(sources_checked), 'source_sha256': sources_checked, 'profile_source_blobs_checked': len(profile_receipt['source_sha256']), 'profile_source_sha256': profile_receipt['source_sha256'], 'timed_operations': timed_operations, 'warmup_operations': warmup_operations, 'histograms_recomputed_with_integer_ranks': histograms, 'main_rows': len(all_rows['main']), 'lifecycle_rows': len(all_rows['lifecycle']), 'paired_ratios': paired, 'published_replay_outputs_byte_equal': published_equal, 'profile': profile_details, 'fault_cases_recorded_passed': 22, 'actual_ci_elf_bytes_available': False, 'zip_integrity': zip_checks, 'review_script_sha256': sha(Path(__file__).read_bytes()), 'scope': 'Independent offline arithmetic and source audit; no engine execution, database replay or profile recording.'}
Path(args.output).write_text(json.dumps(out, ensure_ascii=False, indent=2) + '\n')
print(json.dumps({k: v for k, v in out.items() if k not in ['source_sha256', 'profile_source_sha256', 'paired_ratios', 'profile']}, ensure_ascii=False))
