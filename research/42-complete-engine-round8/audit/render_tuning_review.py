#!/usr/bin/env python3
"""Render the three predeclared tuning conditions without rerunning engines."""
import hashlib
import json
from pathlib import Path
import statistics


HERE = Path(__file__).resolve().parent
CONDITIONS = (("read", 64), ("tx2", 1), ("tx2", 16))
ENGINES = ("baseline", "f7", "nazo", "kevy")


def main():
    source = HERE / "TUNING_NUMERIC_REVIEW.json"
    raw = source.read_bytes()
    report = json.loads(raw)
    assert report["accepted"] and report["reviewed_observations"] == 72
    assert len(report["suites"]) == 1 and report["suites"][0]["suite"] == "tuning"
    groups = {(r["workload"], r["shards"], r["engine"], r["phase"]): r for r in report["summaries"]}
    pairs = {(r["workload"], r["shards"], r["reference"], r["phase"], r["metric"]): r
             for r in report["paired_engine_ratios"] if r["candidate"] == "nazo"}
    observations = {(r["workload"], r["shards"], r["engine"], r["phase"], r["rep"]): r for r in report["observations"]}

    def fmt(values, scale=1, digits=3):
        assert len(values) == 3
        return f"{statistics.median(values)/scale:,.{digits}f} [{min(values)/scale:,.{digits}f}, {max(values)/scale:,.{digits}f}]"

    def cell(work, shards, engine, phase, metric, scale=1, digits=3):
        d = groups[(work, shards, engine, phase)]["metrics"][metric]
        assert d["count"] == 3
        return fmt(d["values"], scale, digits)

    def ratio(work, shards, reference, phase, metric):
        p = pairs[(work, shards, reference, phase, metric)]
        assert p["pair_count"] == 3 and not p["missing_repetitions"]
        return fmt([v["ratio"] for v in p["rounds"]])

    def detail(work, shards, reference, phase, metric):
        p = pairs[(work, shards, reference, phase, metric)]
        return (f"{p['median_ratio']:.6f} [{p['minimum_ratio']:.6f}, {p['maximum_ratio']:.6f}]；"
                f"{p['ratio_below_one_count']}/3 轮低于 1")

    out = [
        "# Tuning：72 项分片强对照的独立复算", "",
        "**全部记录和数值校验通过。分片调参显示了两种不同结果：64-shard read 中 Kevy 的吞吐和 CPU/op 三轮一致优于候选；tx2 即使使用 Kevy 更便宜的单 shard atomic 路径，候选仍在同 shard 对照中三轮一致更快、CPU/op 和 P99.9 更低。**",
        "这支持按具体公共执行路径判断，不支持用其中一个结果宣布所有操作全面胜出。", "",
        "## 完整性与口径", "",
        f"- 已独立核验 72 / 72 项观察、36 份 HDR 直方图、{report['histogram_samples_recomputed']:,} 个延迟样本；两种 pass 合计 {report['timed_logical_operations']:,} 个逻辑操作。",
        f"- 全部 {report['eligible_p999_observations']} / 36 份延迟观察达到 100,000 样本的 P99.9 门槛；没有不合格或缺失的 P99.9。",
        f"- 检测到的 VmHWM 下降观察为 {len(report['memory_anomalies_retained'])}；所有原始 RSS/PSS、worker CPU 和逐轮值仍在数字报告中。",
        f"- 源码 / 编译 / 最终 64 项资格 / 实际 ELF 已核验；benchmark ELF：`{report['suites'][0]['identity']['elf_sha256']}`。",
        f"- 解压后原始流 SHA-256：`{report['suites'][0]['raw_rows_sha256']}`。数字报告 SHA-256：`{hashlib.sha256(raw).hexdigest()}`。",
        "- 本次审核和渲染仅在 CPU 8 读取现有数据，没有运行引擎或重新编译；冻结核心、benchmark 和 runner 未改。", "",
        "本 suite 的全部条件都是 **4 worker、65,536 keys、pipeline 1、memory mode、相同 5 个 guest CPU 预算**。read 使用 16-byte key / 64-byte payload；tx2 是完整两键 +1/-1 事务。",
        "预先声明的三个条件是 read / 64 shards、tx2 / 1 shard、tx2 / 16 shards；每条件四个引擎、两个独立 pass、三个保留的重复，共 72 项。没有根据结果搜索或挑选新的配置。", "",
        "表中绝对值均为 **3 rep median [min, max]**。吞吐、CPU/op 和内存使用 throughput pass；P95/P99/P99.9 使用 latency pass。RSS/PSS 是整个观测进程的采样峰值，包括数据集、记账数组、运行时与 allocator 保留，不能等同每 key 净成本。",
        "配对表先计算同 repetition 的两个数之比，再取三个比值的中位数和范围；没有用独立中位数之比。相同 repetition 不意味着相同随机哈希种子或完全相同长度的时间受限执行轨迹。", "",
        "## 强对照结果", "",
        f"- **read / 64 shards：nazo / Kevy 吞吐比 {detail('read',64,'kevy','throughput','operations_per_second')}；CPU/op 比 {detail('read',64,'kevy','throughput','cpu_ns_per_operation')}。** 三轮均显示候选吞吐更低、CPU/op 更高。",
        f"- 同一 read 配置的 P99.9 比为 {detail('read',64,'kevy','latency','p999_ns')}；两轮更高，一轮更低。候选较低的进程内存峰值不能替代吞吐和尾部回退。",
        f"- **tx2 / 1 shard：nazo / Kevy 吞吐比 {detail('tx2',1,'kevy','throughput','operations_per_second')}；CPU/op 比 {detail('tx2',1,'kevy','throughput','cpu_ns_per_operation')}；P99.9 比 {detail('tx2',1,'kevy','latency','p999_ns')}。** 三项各自三轮方向一致。此时 Kevy 使用公共 `atomic`，不包含 256-shard all-shards 代价，因而是必要的强控制。",
        f"- tx2 / 16 shards：nazo / F7 CPU/op 比 {detail('tx2',16,'f7','throughput','cpu_ns_per_operation')}，P99.9 比 {detail('tx2',16,'f7','latency','p999_ns')}，两项均三轮更低；吞吐比 {detail('tx2',16,'f7','throughput','operations_per_second')}，仍有一轮低于 F7。",
        f"- tx2 / 1 shard：nazo / F7 CPU/op 比 {detail('tx2',1,'f7','throughput','cpu_ns_per_operation')}，三轮更低；P99.9 比 {detail('tx2',1,'f7','latency','p999_ns')}，仍有一轮更高。",
        "- 这些条件没有排除 primary 的 256-shard changing_write / mixed50 回退，也不消除 native 大 inline 生命周期的不利结果。不同分片数改变锁竞争和工作量；结果不能合并成无条件默认采用结论。", "",
        "## 全部绝对分布", "",
        "吞吐单位 M ops/s；CPU/op 为 ns；峰值 RSS/PSS 为 MiB；P95/P99/P99.9 为 µs。", "",
    ]
    for work, shards in CONDITIONS:
        out += [f"### {work} · {shards} shards · 4 worker", "",
                "| Engine | 吞吐 M ops/s | CPU ns/op | 峰值 RSS MiB | 峰值 PSS MiB | P95 µs | P99 µs | P99.9 µs |",
                "|---|---:|---:|---:|---:|---:|---:|---:|"]
        for engine in ENGINES:
            values = [engine, cell(work,shards,engine,"throughput","operations_per_second",1e6,4),
                      cell(work,shards,engine,"throughput","cpu_ns_per_operation",1,2),
                      cell(work,shards,engine,"throughput","sampled_peak_rss_kib",1024),
                      cell(work,shards,engine,"throughput","sampled_peak_pss_kib",1024)]
            values += [cell(work,shards,engine,"latency",q,1000) for q in ("p95_ns","p99_ns","p999_ns")]
            out.append("| " + " | ".join(values) + " |")
        out.append("")
    out += ["## 候选 / 同 shard 对照的逐轮比率", "",
            "吞吐比大于 1 更快；CPU/op、RSS/PSS、尾分位数比小于 1 更低。每个单元格仍是三个逐轮比值的 median [min,max]。", ""]
    for work, shards in CONDITIONS:
        out += [f"### {work} · {shards} shards：nazo / reference", "",
                "| Reference | 吞吐比 | CPU/op 比 | RSS 比 | PSS 比 | P95 比 | P99 比 | P99.9 比 |",
                "|---|---:|---:|---:|---:|---:|---:|---:|"]
        for reference in ("baseline","f7","kevy"):
            values = [reference]
            values += [ratio(work,shards,reference,"throughput",q) for q in
                       ("operations_per_second","cpu_ns_per_operation","sampled_peak_rss_kib","sampled_peak_pss_kib")]
            values += [ratio(work,shards,reference,"latency",q) for q in ("p95_ns","p99_ns","p999_ns")]
            out.append("| " + " | ".join(values) + " |")
        out.append("")
    out += ["## 同一引擎 tx2：16 shards / 1 shard", "",
            "这张表直接从每个 repetition 的原值计算跨配置比值，体现分片改变后整条 API 的成本。它属于本 suite 内预先声明的控制，不用早先 primary 的不同时间块替代配对。", "",
            "| Engine | 吞吐比 | CPU/op 比 | RSS 比 | PSS 比 | P95 比 | P99 比 | P99.9 比 |",
            "|---|---:|---:|---:|---:|---:|---:|---:|"]
    for engine in ENGINES:
        values = [engine]
        for phase, metrics in (("throughput",("operations_per_second","cpu_ns_per_operation","sampled_peak_rss_kib","sampled_peak_pss_kib")),
                               ("latency",("p95_ns","p99_ns","p999_ns"))):
            for metric in metrics:
                values.append(fmt([observations[("tx2",16,engine,phase,rep)]["metrics"][metric] /
                                   observations[("tx2",1,engine,phase,rep)]["metrics"][metric] for rep in range(3)]))
        out.append("| " + " | ".join(values) + " |")
    out += ["", "Kevy 单 shard 使用 `atomic`，多 shard 使用 `atomic_all_shards`；其 16/1 比率包含 API 锁集合的变化。Nazo 的多 shard 事务只锁住声明键涉及的 shard，分片也改变四 worker 的冲突概率。不能将上述比率解释成单独一个哈希步骤或固定指令的性能。", "",
            "## 每项 P99.9 的资格与原始样本量", "",
            "全部 36 项均合格。以下保留 latency pass 每轮样本数，以及每轮原始 P99.9（ns），防止只有中位数而遗漏不同分布。", "",
            "| Workload | Shards | Engine | rep 0 / 1 / 2 样本数 | rep 0 / 1 / 2 P99.9 ns |",
            "|---|---:|---|---|---|"]
    for work,shards in CONDITIONS:
        for engine in ENGINES:
            rr=[observations[(work,shards,engine,"latency",rep)] for rep in range(3)]
            assert all(r["p999_eligible"] for r in rr)
            out.append(f"| {work} | {shards} | {engine} | " + " / ".join(f"{r['samples']:,}" for r in rr) +
                       " | " + " / ".join(f"{r['metrics']['p999_ns']:,}" for r in rr) + " |")
    out += ["", "## 结论边界", "",
            "这是三个有限配置的完整公共操作比较，不是每个产品最佳配置的穷尽搜索。read 的最快配置与 tx2 的最快配置不同；不能拼成一个未运行的万能配置。",
            "所有 latency 记录为闭环、三位有效数字 HDR 分布；每次运行的分位数没有跨 run 静默合并。CPU 是实际完成工作成本，不证明同固定到达率的占用。",
            "相同 guest CPU 预算和共享锁不等同物理独占；无 PMU 因果归因。所有宽范围、尾部反向值与资源数据均保留；没有结果依赖的重跑、删值或调参。",
            "此报告没有运行 durable、服务网络层或长时间容量演化，不能替代那些独立结果。完整口径见 `EXTERNAL_RUNNER_REVIEW.md`，所有逐轮资源、worker 和配对原值见 `TUNING_NUMERIC_REVIEW.json`。", ""]
    output=HERE/"TUNING_RESULTS.md"
    output.write_text("\n".join(out))
    print(json.dumps({"written":str(output),"retained_rows":72,"p999_eligible":36,
                      "absolute_tables":3,"paired_tables":3,"cross_shard_table":1}))


if __name__ == "__main__":
    main()
