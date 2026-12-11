#!/usr/bin/env python3
"""Additional independent descriptive analysis of the frozen tracking panel."""
from collections import Counter
import hashlib
import json
from pathlib import Path
import statistics

ROOT = Path('/workspace/scratch/8dd9d871cc6a')
ART = ROOT / 'validation/remote-study-a5f2d4a4/tracking'
OUT = Path(__file__).resolve().parent
METRICS = ['commands_per_second', 'cpu_ns', 'client_cpu_ns_per_command',
           'total_cpu_ns_per_command', 'p99_us', 'rss_kib', 'pss_kib',
           'client_rss_kib', 'client_pss_kib', 'total_rss_kib', 'total_pss_kib']


def read(name):
    return json.loads((ART / name).read_text())


def rows(name):
    return [json.loads(line) for line in (ART / name).read_text().splitlines()]


def median(xs):
    return statistics.median(xs)


def quantile(hist, percentile):
    rank = (sum(hist.values()) * percentile + 99) // 100
    for endpoint, count in sorted(hist.items()):
        rank -= count
        if rank <= 0:
            return endpoint / 1000
    raise AssertionError('empty histogram')


def audit_rows(run_rows, phase):
    counts = Counter()
    for row in run_rows:
        directory = ART / 'runs' / phase / 'samples' / Path(row['raw_evidence']).name
        recorded = json.loads((directory / 'row.json').read_text())
        assert recorded == row
        history = list(directory.glob('passed-*'))
        assert len(history) == 1
        d = history[0]
        combined = Counter()
        for index, client in enumerate(row['samples']):
            hist = Counter()
            for line in (d / 'hist' / str(index)).read_text().splitlines():
                ns, count = map(int, line.split())
                hist[ns] += count
            assert sum(hist.values()) == client['batches']
            assert quantile(hist, 50) == client['p50_us']
            assert quantile(hist, 99) == client['p99_us']
            assert client['commands'] == client['batches'] * row['pipeline']
            assert client['seconds'] >= 1 and client['batches'] >= 1000
            combined.update(hist)
            counts['clients'] += 1
            counts['client_batches'] += client['batches']
        assert sum(combined.values()) == row['batches']
        assert quantile(combined, 50) == row['p50_us']
        assert quantile(combined, 99) == row['p99_us']
        assert sum(c['commands'] for c in row['samples']) == row['commands']
        delta = sum(c['after']['cpu_ns'] - c['before']['cpu_ns'] for c in row['client_boundary_samples'])
        assert delta / row['commands'] == row['client_cpu_ns_per_command']
        assert abs(row['cpu_ns'] + row['client_cpu_ns_per_command'] - row['total_cpu_ns_per_command']) < 1e-8
        counts['rows'] += 1
        counts['commands'] += row['commands']
        counts['persistent_rows'] += row['mode'] != 'memory'
        if row['mode'] != 'memory':
            assert row['reopen_verified'] and row['reopen_kind'] == 'service SIGKILL then open'
    return dict(counts)


aa = rows('runs/all-cases-aa/runs.jsonl')
ab = rows('runs/all-cases-ab/runs.jsonl')
validation = {'aa': audit_rows(aa, 'all-cases-aa'), 'ab': audit_rows(ab, 'all-cases-ab')}
config = read('configs/all-cases-ab.json')
aa_config = read('configs/all-cases-aa.json')
cases = []
for case in config['cases']:
    label = case['label']
    gathered = {}
    for phase, data, cfg in [('aa', aa, aa_config), ('ab', ab, config)]:
        role_names = list(cfg['roles'])
        selected = [row for row in data if row['case']['label'] == label]
        ratios = {metric: [] for metric in METRICS}
        pairs = []
        for n in range(len(cfg['first_roles'])):
            pair = [row for row in selected if row['pair'] == n]
            by_role = {row['role']: row for row in pair}
            assert len(pair) == 2 and set(by_role) == set(role_names)
            computed = {m: by_role[role_names[1]][m] / by_role[role_names[0]][m] for m in METRICS}
            pairs.append({'pair': n, 'order': [row['role'] for row in pair], 'ratios': computed})
            for m in METRICS:
                ratios[m].append(computed[m])
        gathered[phase] = {'pairs': pairs,
            'metrics': {m: {'median_ratio': median(v), 'min_ratio': min(v), 'max_ratio': max(v),
                'improved_pairs': sum(x > 1 if m == 'commands_per_second' else x < 1 for x in v),
                'ratios': v} for m, v in ratios.items()},
            'absolute_medians': {role: {m: median(r[m] for r in selected if r['role'] == role) for m in METRICS}
                for role in role_names},
            'per_client_seconds_range': [min(s['seconds'] for r in selected for s in r['samples']),
                max(s['seconds'] for r in selected for s in r['samples'])],
            'per_client_batches_range': [min(s['batches'] for r in selected for s in r['samples']),
                max(s['batches'] for r in selected for s in r['samples'])]}
    cases.append({'case': case, **gathered})

