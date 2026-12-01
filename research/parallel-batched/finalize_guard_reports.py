#!/usr/bin/env python3
"""Finalize retained metadata audits only; no database image reads or benchmarks."""
import argparse
import hashlib
import json
from pathlib import Path
import statistics

REPO = Path(__file__).resolve().parents[2]


def read(path):
    return json.loads(path.read_text())


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def save(path, value):
    path.write_text(json.dumps(value, indent=2, ensure_ascii=False, allow_nan=False) + '\n')


def ratio(value):
    return f'{value["median"]:.3f} [{value["minimum"]:.3f}, {value["maximum"]:.3f}]'


def memory_report(root):
    directory = root / 'ordinary-memory'
    audit = read(directory / 'independent-audit.json')
    pairs = read(directory / 'pairs.json')
    assert audit['data_valid'] and audit['verifier_error_count'] == 0 and audit['run_count'] == 60
    assert sha(directory / 'rows.jsonl') == audit['rows_sha256']
    assert sha(directory / 'pairs.json') == audit['pairs_sha256']
    lines = ['# Ordinary Store 守卫：已执行与独立审计', '',
        '60/60 个进程完成，原 F verifier 的独立复验错误数为 0。构建、源码、计数、完整值 oracle、HDR 桶及逐 rep 比值均通过核对。**这次守卫不支持普通内存路径无回归的结论。** 4 KiB changing-write 的三个 throughput 配对均出现吞吐下降与 CPU/op 上升，其他格的波动也完整保留。', '',
        'baseline 为 af3f425，S3 为 828c736；两者实际 Rust 1.100.0，9 个 ordinary Store / F client 文件指纹完全相同，记录的构建环境相同。', '',
        '## 配对吞吐、CPU 与过程内存', '',
        '以下为 S3/base，三轮**配对比值中位数 [最小, 最大]**。本表只用独立 throughput pass；RSS/PSS 为完整 acceptance 进程采样值。', '',
        '| Workload / callers / value | Throughput | CPU/op | RSS | PSS |', '|---|---:|---:|---:|---:|']
    for p in pairs:
        if p['pass_name'] != 'throughput':
            continue
        value = 'scalar pair' if p['work'] == 'tx2' else f'{p["payload"]} B'
        label = f'{p["work"]} / {p["threads"]} / {value}'
        lines.append('| ' + label + ' | ' + ' | '.join(ratio(p['metrics'][k]) for k in
                     ('throughput', 'cpu_ns_per_op', 'rss_kib', 'pss_kib')) + ' |')
    lines += ['', '## 独立 latency pass', '', '| Workload / callers / value | P95 | P99 | P99.9 |', '|---|---:|---:|---:|']
    for p in pairs:
        if p['pass_name'] != 'latency':
            continue
        value = 'scalar pair' if p['work'] == 'tx2' else f'{p["payload"]} B'
        label = f'{p["work"]} / {p["threads"]} / {value}'
        lines.append('| ' + label + ' | ' + ' | '.join(ratio(p['metrics'][k]) for k in
                     ('p95_ns', 'p99_ns', 'p999_ns')) + ' |')
    mix = next(p for p in pairs if p['work'] == 'mixed20' and p['pass_name'] == 'latency')
    lines += ['', 'mixed20 分角色尾部：', '', '| Role | P99 | P99.9 |', '|---|---:|---:|']
    for role in ('read', 'write'):
        lines.append('| ' + role + ' | ' + ratio(mix['metrics'][role + '_p99_ns']) + ' | ' +
                     ratio(mix['metrics'][role + '_p999_ns']) + ' |')
    lines += ['', f'30 个 latency 进程的 {audit["active_role_latency_populations"]} 个有效角色样本群全部达到 100,000 次门槛，最小为 {audit["minimum_active_role_samples"]:,} 次；未跨角色、版本或轮次借样本。throughput pass 不产生尾延迟。', '',
        '## 守卫判断与归因边界', '',
        '- changing-write/4 callers/4 KiB 吞吐三轮为 0.819726、0.936678、0.909621；CPU/op 为 1.219116、1.056066、1.089870。三轮方向一致，不能发出无回归验收。',
        '- mixed20 吞吐比范围 0.434685–1.617303，跨轮排序反转；4 callers read 的 P99.9 比范围 0.928699–4.076321，4 KiB changing-write 为 0.984522–2.907214。样本达标不等于跨轮稳定。',
        '- 原 F memory 路径在 `acceptance/closed/main.rs:498–503` 选择独立泛型 Nazo backend，实际使用 ordinary Store；没有已核实的持久化 enum 热 dispatch 干预。源码相同不能证明性能零成本，也不能把差异未经干预归因给某项 S3 普通路径操作。',
        '- tx2 沿用 F 的标量双键 +1/-1；payload=64 是配置字段，不是两个 64 B 字节值事务。',
        '- 原 F 采用共同截止时间，throughput 每64次循环检查时钟；它不是 durable quota/common-stop harness，两个 harness 的绝对速率不合并。',
        '- 固定1 s测量、0.25 s warmup、8192 keys、256 shards、CPU allowlist 0–3；未宣称物理核心独占或三轮构成所有负载验收。', '',
        '## 来源', '', f'- 原 F verifier SHA-256 `{audit["original_f_verifier_sha256"]}`。',
        f'- plan SHA-256 `{audit["plan_sha256"]}`。', f'- rows SHA-256 `{audit["rows_sha256"]}`；pairs SHA-256 `{audit["pairs_sha256"]}`。',
        '- 原始目录 results/ordinary-memory/ 保留plan、build receipts、60份过程回执、rows、pairs及independent-audit.json；初始未测量构建回执保留为 `.initial.json`。',
        '- 可复核脚本 audit_memory_guard.py 仅读取回执，不运行 benchmark。']
    for label, build in audit['builds'].items():
        lines.append(f'- {label} ELF SHA-256 `{build["binary_sha256"]}`。')
    text = '\n'.join(lines) + '\n'
    (directory / 'AUDIT_ORDINARY_MEMORY.md').write_text(text)
    (REPO / 'research/parallel-batched/AUDIT_ORDINARY_MEMORY.md').write_text(text)
    return audit


