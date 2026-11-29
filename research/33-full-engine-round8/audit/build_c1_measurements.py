#!/usr/bin/env python3
"""Build segmented C1 tables from independently audited flat data, never benchmarks."""
import argparse
import collections
import csv
import datetime
import fcntl
import hashlib
import json
import math
import os
from pathlib import Path
import statistics

LOCK = Path('/tmp/nazo-state-round5-timing.lock')
SEGMENTS = ('original_nonexclusive', 'io_recovery_locked')
SEGMENT_LABELS = dict(original_nonexclusive='ORIGINAL_NONEXCLUSIVE', io_recovery_locked='IO_RECOVERY_LOCKED')
TEXT_FIELDS = {'id', 'case', 'backend', 'phase', 'segment', 'comparison_scope'}
BACKENDS = {'baseline': 'Baseline F', 'candidate': 'C1', 'kevy': 'Kevy 7.0.0'}


def require(ok, message):
    if not ok:
        raise ValueError(message)


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def read_json(path):
    return json.loads(path.read_text())


def read_observations(path):
    with path.open(newline='') as stream:
        reader = csv.DictReader(stream)
        require(reader.fieldnames is not None and len(reader.fieldnames) == len(set(reader.fieldnames)), 'invalid CSV header')
        source = list(reader)
    rows = []
    for source_row in source:
        row = {}
        for key, value in source_row.items():
            if key in TEXT_FIELDS:
                row[key] = value
            elif key == 'correct':
                require(value == 'True', 'invalid observed result')
                row[key] = True
            elif value == '':
                row[key] = None
            else:
                number = float(value) if any(c in value for c in '.eE') else int(value)
                require(math.isfinite(number), 'nonfinite observation: ' + key)
                row[key] = number
        require(row['phase'] in ('throughput', 'latency') and row['segment'] in SEGMENTS, 'unknown pass or segment')
        row['phase_cpu_equivalent_cores'] = row['phase_cpu_ns'] / row['phase_ns']
        row['worker_cpu_ns_per_op'] = row['worker_cpu_ns'] / row['operations']
        row['process_minus_worker_cpu_ns'] = row['phase_cpu_ns'] - row['worker_cpu_ns']
        row['voluntary_switches_per_million_ops'] = row['worker_voluntary_switches'] * 1_000_000 / row['operations']
        row['involuntary_switches_per_million_ops'] = row['worker_involuntary_switches'] * 1_000_000 / row['operations']
        row['max_start_lag_fraction'] = row['max_start_lag_ns'] / row['phase_ns']
        row['finish_spread_fraction'] = row['finish_spread_ns'] / row['phase_ns']
        rows.append(row)
    return rows


def summarize(values):
    present = [value for value in values if value is not None]
    return dict(observations=len(present), median=statistics.median(present) if present else None,
                min=min(present) if present else None, max=max(present) if present else None)


def aggregate(plan, observations):
    grouped = collections.defaultdict(list)
    for row in observations:
        grouped[row['segment'], row['case'], row['backend'], row['phase']].append(row)
    metric_names = [key for key in observations[0] if key not in TEXT_FIELDS | {'repeat', 'correct'}]
    flat, nested = [], {}
    for segment in SEGMENTS:
        for case in plan['cases']:
            for backend in case['backends']:
                for phase in ('throughput', 'latency'):
                    key = (segment, case['name'], backend, phase)
                    rows = sorted(grouped[key], key=lambda row: row['repeat'])
                    require(rows, 'missing full case/backend/pass combination: ' + repr(key))
                    require(len({r['repeat'] for r in rows}) == len(rows), 'duplicate repetition')
                    if phase == 'throughput':
                        require([r['repeat'] for r in rows] == ([0, 1] if segment == SEGMENTS[0] else [2]),
                                'throughput repetition protocol differs')
                    metrics = {name: summarize([row[name] for row in rows]) for name in metric_names}
                    summary = dict(segment=SEGMENT_LABELS[segment], case=case['name'], backend=backend,
                                   phase=phase, comparison_scope=rows[0]['comparison_scope'],
                                   n_runs=len(rows), repeats=';'.join(str(row['repeat']) for row in rows),
                                   job_ids=';'.join(row['id'] for row in rows),
                                   read_samples_by_repeat=';'.join(f"r{r['repeat']}:{r['read_samples']}" for r in rows),
                                   write_samples_by_repeat=';'.join(f"r{r['repeat']}:{r['write_samples']}" for r in rows),
                                   read_p999_admitted_runs=metrics['read_p999_ns']['observations'],
                                   write_p999_admitted_runs=metrics['write_p999_ns']['observations'])
                    for name, stats in metrics.items():
                        for statistic, value in stats.items():
                            summary[name + '_' + statistic] = value
                    flat.append(summary)
                    nested[key] = dict(rows=rows, metrics=metrics, n=len(rows))
    require(len(flat) == 188, 'expected 47 case/backend combinations × 2 segments × 2 passes')
    return flat, nested