manifest_a = read('builds/baseline/manifest.json')
manifest_b = read('builds/tracking/manifest.json')
freeze_a = read('builds/baseline/freeze.json')
freeze_b = read('builds/tracking/freeze.json')
assert freeze_a['validated_contract'] == freeze_b['validated_contract']
assert freeze_a['source_path'] == freeze_b['source_path']
assert manifest_a['core_rlib']['sha256'] == manifest_b['core_rlib']['sha256']
hashes_a = {Path(r['path']).name: r['sha256'] for r in freeze_a['immutable_artifacts']}
hashes_b = {Path(r['path']).name: r['sha256'] for r in freeze_b['immutable_artifacts']}
different = {name: [hashes_a.get(name), hashes_b.get(name)] for name in sorted(set(hashes_a) | set(hashes_b))
             if hashes_a.get(name) != hashes_b.get(name)}
out = {'source_run': 48767846324, 'source_job': 149924037368,
       'archive_sha256': '4062f8a74072e56bf5f4242df40fb5a501973a517553db22640081fdb9b001a0',
       'additional_validation': validation, 'resources': config['resources'],
       'build': {'same_source_path': freeze_a['source_path'],
           'same_contract': freeze_a['validated_contract'],
           'core_rlib_sha256': manifest_a['core_rlib']['sha256'],
           'baseline_server_sha256': manifest_a['server']['sha256'],
           'candidate_server_sha256': manifest_b['server']['sha256'],
           'changed_immutable_artifact_receipts': different,
           'elf_bytes_not_uploaded': True},
       'cases': cases,
       'limits': [
           'server before/after counters and TCP4 wall endpoints were not persisted; only recorded server CPU metric and combined identity can be checked',
           'only 2 physical cores are advertised; server mask [0], client mask [2], four clients share one core',
           'one reactor follows from recorded launch affinity and frozen admission implementation, not a per-sample TID capture',
           'sync-group enables grouped pipeline but cannot instantiate multi-worker SyncGroup with available_parallelism=1',
           'median AA gates passing does not mean each AA pair was stable, nor that AB improvement exceeded AA variation',
           'closed-loop whole-batch P99, no open-arrival or coordinated-omission correction',
           'no automatic adoption and no AA-bias subtraction']}
(OUT / 'summary.json').write_text(json.dumps(out, indent=2) + '\n')
lines = ['# Tracking 首轮独立复核', '',
    '全部 11 个场景通过原先声明的中位数 A/A 门及样本/时间门；这代表数据可审阅，不代表候选已经证明性能收益。', '',
    '| 场景 | 吞吐 C/P | CPU C/P | 总 CPU C/P | 批次 P99 C/P | 吞吐同向对数 | A/A 吞吐范围 |',
    '| --- | ---: | ---: | ---: | ---: | ---: | --- |']
for row in cases:
    m = row['ab']['metrics']; a = row['aa']['metrics']['commands_per_second']
    lines.append(f"| {row['case']['label']} | {m['commands_per_second']['median_ratio']:.5f} | {m['cpu_ns']['median_ratio']:.5f} | {m['total_cpu_ns_per_command']['median_ratio']:.5f} | {m['p99_us']['median_ratio']:.5f} | {m['commands_per_second']['improved_pairs']}/6 | {a['min_ratio']:.5f}–{a['max_ratio']:.5f} |")
lines += ['', '## 绝对值（每角色六轮中位数，不等于配对比值的分母/分子）', '',
    '| 场景 | 父吞吐 /s | 候选吞吐 /s | 父 CPU ns/命令 | 候选 CPU ns/命令 | 父 P99 µs | 候选 P99 µs | 父/候选 PSS KiB |',
    '| --- | ---: | ---: | ---: | ---: | ---: | ---: | --- |']
for row in cases:
    a, b = row['ab']['absolute_medians'].values()
    lines.append(f"| {row['case']['label']} | {a['commands_per_second']:.1f} | {b['commands_per_second']:.1f} | {a['cpu_ns']:.1f} | {b['cpu_ns']:.1f} | {a['p99_us']:.3f} | {b['p99_us']:.3f} | {a['pss_kib']:.0f}/{b['pss_kib']:.0f} |")
lines += ['', '完整每对比值、A/A 中心与范围、服务/客户端/合计 CPU 和驻留占用、最小样本数及时间都保存在 summary.json。', '']
(OUT / 'table.md').write_text('\n'.join(lines))
print(json.dumps({'validation': validation, 'changed_artifact_receipts': list(different), 'cases': len(cases)}))