def checkpoint_report(root):
    directory = root / 'checkpoint-memory'
    plan = read(directory / 'plan.json')
    marker = read(directory / 'execution-start.json')
    rows = read(directory / 'observations.json')
    summary = read(directory / 'summary.json')
    assert marker['plan_sha256'] == sha(directory / 'plan.json')
    assert len(plan['specs']) == len(rows) == 12 and summary['data_valid']
    by_id = {r['id']: r for r in rows}
    assert len(by_id) == 12
    sample_count, maximum_gap, checked = 0, 0, []
    for spec in plan['specs']:
        row = by_id[spec['id']]
        assert all(row[k] == v for k, v in spec.items())
        rec_path = directory / spec['id'] / 'receipt.json'
        receipt = read(rec_path)
        assert receipt['passed'] and receipt['returncode'] == 0 and receipt['memory_observation']
        assert not receipt['primary_timing'] and receipt['cache_policy'] == 'warm'
        assert receipt['ready']['phase'] == receipt['done']['phase'] == 'checkpoint'
        assert receipt['verified'] == row['oracle']
        assert receipt['verified']['successful_acks'] == 4096 and receipt['verified']['live_keys'] == 1024
        prepared = plan['prepared'][f'{spec["variant"]}:{spec["payload"]}']
        assert receipt['verified']['oracle_fnv1a64'] == prepared['oracle_fnv1a64']
        assert all(receipt['ready']['configuration'][k] == v for k, v in prepared['configuration'].items() if k != 'directory')
        sample_path = directory / spec['id'] / 'memory_samples.jsonl'
        samples = [json.loads(line) for line in sample_path.read_text().splitlines()]
        raw, named = receipt['memory'], row['memory']
        assert len(samples) == raw['sample_count'] == named['sample_count'] >= 2
        gaps = [b['monotonic_ns'] - a['monotonic_ns'] for a, b in zip(samples, samples[1:])]
        assert all(g >= 0 for g in gaps) and max(gaps) == raw['maximum_sample_gap_ns'] == named['maximum_sample_gap_ns']
        assert max(s['Pss_kib'] for s in samples) == raw['pss_peak_sampled_kib'] == named['pss_sampled_peak_kib']
        assert max(s['Rss_kib'] for s in samples) == raw['rss_peak_sampled_kib'] == named['rss_sampled_peak_kib']
        assert samples[0]['VmHWM_kib'] == named['rss_hwm_before_kib'] and samples[-1]['VmHWM_kib'] == named['rss_hwm_after_kib']
        assert samples[0]['Pss_kib'] == named['pss_before_phase_kib']
        assert samples[-1]['Pss_kib'] == named['pss_resident_after_phase_kib'] == raw['pss_resident_after_open_kib']
        assert samples[0]['Rss_kib'] == named['rss_before_phase_kib']
        assert samples[-1]['Rss_kib'] == named['rss_resident_after_phase_kib'] == raw['rss_resident_after_open_kib']
        assert named['pss_sampled_peak_minus_before_kib'] == named['pss_sampled_peak_kib'] - named['pss_before_phase_kib']
        assert named['rss_hwm_increment_kib'] == named['rss_hwm_after_kib'] - named['rss_hwm_before_kib']
        assert row['wall_ns_diagnostic_only'] == receipt['done']['wall_ns']
        sample_count += len(samples)
        maximum_gap = max(maximum_gap, max(gaps))
        checked.append(dict(id=spec['id'], passed=True, receipt_sha256=sha(rec_path), samples_sha256=sha(sample_path)))
    for pair in summary['paired']:
        lookup = {(r['rep'], r['engine']): r['memory'] for r in rows if r['payload'] == pair['payload']}
        for key, metric in pair['metrics'].items():
            a = [lookup[r, 'serial'][key] for r in range(3)]
            b = [lookup[r, 'parallel'][key] for r in range(3)]
            delta = [y - x for x, y in zip(a, b)]
            assert metric['serial_per_rep'] == a and metric['parallel_per_rep'] == b
            assert metric['parallel_minus_serial_kib'] == delta and metric['median_difference_kib'] == statistics.median(delta)
            assert metric['ratio_per_rep'] == [y / x if x else None for x, y in zip(a, b)]
    for path, expected in plan['input_fingerprints'].items():
        assert sha(Path(path)) == expected
    audit = dict(schema='checkpoint-memory-independent-audit-v1', data_valid=True, processes=12,
        full_value_and_ack_oracles=12, samples=sample_count, maximum_sample_gap_ns=maximum_gap,
        all_observed_phases='checkpoint', after_phase_names_checked_against_legacy_helper_fields=True,
        pss_peak_is_sampled_lower_bound=True, rss_hwm_includes_startup_and_prerequisite_open=True,
        experiment_rerun=False, auditor_sha256=sha(Path(__file__)), plan_sha256=sha(directory / 'plan.json'),
        observations_sha256=sha(directory / 'observations.json'), summary_sha256=sha(directory / 'summary.json'), processes_checked=checked)
    save(directory / 'independent-audit.json', audit)
    lines = ['# 有界 checkpoint/memory 追加：已执行与独立核对', '',
        '预注册的12/12个进程完成，全部full-value / 4096 ACK / 1024 live key验证成功。随后只解析回执与原始样本重新核对派生指标，没有重跑负载。复用cold-final的两种prepared snapshot和原ELF；复制、warm和观测均在共享flock内，无Rust或生产修改。', '',
        '## 三轮内存观察', '', '单位为KiB，数组按rep 0、1、2排列。PSS是采样峰值；VmHWM包含startup和prerequisite open。after_phase明确指checkpoint后。', '',
        '| Payload | Metric | Serial三轮 | S3三轮 | S3−serial三轮 | 中位差 |', '|---|---|---|---|---|---:|']
    for pair in summary['paired']:
        for key in ('pss_before_phase_kib', 'pss_sampled_peak_kib', 'pss_sampled_peak_minus_before_kib',
                    'pss_resident_after_phase_kib', 'rss_hwm_before_kib', 'rss_hwm_after_kib', 'rss_hwm_increment_kib'):
            m = pair['metrics'][key]
            cells = [', '.join(map(str, m[field])) for field in
                     ('serial_per_rep', 'parallel_per_rep', 'parallel_minus_serial_kib')]
            lines.append(f'| {pair["payload"]} B | {key} | ' + ' | '.join(cells) + f' | {m["median_difference_kib"]} |')
    lines += ['', '## 可支持的结论与静态边界', '',
        '- 4 KiB输入：S3−serial的采样PSS峰值为+32、+80、+64 KiB，中位+64 KiB；各进程peak−before为serial 8220 KiB、S3 8240 KiB。此次三轮采样未显示相对baseline再增加约4 MiB的阶段峰值。',
        '- 64 B输入：peak−before为serial 84 KiB、S3 164 KiB；S3−serial的绝对采样峰值差为+120、+104、+100 KiB。',
        '- **完整control snapshot副本在源码中确实存在。** `durable.rs:307–327`保留live values和原snapshot编码，`parallel_journal.rs:223–224,245–252`再分配40+payload.len()并复制整份编码。4 KiB×1024 keys的额外buffer约4 MiB加元数据。这一对象复制事实，与两版本过程峰值之差不等价。',
        '- 过程峰值不能反证复制不存在；共同编码阶段、分配器行为、复用与采样均可能影响观察。本次没有对子阶段做分配归因，不把其中任何机制当作已证实原因。',
        '- 最大实际采样间隔约3.096 ms，不能排除更短的未采到峰值。VmHWM after−before只反映超过既往高水位的量，不是checkpoint独占内存。',
        '- memory-pass wall time仅作采样干扰诊断，不替代原144过程无sampler的checkpoint time；本追加不用于热路径获胜或内存安全上界证明。', '',
        '## 数据与来源', '', f'- 12个新进程、{sample_count}条原始RSS/PSS样本，最大实际间隔{maximum_gap / 1e6:.6f} ms。',
        '- ready/done均为checkpoint；派生after_phase字段与helper历史after_open字段逐项核对，保留所有原始样本。',
        '- 机器计划checkpoint-memory-plan.json先于首个进程保存；人类可读预注册为research/parallel-cold/CHECKPOINT_MEMORY_PLAN.md。',
        f'- 计划SHA-256 `{audit["plan_sha256"]}`。',
        f'- observations SHA-256 `{audit["observations_sha256"]}`；summary SHA-256 `{audit["summary_sha256"]}`。',
        '- results/checkpoint-memory/保留12份receipt、全部样本、summary和independent-audit.json；归档仅需metadata，不加入数据库镜像。']
    text = '\n'.join(lines) + '\n'
    (directory / 'AUDIT_CHECKPOINT_MEMORY.md').write_text(text)
    (REPO / 'research/parallel-batched/AUDIT_CHECKPOINT_MEMORY.md').write_text(text)
    return audit


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--results', type=Path, required=True)
    root = parser.parse_args().results.resolve()
    memory = memory_report(root)
    checkpoint = checkpoint_report(root)
    cold = root / 'cold-final'
    text = (cold / 'AUDIT_COLD.md').read_text()
    text = text.replace('## Checkpoint 瞬时内存：本轮未测',
                        '## Checkpoint 瞬时内存：原144过程未测，后续另报')
    text += '\n## 后续有界追加\n\n上述144过程的审计与数值保持原样。随后针对静态确认的整份snapshot副本，按独立预注册完成12次checkpoint/memory；见AUDIT_CHECKPOINT_MEMORY.md。追加未重跑或混入原144过程。\n'
    (REPO / 'research/parallel-batched/AUDIT_COLD.md').write_text(text)
    destination = REPO / 'research/parallel-batched/audit'
    save(destination / 'ordinary-memory-independent.json', memory)
    save(destination / 'checkpoint-memory-independent.json', checkpoint)
    save(destination / 'cold-independent.json', read(cold / 'AUDIT_COLD.json'))
    print(json.dumps(dict(memory_valid=memory['data_valid'], cold_valid=True,
                         checkpoint_valid=checkpoint['data_valid'], checkpoint_samples=checkpoint['samples'],
                         checkpoint_maximum_sample_gap_ms=checkpoint['maximum_sample_gap_ns'] / 1e6)))


if __name__ == '__main__':
    main()