def fmt_number(value, scale=1, precision=2):
    return '—' if value is None else f'{value / scale:,.{precision}f}'


def fmt_range(stats, scale=1, precision=2):
    if not stats['observations']:
        return '—'
    middle = fmt_number(stats['median'], scale, precision)
    if stats['observations'] == 1:
        return middle + '（单次）'
    return f"{middle} [{fmt_number(stats['min'], scale, precision)}, {fmt_number(stats['max'], scale, precision)}]"


def fmt_span(stats, scale=1, precision=2):
    if not stats['observations']:
        return '—'
    if stats['observations'] == 1:
        return fmt_number(stats['min'], scale, precision) + '（单次）'
    return f"[{fmt_number(stats['min'], scale, precision)}, {fmt_number(stats['max'], scale, precision)}]"


def markdown(plan, audit, groups, output_relative):
    lines = [
        '# C1 完整路径测量：按执行协议分段保留', '',
        '**本页描述 C1 原始固定 ELF 的观测，不能作为跨段因果归因或采纳结论。** '
        '原始段未持共享 timing flock，全部标为非独占环境下的观察数据；I/O 恢复段采用公共锁，'
        '每个场景/后端的吞吐量仅有 repeat 2 一次。两段不合并计算速度、CPU 或尾延迟统计。', '',
        '这份结果保留原计划的 282 个尝试：281 条结果可验证，164 已执行但因 ENOSPC 丢失归档结果。'
        '164 的退出状态、正确性、计数和延迟未知，没有重跑或填补。它对应的 Baseline/C1 '
        '`pair-vec64-hot`、repeat 1、latency 比较标为缺失；C1 的 165 仍保留为单独观测。', '',
        '## 协议与覆盖', '',
        '| 段 | 可验证观测 | 吞吐重复 | 延迟重复 | 使用范围 |',
        '|---|---:|---|---|---|',
        '| ORIGINAL_NONEXCLUSIVE | 164 | 每个场景/后端 r0、r1，共 2 次 | r0，以及部分 r1 | 非独占观察；不用于因果采纳 |',
        '| IO_RECOVERY_LOCKED | 117 | 每个场景/后端仅 r2，**1 次** | r2，以及剩余可用 r1 | 仅本段、同 repeat 的比较；不能消除未知宿主负载 |', '',
        f"经过核对的已完成逻辑操作合计为 **{audit['verified_completed_operations']:,}**；"
        f"164 的计划操作数 **{audit['unavailable_planned_operations']:,}** 未计入已验证完成量。"
        '这是跨文件的记账合计，不是把两段合并估算吞吐。', '',
        '所有 21 个场景及其 47 个后端组合均分别列在两段中。表中的范围是同段各次运行指标的最小值和最大值，'
        '中位数也是对各次运行指标求中位数；没有拼接直方图后重新计算一个总体 P99。单次观测不提供重复稳定性范围。', '',
        '后端重复集合不相同时，不能直接把两个后端的汇总中位数相除。'
        '逐 repeat 配对保留在配对 CSV；所有可用对照都在其中，缺失项明确列出。', '',
        '## 完整轻量数据', '',
        f'- [281 条原始平面观测]({output_relative}/C1_OBSERVATIONS.csv)：审计输入原字节副本。',
        f'- [188 行分组汇总]({output_relative}/C1_SUMMARY.csv)：47 个 case/backend × 2 段 × 2 passes，包含全部指标。',
        f'- [186 行逐 repeat 配对]({output_relative}/C1_PAIRS.csv)：185 行可用，1 行明确缺失；保留各段及比较范围。',
        f'- [生成收据]({output_relative}/C1_RECEIPT.json)：输入/输出 SHA、分组规则、覆盖及单次重复限制。', '',
        'CSV 的所有时间原值均为 ns。汇总列的 `_median`、`_min`、`_max` 表示各次运行之间的统计，'
        '`_observations` 是该字段实际可用次数。逐角色样本数保留为 `read_samples_by_repeat` / '
        '`write_samples_by_repeat`；P99.9 保留各次角色样本量至少 100,000 的原审计门槛。空角色不是零延迟。', '',
        '## 吞吐与 CPU', '',
        '以下仅使用 `throughput` pass。数值格式为中位数 `[最小值, 最大值]`；'
        'Mops/s 是百万次完整逻辑调用每秒，CPU 是整个进程 phase 的 ns/逻辑调用。'
        'pair/事务的一次完整调用只计一次，没有把两个键拆成两次吞吐操作。', '',
    ]
    for segment in SEGMENTS:
        lines += [f'### {SEGMENT_LABELS[segment]}', '',
                  '**未持公共 timing flock：仅观察，不能据此作因果或采纳判断。**' if segment == SEGMENTS[0]
                  else '**公共锁协议；全部吞吐项只有 r2 一次。单点不能证明稳定收益或回退范围。**', '',
                  '| 场景 | 后端 | n / repeats | Mops/s | CPU ns/op |', '|---|---|---|---:|---:|']
        for case in plan['cases']:
            for backend in case['backends']:
                group = groups[segment, case['name'], backend, 'throughput']
                repeats = ','.join(str(r['repeat']) for r in group['rows'])
                lines.append(f"| {case['name']} | {BACKENDS[backend]} | {group['n']} / {repeats} | "
                             f"{fmt_range(group['metrics']['ops_per_s'], 1e6, 3)} | "
                             f"{fmt_range(group['metrics']['phase_cpu_ns_per_op'], 1, 1)} |")
        lines.append('')
    lines += ['## 读写尾延迟', '',
              '以下仅使用 `latency` pass。表中为每次运行的 P99/P99.9 范围，单位 µs；'
              '样本量是该次 pass 对该角色记录的全部已完成操作。P95、P50、max 及每个角色的精确样本数同样保留在汇总 CSV。'
              '这些闭环 service-time 分位数不等于固定到达率队列的服务 SLO。', '']
    for segment in SEGMENTS:
        lines += [f'### {SEGMENT_LABELS[segment]}', '',
                  '| 场景 | 后端 | n / repeats | 读 P99 µs | 读 P99.9 µs | 写 P99 µs | 写 P99.9 µs |',
                  '|---|---|---|---:|---:|---:|---:|']
        for case in plan['cases']:
            for backend in case['backends']:
                group = groups[segment, case['name'], backend, 'latency']
                repeats = ','.join(str(r['repeat']) for r in group['rows'])
                values = [fmt_span(group['metrics'][name], 1000, 2) for name in
                          ('read_p99_ns', 'read_p999_ns', 'write_p99_ns', 'write_p999_ns')]
                lines.append(f"| {case['name']} | {BACKENDS[backend]} | {group['n']} / {repeats} | " + ' | '.join(values) + ' |')
        lines.append('')
    lines += ['## 生命周期、调度和内存字段的边界', '',
              '生命周期与调度指标按同样的 case/backend/pass/segment 分组保留在 CSV，'
              '没有把延迟计时 pass 的 CPU 与无逐操作计时的吞吐 pass 混合。主要字段如下：', '',
              '| CSV 字段 | 含义和限制 |', '|---|---|',
              '| `full_lifecycle_cpu_ns`、`full_lifecycle_ns` | 包括引擎构造/填充、准备、phase、验证、显式 drain 与 Store Drop；不包括输入 fixture 的构造/最终析构、之后的直方图整理及 JSON 序列化。 |',
              '| `drain_ns`、`drop_ns` | 分别保留 payload 清空与 Store Drop 时间。Kevy 的显式删除同步清空 payload，但空表容量及后台退出仍可能晚于 Store Drop 返回。 |',
              '| `worker_voluntary_switches`、`worker_involuntary_switches` | 所有 worker 的调度切换总数；另提供每百万逻辑操作的归一值。不能直接解释成锁等待次数。 |',
              '| `max_start_lag_ns`、`finish_spread_ns` | 最晚 worker 开始延迟与结束时间跨度；另保留占 phase 的比例，反映有限固定工作下并发强度改变的可能性。 |',
              '| `phase_cpu_equivalent_cores` | 进程 phase CPU / phase wall time 的观测比值；不证明专属物理核心或缺少外部负载。 |',
              '| `worker_cpu_ns_per_op`、`process_minus_worker_cpu_ns` | worker 区间比进程 phase 窄，差值仅作计量范围诊断，不等同锁、调度或缓存一致性成本。 |',
              '| `memory_*` | RSS/PSS/HWM/private-dirty 是进程快照，包含 fixtures、线程、分配器保留与采样缓冲，不能当作引擎独占内存。 |', '',
              '## 场景定义', '',
              '| 场景 | 路径 / pattern | worker × 每 worker 操作 | 读比例 | payload | keys / shards |',
              '|---|---|---:|---:|---|---:|']
    for case in plan['cases']:
        lines.append(f"| {case['name']} | {case['mode']} / {case['operation']} / {case['pattern']} | "
                     f"{case['threads']} × {case['ops']:,} | {case['read_percent']}% | {case['payload']} {case['bytes']} B | "
                     f"{case['keys']:,} / {case['shards']} |")
    lines += ['', '## 来源与可复算性', '',
              f"原 source commit：`{audit['source_commit']}`。原正常 ELF SHA-256：`{audit['binary_sha256']}`。", '',
              '本页由 `audit/build_c1_measurements.py` 从独立 gap audit 的平面文件生成，'
              '不启动 benchmark，不重新读取或生成大体积未压缩 record，也不按性能决定保留哪些运行。'
              '保留的每条观测均参与且只参与其所属协议段、pass、场景和后端的汇总。', '',
              '证据边界与恢复过程见 [IO_RECOVERY_PROTOCOL.md](audit/IO_RECOVERY_PROTOCOL.md)；'
              'Kevy 的公共 bytes 路径、事务与生命周期等价边界见 [KEVY_SOURCE.md](audit/KEVY_SOURCE.md)。'
              '本页不代替后续独立候选验证、正确性测试或采纳决策。', '']
    return '\n'.join(lines)


