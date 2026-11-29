#!/usr/bin/env python3
"""Render safely-live TTL and generator controls from verified saved data."""
import gzip
import hashlib
import json
from pathlib import Path
import statistics


HERE = Path(__file__).resolve().parent


def main():
    raw = (HERE / "MAINTENANCE_NUMERIC_REVIEW.json").read_bytes()
    report = json.loads(raw)
    assert report["accepted"] and report["reviewed_observations"] == 36
    assert len(report["suites"]) == 1 and report["suites"][0]["suite"] == "maintenance"
    observations = report["observations"]
    groups = {(r["workload"], r["threads"], r["engine"], r["phase"]): r for r in report["summaries"]}
    pairs = {(r["reference"], r["phase"], r["metric"]): r for r in report["paired_engine_ratios"] if r["candidate"] == "nazo"}

    def fmt(values, scale=1, digits=3):
        assert len(values) == 3
        return f"{statistics.median(values)/scale:,.{digits}f} [{min(values)/scale:,.{digits}f}, {max(values)/scale:,.{digits}f}]"

    def cell(work, workers, engine, phase, metric, scale=1, digits=3):
        d=groups[(work,workers,engine,phase)]["metrics"][metric]
        assert d["count"]==3
        return fmt(d["values"],scale,digits)

    def ratio(ref,phase,metric):
        d=pairs[(ref,phase,metric)]
        assert d["pair_count"]==3
        return fmt([r["ratio"] for r in d["rounds"]])

    def detail(phase,metric):
        d=pairs[("kevy",phase,metric)]
        return f"{d['median_ratio']:.6f} [{d['minimum_ratio']:.6f}, {d['maximum_ratio']:.6f}]"

    source = gzip.decompress((HERE.parent / "results/maintenance/runs.jsonl.gz").read_bytes())
    assert hashlib.sha256(source).hexdigest() == report["suites"][0]["raw_rows_sha256"]
    original = [json.loads(line) for line in source.splitlines()]
    by_config = {}
    for row in original:
        by_config[(row["engine"],row["phase"],row["rep"])]=json.loads(row["stdout"])["result"]["measurement"]
    engine_ops = sum(r["operations"] for r in observations if r["engine"] != "generator")
    generator_ops = sum(r["operations"] for r in observations if r["engine"] == "generator")
    out = [
        "# Maintenance：36 项 TTL 与生成器控制的独立复算", "",
        "**全部观察通过独立检查；安全存活 TTL 读呈现明确取舍：候选的闭环尾分位数和进程内存峰值低于 Kevy，但吞吐与 CPU/op 三轮一致更差。** 本 suite 没有实际到期人口，不能解释为回收效率或长期稳定性胜出。", "",
        "## 完整性与合同", "",
        f"- 36 / 36 项完整记录，12 份 HDR，{report['histogram_samples_recomputed']:,} 个延迟样本；12 / 12 项 P99.9 均达到 100,000 样本门槛。",
        f"- 两种 pass 合计 {report['timed_logical_operations']:,} 个逻辑操作，其中引擎 TTL 读 {engine_ops:,}，无引擎 generator 迭代 {generator_ops:,}；两者不混称存储引擎完成操作。",
        f"- 源码、最终 64 项资格与实际 ELF 绑定均通过；原始流 SHA-256：`{report['suites'][0]['raw_rows_sha256']}`。",
        f"- 独立数字报告 SHA-256：`{hashlib.sha256(raw).hexdigest()}`。全部逐轮资源和 worker 信息在 `MAINTENANCE_NUMERIC_REVIEW.json`；{len(report['memory_anomalies_retained'])} 条 VmHWM 下降观察保留。",
        "- 本次仅在 CPU 8 做离线复算与渲染，没有运行任何负载或构建，冻结源码未改。", "",
        "TTL 条件为 4 worker、65,536 keys、64-byte payload、256 shards、pipeline 1、memory mode、相同 5 个 guest CPU。TTL 为 3,600,000 ms，native sweep / Kevy tick 按 100 ms 节奏运行；Redis / Valkey 使用各自服务端 expiry cycle，读回 hz=10。",
        "维护期间所有值保持有效，每次读均要求命中；完整最终 payload 检查通过。该合同不验证相同到期边界、已过期键人口、及时物理回收、过期事件累积或长期 churn。此处也没有 Baseline/F7 TTL 对照，不能将跨产品差异归因于某个新 patch。", "",
        "全部表格使用三个重复的 **median [min,max]**。吞吐、CPU/op、RSS/PSS 来自 throughput pass；P95/P99/P99.9 来自独立 latency pass。CPU 包含进程内维护、采样和 harness；server CPU 另外相加。generator 不从任何结果中扣除。", "",
        "## TTL 读完整结果", "",
        "吞吐单位 M ops/s；CPU/op 为 ns；RSS/PSS 为同次 client + direct server 采样总量的峰值 MiB；尾分位数为 µs。", "",
        "| Engine | 吞吐 M ops/s | CPU ns/op | 峰值 RSS MiB | 峰值 PSS MiB | P95 µs | P99 µs | P99.9 µs |",
        "|---|---:|---:|---:|---:|---:|---:|---:|",
    ]
    for engine in ("nazo","kevy","redis","valkey"):
        values=[engine,cell("ttl_read",4,engine,"throughput","operations_per_second",1e6,4),
                cell("ttl_read",4,engine,"throughput","cpu_ns_per_operation",1,2),
                cell("ttl_read",4,engine,"throughput","sampled_peak_rss_kib",1024),
                cell("ttl_read",4,engine,"throughput","sampled_peak_pss_kib",1024)]
        values += [cell("ttl_read",4,engine,"latency",q,1000) for q in ("p95_ns","p99_ns","p999_ns")]
        out.append("| "+" | ".join(values)+" |")
    out += ["", "## 候选 / 对照：逐轮计算后汇总", "",
            f"候选 / Kevy 的吞吐比为 **{detail('throughput','operations_per_second')}**，CPU/op 比为 **{detail('throughput','cpu_ns_per_operation')}**，三轮均不利；P95 **{detail('latency','p95_ns')}**、P99 **{detail('latency','p99_ns')}**、P99.9 **{detail('latency','p999_ns')}**，三轮均更低。",
            "吞吐比大于 1 更快；其余比值小于 1 更低。所有比值先在同 repetition 内计算，未使用独立中位数之比。TCP 对照包含完整协议与服务端路径，不能归因成存储算法单独优势。", "",
            "| Reference | 吞吐比 | CPU/op 比 | RSS 比 | PSS 比 | P95 比 | P99 比 | P99.9 比 |",
            "|---|---:|---:|---:|---:|---:|---:|---:|"]
    for ref in ("kevy","redis","valkey"):
        values=[ref]
        values += [ratio(ref,"throughput",q) for q in ("operations_per_second","cpu_ns_per_operation","sampled_peak_rss_kib","sampled_peak_pss_kib")]
        values += [ratio(ref,"latency",q) for q in ("p95_ns","p99_ns","p999_ns")]
        out.append("| "+" | ".join(values)+" |")
    out += ["", "## 实际维护与资格", "",
            "embedded maintenance 与 load workers 共用 ready/go barrier；load 完成后停止并 join maintenance，进程 CPU 终点在 join 之后。下表的尾部为 maintenance completion 减最晚 worker elapsed，已计入阶段 wall 分母；它包括停止/调度/join 开销，不能称为单次 sweep 本体成本。", "",
            "| Engine | Pass | rep 0 / 1 / 2 维护次数 | 计入分母的收尾 µs，median [min,max] |",
            "|---|---|---|---:|"]
    for engine in ("nazo","kevy"):
        for phase in ("throughput","latency"):
            mm=[by_config[(engine,phase,rep)] for rep in range(3)]
            tail=[(m["maintenance_completion_seconds"]-max(w["elapsed_seconds"] for w in m["workers"]))*1e6 for m in mm]
            assert all(t>=0 for t in tail)
            out.append(f"| {engine} | {phase} | "+" / ".join(str(m["maintenance_calls"]) for m in mm)+" | "+fmt(tail)+" |")
    out += ["", "server 的 maintenance_calls=0 表示没有本地 embedded maintenance thread，并不表示服务端没有 expiry 工作。其背景 CPU 由 direct server PID 的计时区间承担；本地维护 join 与 server cron 完成边界不同。", "",
            "| Engine | rep 0 / 1 / 2 latency 样本数 | rep 0 / 1 / 2 P99.9 ns |",
            "|---|---|---|"]
    for engine in ("nazo","kevy","redis","valkey"):
        mm=[by_config[(engine,"latency",rep)] for rep in range(3)]
        assert all(m["latency"]["samples"]>=100000 for m in mm)
        out.append(f"| {engine} | "+" / ".join(f"{m['latency']['samples']:,}" for m in mm)+" | "+
                   " / ".join(f"{m['latency']['p999_ns']:,}" for m in mm)+" |")
    out += ["", "## Generator 诊断控制：保持原值，不扣除", "",
            "这个控制运行 RNG、选择、checksum、相应记账和同一批量时钟检查，不调用引擎。它说明 runner 的诊断下界；编译器专门化、访问布局与并发行为不同，不能从引擎 CPU 或延迟直接减去它。没有延迟样本的 throughput 控制不是零纳秒 P99。", "",
            "| Workload | Workers | 吞吐 M iterations/s | CPU ns/iteration | 峰值 RSS MiB | 峰值 PSS MiB |",
            "|---|---:|---:|---:|---:|---:|"]
    for work in ("read","mixed50"):
        for workers in (1,4):
            values=[work,str(workers),cell(work,workers,"generator","throughput","operations_per_second",1e6,4),
                    cell(work,workers,"generator","throughput","cpu_ns_per_operation",1,3),
                    cell(work,workers,"generator","throughput","sampled_peak_rss_kib",1024),
                    cell(work,workers,"generator","throughput","sampled_peak_pss_kib",1024)]
            out.append("| "+" | ".join(values)+" |")
    out += ["", "## 保留的资源异常", "",
            "以下是原始 VmHWM 字段的下降，记录不改变。峰值 RSS/PSS 来自单独采样字段，未用有利的 VmHWM 端点替换。", "",
            "| 行 | Engine | Rep | PID侧 / 端点 | 原值 KiB → 后值 KiB |",
            "|---:|---|---:|---|---|"]
    for row in report["memory_anomalies_retained"]:
        for anomaly in row["anomalies"]:
            out.append(f"| {row['index']} | {row['engine']} | {row['rep']} | {anomaly['side']} {anomaly['earlier']} → {anomaly['later']} | {anomaly['earlier_kib']} → {anomaly['later_kib']} |")
    out += ["", "## 结论边界", "",
            "内嵌 latency pass 计划 2 秒、server latency pass 计划 8 秒；本报告是闭环公共操作时间和实际完成工作 CPU，不是固定到达率的排队 SLO。三个 run 分位数没有跨 run 静默合并。",
            "共享锁和 guest affinity 不证明物理主机独占；没有 PMU 因果证据。较低尾部、较高吞吐、较低 CPU 与内存必须分别保留，不能选其中一个掩盖另一个。",
            "完整源码边界见 `EXTERNAL_RUNNER_REVIEW.md`。本组不替代 primary、分片强控制、pipeline、durable、native 生命周期或后续完整到期/回收观察。", ""]
    output=HERE/"MAINTENANCE_RESULTS.md"
    output.write_text("\n".join(out))
    print(json.dumps({"written":str(output),"retained_rows":36,"p999_eligible":12,
                      "engine_timed_operations":engine_ops,"generator_iterations":generator_ops}))


if __name__=="__main__":
    main()
