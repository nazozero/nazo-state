#!/usr/bin/env python3
"""Render all primary cells from independently checked saved observations."""
import argparse
import hashlib
import json
from pathlib import Path
import statistics


HERE = Path(__file__).resolve().parent
WORKS = ("read", "changing_write", "mixed50", "churn", "tx2")
ENGINES = ("baseline", "f7", "nazo", "kevy", "redis", "valkey")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--input", type=Path, default=HERE / "PRIMARY_NUMERIC_REVIEW.json")
    parser.add_argument("--output", type=Path, default=HERE / "PRIMARY_RESULTS.md")
    args = parser.parse_args()
    raw = args.input.read_bytes()
    report = json.loads(raw)
    assert report["accepted"] and report["reviewed_observations"] == 360
    assert len(report["suites"]) == 1 and report["suites"][0]["suite"] == "primary"
    rows = report["observations"]
    groups = {(r["workload"], r["threads"], r["engine"], r["phase"]): r for r in report["summaries"]}
    pairs = {(r["workload"], r["threads"], r["reference"], r["phase"], r["metric"]): r
             for r in report["paired_engine_ratios"] if r["candidate"] == "nazo"}

    def cell(work, workers, engine, phase, metric, divisor=1, precision=3):
        data = groups[(work, workers, engine, phase)]["metrics"].get(metric)
        if data is None or data["count"] != 3:
            return f"不合格（{data['count'] if data else 0}/3）"
        return f"{data['median']/divisor:,.{precision}f} [{data['min']/divisor:,.{precision}f}, {data['max']/divisor:,.{precision}f}]"

    def ratio(work, workers, reference, phase, metric):
        p = pairs[(work, workers, reference, phase, metric)]
        assert p["pair_count"] == 3 and not p["missing_repetitions"]
        return f"{p['median_ratio']:.3f} [{p['minimum_ratio']:.3f}, {p['maximum_ratio']:.3f}]"

    def p(work, workers, reference, phase, metric):
        return pairs[(work, workers, reference, phase, metric)]

    out = [
        "# Primary：360 项完整路径观察的独立复算",
        "",
        "**原始数据完整，算术和直方图复算通过；结果不支持候选对所有工作负载、CPU 与尾延迟的普遍胜出。**",
        "本报告只读取已保存的数据，没有重新运行引擎、补测或重新编译。全部三个重复、慢值和不利结果均保留。",
        "",
        "## 证据完整性与指标口径",
        "",
        f"- 已核对 {report['reviewed_observations']} / 360 个子进程、180 份 HDR 直方图、{report['histogram_samples_recomputed']:,} 个延迟样本；两种 pass 合计 {report['timed_logical_operations']:,} 个计时逻辑操作。",
        f"- 源码、编译、最终 64 项资格、实际 benchmark / Redis / Valkey ELF 均已核验；benchmark ELF 为 `{report['suites'][0]['identity']['elf_sha256']}`。",
        f"- 解压后的原始 JSONL SHA-256：`{report['suites'][0]['raw_rows_sha256']}`。",
        f"- 独立数字报告 SHA-256：`{hashlib.sha256(raw).hexdigest()}`；所有逐轮数值、worker 记录、实际操作分类及配对原值保存在 `PRIMARY_NUMERIC_REVIEW.json`。",
        f"- 180 份延迟观察中 {report['eligible_p999_observations']} 份达到 P99.9 的 100,000 样本门槛；其余不会补测、替换或当作完整三轮 P99.9。",
        f"- 保留 {len(report['memory_anomalies_retained'])} 条存在 VmHWM 下降的观察；没有将高水位字段修成单调序列。RSS / PSS 表格使用保存的独立采样峰值。",
        "",
        "所有表格单元格均为 **三个独立重复的中位数 [最小值, 最大值]**，不是 pooled 请求分位数，也不是置信区间。",
        "吞吐、CPU/op、RSS/PSS 取无逐操作计时的 throughput pass；P95/P99/P99.9 取独立 latency pass。",
        "CPU/op 是 client process 加 owned server PID 的 CPU 纳秒 / 完成的逻辑操作；内存先将两个直接 PID 的同次采样值相加，再取峰值，包含数据集、记录数组、运行时与 allocator 保留，不是每 key 净存储成本。",
        "",
        "每个配置为 65,536 keys、16-byte key、64-byte byte payload、256 shards、pipeline 1、同一组 5 个 guest CPU。tx2 实际值为整数。",
        "read / changing_write / mixed50 计一次公共操作；churn 计一个 GETDEL+TTL-SET 对；tx2 计一个完整 +1/-1 事务。TTL 在本轮保持有效；不构成边界过期或回收稳定性结论。",
        "changing_write 每 key 由单个 worker 拥有，每次写交替完整 payload；mixed50 的写与 churn SET 是重复 version-one 写。",
        "",
        "## 影响采用判断的观察",
        "",
    ]
    findings = [
        ("changing_write", 4, "f7", "throughput", "cpu_ns_per_operation", "4 worker changing_write：候选 / F7 的 throughput-pass CPU/op"),
        ("changing_write", 4, "f7", "latency", "p999_ns", "同配置的 P99.9"),
        ("mixed50", 4, "f7", "throughput", "cpu_ns_per_operation", "4 worker mixed50：候选 / F7 的 throughput-pass CPU/op"),
        ("mixed50", 4, "f7", "latency", "p999_ns", "同配置的 P99.9"),
        ("read", 1, "kevy", "throughput", "cpu_ns_per_operation", "1 worker read：候选 / Kevy 的 throughput-pass CPU/op"),
        ("tx2", 1, "f7", "latency", "p999_ns", "1 worker tx2：候选 / F7 的 P99.9"),
        ("tx2", 4, "f7", "latency", "p999_ns", "4 worker tx2：候选 / F7 的 P99.9"),
    ]
    for work, workers, reference, phase, metric, label in findings:
        x = p(work, workers, reference, phase, metric)
        above = sum(v["ratio"] > 1 for v in x["rounds"])
        out.append(f"- {label}配对中位比为 **{x['median_ratio']:.6f}** [{x['minimum_ratio']:.6f}, {x['maximum_ratio']:.6f}]；{above}/3 轮更高，{x['ratio_below_one_count']}/3 轮更低。")
    x = p("read", 4, "kevy", "throughput", "cpu_ns_per_operation")
    a = groups[("read", 4, "nazo", "throughput")]["metrics"]["cpu_ns_per_operation"]["median"]
    b = groups[("read", 4, "kevy", "throughput")]["metrics"]["cpu_ns_per_operation"]["median"]
    out += [
        f"- **独立中位数不能替代配对计算。** 4 worker read 中，候选 CPU/op 独立中位数 {a:.3f} ns 低于 Kevy 的 {b:.3f} ns；但逐轮比值的中位数是 **{x['median_ratio']:.6f}**，其中 {sum(v['ratio']>1 for v in x['rounds'])}/3 轮更高。完整表保留两种事实。",
        "- 候选在 tx2 对 Kevy 的完整公共 API 比较中明显更便宜；Kevy 在 256 shards 使用 atomic_all_shards，而 Nazo 锁定声明的受影响键。该配置差异属于本次有效 API 路径，不能泛化成任意 shard 配置、一般原子性或持久化事务优势。",
        "- 与 Redis / Valkey 的差异包含 TCP、RESP、server 调度和 client 开销。内嵌公共 API 更快不等于已经在相同服务部署下证明引擎算法胜出。pipeline 与 I/O threads 对照另有 suite。",
        "",
        "## 所有绝对结果",
        "",
        "吞吐单位 M ops/s；CPU/op 为 ns；RSS/PSS 为 MiB；三个尾分位数单位为 µs。下面每行均列出全部 3 轮的范围。",
        "",
    ]
    for work in WORKS:
        for workers in (1, 4):
            out += [f"### {work} · {workers} worker", "",
                    "| Engine | 吞吐 M ops/s | CPU ns/op | 峰值 RSS MiB | 峰值 PSS MiB | P95 µs | P99 µs | 合格 P99.9 µs |",
                    "|---|---:|---:|---:|---:|---:|---:|---:|"]
            for engine in ENGINES:
                cells = [engine,
                         cell(work, workers, engine, "throughput", "operations_per_second", 1e6, 4),
                         cell(work, workers, engine, "throughput", "cpu_ns_per_operation", 1, 2),
                         cell(work, workers, engine, "throughput", "sampled_peak_rss_kib", 1024, 3),
                         cell(work, workers, engine, "throughput", "sampled_peak_pss_kib", 1024, 3)]
                cells += [cell(work, workers, engine, "latency", q, 1000, 3) for q in ("p95_ns", "p99_ns", "p999_ns")]
                out.append("| " + " | ".join(cells) + " |")
            out.append("")

    out += ["## 候选对 Baseline / F7 / Kevy 的逐轮比值", "",
            "每个比值先以同 repetition 的候选值除以对照值，再报告三个比值的中位数 [最小值, 最大值]。吞吐比大于 1 更快；CPU/op、RSS/PSS 与合格尾分位数比小于 1 更低。没有用独立中位数之比替代配对。",
            "RSS/PSS 仍是整个观测进程的采样峰值；微小比值差异不证明净引擎布局更省。", ""]
    for work in WORKS:
        for workers in (1, 4):
            out += [f"### {work} · {workers} worker：nazo / reference", "",
                    "| Reference | 吞吐比 | CPU/op 比 | RSS 比 | PSS 比 | P95 比 | P99 比 | P99.9 比 |",
                    "|---|---:|---:|---:|---:|---:|---:|---:|"]
            for reference in ("baseline", "f7", "kevy"):
                cells = [reference]
                cells += [ratio(work, workers, reference, "throughput", q) for q in
                          ("operations_per_second", "cpu_ns_per_operation", "sampled_peak_rss_kib", "sampled_peak_pss_kib")]
                cells += [ratio(work, workers, reference, "latency", q) for q in ("p95_ns", "p99_ns", "p999_ns")]
                out.append("| " + " | ".join(cells) + " |")
            out.append("")

    out += ["## 不合格尾样本和实际操作比例", "",
            "Redis churn 单 worker 的三个 latency pass 如下。第 3 轮仍保留原始分布与 P95/P99，但不参与合格 P99.9 比值；该配置没有完整三轮 P99.9 汇总。", "",
            "| Rep（0-based） | 原始行 | 样本数 | P95 ns | P99 ns | raw P99.9 ns | 合格 P99.9 ns |",
            "|---:|---:|---:|---:|---:|---:|---:|"]
    for r in sorted((r for r in rows if r["engine"] == "redis" and r["workload"] == "churn" and r["threads"] == 1 and r["phase"] == "latency"), key=lambda r:r["rep"]):
        m = r["metrics"]
        out.append(f"| {r['rep']} | {r['index']} | {r['samples']:,} | {m['p95_ns']:,} | {m['p99_ns']:,} | {m['p999_raw_ns']:,} | {m['p999_ns'] if m['p999_ns'] is not None else '不合格'} |")
    out += ["", "mixed50 的实际完成写比例（throughput pass）如下；读比例为 1 减该值，churn / transaction 计数均为零。这里核对了实际分类分区，没有仅凭名称假定精确 50:50。", "",
            "| Engine | 1 worker 写比例 % | 4 worker 写比例 % |", "|---|---:|---:|"]
    for engine in ENGINES:
        cells = [engine]
        for workers in (1, 4):
            values = [r["write_fraction"] * 100 for r in rows if r["engine"] == engine and r["workload"] == "mixed50" and r["threads"] == workers and r["phase"] == "throughput"]
            assert len(values) == 3
            cells.append(f"{statistics.median(values):.4f} [{min(values):.4f}, {max(values):.4f}]")
        out.append("| " + " | ".join(cells) + " |")
    out += ["", "## 解释边界", "",
            "这是固定 guest CPU 预算下、同一份冻结 harness 的闭环内存路径观察。相同 repetition 只对应相同输入生成规则和配置，不是相同长度、相同随机哈希种子或相同并发历史。",
            "embedded latency pass 计划 2 秒，server latency pass 计划 8 秒；实际 worker 尾部及维护完成尾部计入阶段分母。样本量、持续时间与调度机会不同，因此最大值不属于等时长比较。",
            "峰值、P99.9 和 CPU 的不利范围不会作为噪声删除；同时，这些数值也不能单独定位某条指令或证明物理主机因果。未取得 PMU 或独占硬件证据。",
            "本表不覆盖 durable、长时间自动压缩、固定到达率队列或完整构建→销毁生命周期；后续 suite 和既有 native 生命周期不利结果继续约束最终采用判断。",
            "完整源码与 runner 审查见 `EXTERNAL_RUNNER_REVIEW.md`；HDR、资源算术、原始轮次及所有引擎配对见 `PRIMARY_NUMERIC_REVIEW.json`。", ""]
    args.output.write_text("\n".join(out))
    print(json.dumps({"written": str(args.output), "absolute_condition_tables": 10,
                      "paired_condition_tables": 10, "engines_per_absolute_table": 6,
                      "references_per_paired_table": 3, "retained_rows": 360}))


if __name__ == "__main__":
    main()