def main():
    root = Path(__file__).resolve().parents[3]
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--root', type=Path, default=root)
    parser.add_argument('--plan', type=Path, default=root / 'research/33-full-engine-round8/PLAN.json')
    parser.add_argument('--audit-dir', type=Path, default=Path('/tmp/nazo-p8-io-audit-9a14c82de1a3'))
    parser.add_argument('--out', type=Path, default=root / 'research/33-full-engine-round8/results/processed-c1')
    parser.add_argument('--markdown', type=Path, default=root / 'research/33-full-engine-round8/MEASUREMENTS_C1.md')
    args = parser.parse_args()
    allowed = os.sched_getaffinity(0)
    os.sched_setaffinity(0, {0 if 0 in allowed else min(allowed)})
    require(not args.out.exists() and not args.markdown.exists(), 'report outputs already exist; preserve previous artifacts')
    with LOCK.open('a+b') as lock:
        print(json.dumps(dict(event='waiting_common_lock_for_c1_report')), flush=True)
        fcntl.flock(lock.fileno(), fcntl.LOCK_EX)
        opened, named = os.fstat(lock.fileno()), LOCK.stat()
        require((opened.st_dev, opened.st_ino) == (named.st_dev, named.st_ino), 'shared lock inode differs')
        receipt_path = args.audit_dir / 'IO_RECOVERY_AUDIT.json'
        audit = read_json(receipt_path)
        require(audit['status'] == 'passed_with_unavailable_attempt' and audit['accounting_complete'] is True and
                audit['measurements_complete'] is False and audit['verified_success_records'] == 281 and
                audit['unavailable_attempts'] == ['164'] and audit['do_not_pool_segments_for_adoption'] is True,
                'completed independent gap audit is required')
        require(audit['original_unlocked_records'] == 164 and audit['suffix_locked_records'] == 117,
                'protocol segment counts differ')
        paths = {name: args.audit_dir / name for name in ('summary.csv', 'paired_summary.csv', 'attempt-ledger.json')}
        for name, field in (('summary.csv', 'summary_sha256'), ('paired_summary.csv', 'paired_summary_sha256'),
                            ('attempt-ledger.json', 'attempt_ledger_sha256')):
            require(sha(paths[name]) == audit[field], 'audited input differs: ' + name)
        plan = read_json(args.plan)
        require(sha(args.plan) == audit['plan_sha256'], 'original plan identity differs')
        observations = read_observations(paths['summary.csv'])
        expected_ids = [job['id'] for job in plan['jobs'] if job['id'] != '164']
        require([row['id'] for row in observations] == expected_ids, 'available observations missing/replaced/reordered')
        for row in observations:
            job = plan['jobs'][int(row['id'])]
            for key in ('case', 'backend', 'phase', 'repeat'):
                require(row[key] == job[key], 'observation differs from original job: ' + row['id'])
            require(row['segment'] == (SEGMENTS[0] if int(row['id']) < 164 else SEGMENTS[1]), 'segment assignment differs')
        flat, groups = aggregate(plan, observations)
        with paths['paired_summary.csv'].open(newline='') as stream:
            pairs = list(csv.DictReader(stream))
        require(len(pairs) == 186 and sum(p['available'] == 'True' for p in pairs) == 185 and
                [p['missing_ids'] for p in pairs if p['available'] != 'True'] == ['164'], 'pair coverage differs')
        output_relative = os.path.relpath(args.out, args.markdown.parent)
        rendered = markdown(plan, audit, groups, output_relative)
        args.out.mkdir(parents=True)
        with (args.out / 'C1_SUMMARY.csv').open('x', newline='') as stream:
            writer = csv.DictWriter(stream, fieldnames=list(flat[0]))
            writer.writeheader()
            writer.writerows(flat)
        for source, target in (('summary.csv', 'C1_OBSERVATIONS.csv'), ('paired_summary.csv', 'C1_PAIRS.csv')):
            with (args.out / target).open('xb') as output:
                output.write(paths[source].read_bytes())
        with args.markdown.open('x') as output:
            output.write(rendered)
        result = dict(schema=1, generated_at_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),
                      benchmark='C1 original fixed normal executable', source_commit=audit['source_commit'],
                      binary_sha256=audit['binary_sha256'], plan_sha256=audit['plan_sha256'],
                      independent_gap_audit_sha256=sha(receipt_path), generator_sha256=sha(Path(__file__)),
                      input_sha256={name: sha(path) for name, path in paths.items()},
                      output_sha256={name: sha(args.out / name) for name in
                                     ('C1_SUMMARY.csv', 'C1_OBSERVATIONS.csv', 'C1_PAIRS.csv')},
                      markdown_sha256=sha(args.markdown), observed_rows=281, aggregate_rows=len(flat), paired_rows=186,
                      unavailable_attempts=['164'], unavailable_pairs=1,
                      grouping=['segment', 'case', 'backend', 'pass'],
                      aggregation='unweighted median/min/max of available per-run metrics; no concatenated histograms',
                      original_nonexclusive=dict(observations=164, throughput_repeats=[0, 1], adoption_eligible=False),
                      io_recovery_locked=dict(observations=117, throughput_repeats=[2], throughput_repeat_count=1),
                      no_cross_segment_adoption_pooling=True, no_measurements_imputed=True,
                      benchmark_execution=False, large_raw_record_files_read=False)
        with (args.out / 'C1_RECEIPT.json').open('x') as output:
            json.dump(result, output, indent=2, sort_keys=True)
            output.write('\n')
        named = LOCK.stat()
        require((opened.st_dev, opened.st_ino) == (named.st_dev, named.st_ino), 'shared lock replaced during report generation')
        fcntl.flock(lock.fileno(), fcntl.LOCK_UN)
    print(json.dumps(dict(status='created_segmented_c1_report', markdown=str(args.markdown),
                          output=str(args.out), observations=281, groups=188, missing_attempt='164',
                          locked_throughput_repeats=1, no_cross_segment_adoption_pooling=True), indent=2))


if __name__ == '__main__':
    main()
