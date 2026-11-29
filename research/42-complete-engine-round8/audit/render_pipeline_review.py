#!/usr/bin/env python3
"""Render pipeline-32 controls; never divide batch quantiles by 32."""
import hashlib
import json
from pathlib import Path
import statistics

HERE = Path(__file__).resolve().parent
CONFIGS = [(w, e, io) for w in ("read", "write") for e in ("redis", "valkey") for io in (1, 4)]
METRICS = [("throughput", m) for m in ("operations_per_second", "cpu_ns_per_operation", "sampled_peak_rss_kib", "sampled_peak_pss_kib")]
METRICS += [("latency", m) for m in ("p95_ns", "p99_ns", "p999_ns")]

def fmt(values, scale=1, digits=3):
    assert len(values) == 3
    return f"{statistics.median(values)/scale:,.{digits}f} [{min(values)/scale:,.{digits}f}, {max(values)/scale:,.{digits}f}]"

def main():
    raw = (HERE / "PIPELINE_NUMERIC_REVIEW.json").read_bytes()
    r = json.loads(raw)
    assert r["accepted"] and r["reviewed_observations"] == 48
    assert len(r["suites"]) == 1 and r["suites"][0]["suite"] == "pipeline"
    groups = {(a["workload"], a["engine"], a["io_threads"], a["phase"]): a for a in r["summaries"]}
    ios = {(a["workload"], a["engine"], a["phase"], a["metric"]): a for a in r["pipeline_io_thread_ratios"]}
    engines = {(a["workload"], a["io_threads"], a["phase"], a["metric"]): a for a in r["paired_engine_ratios"] if a["candidate"] == "valkey" and a["reference"] == "redis"}
    obs = {(a["workload"], a["engine"], a["io_threads"], a["phase"], a["rep"]): a for a in r["observations"]}
    def cell(cfg, phase, metric, scale=1, digits=3):
        data = groups[(*cfg, phase)]["metrics"][metric]
        assert data["count"] == 3
        return fmt(data["values"], scale, digits)
    def pair(table, key, digits=3):
        data = table[key]
        assert data["pair_count"] == 3 and not data["missing_repetitions"]
        return fmt([v["ratio"] for v in data["rounds"]], digits=digits)
    def row(cells):
        out.append("| " + " | ".join(map(str, cells)) + " |")
    a = r["accounting"]
    assert a["pipeline_completed_commands_both_passes"] == a["pipeline_completed_batches_both_passes"] * 32
    assert a["pipeline_latency_completed_commands"] == a["pipeline_latency_batch_samples"] * 32
    out = ["# Pipeline：48 项整批路径与 I/O threads 强控制", "",
           "**全部记录和数值检查通过；增加 I/O threads 在这组五 CPU 预算内没有形成普遍收益。** 所有三个重复和不利观察都保留。延迟表示整批 32 条命令的完成时间，不除以 32，不推导单请求 SLO。", "",
           "## 完整性与计数单位", "",
           f"- 审核快照 UTC：**{r['snapshot_utc']}**。48 / 48 项、24 份 HDR；全部 24 项 P99.9 合格，无 VmHWM 下降观察。",
           f"- 两种 pass 完成 **{a['pipeline_completed_commands_both_passes']:,} 条命令**，对应 **{a['pipeline_completed_batches_both_passes']:,} 个完整批次**。",
           f"- latency pass 完成 **{a['pipeline_latency_completed_commands']:,} 条命令**，记录 **{a['pipeline_latency_batch_samples']:,} 个整批完成样本**。P99.9 的 100,000 门槛检查的是批次数。",
           f"- 原始流 SHA-256：`{r['suites'][0]['raw_rows_sha256']}`。数字报告 SHA-256：`{hashlib.sha256(raw).hexdigest()}`。",
           f"- 源码、最终 64 项资格和实际 ELF 绑定均通过；benchmark ELF：`{r['suites'][0]['identity']['elf_sha256']}`。",
           "- 审核和渲染仅在 CPU 8 读取现有文件，没有运行负载、构建或修改冻结源码。", "",
           "配置为 4 个 client worker、每 worker 单连接、pipeline 32、65,536 keys、16-byte key、64-byte payload、memory mode；client 与 server 共用同一组 5 个 guest CPU。I/O threads=1/4 均从有效 server 配置读回。",
           "read 要求每条命令命中；write 写入 version-one payload，是幂等 SET 控制，不能替代 primary 的 changing_write。完成一批必须读取并验证全部 32 条响应；吞吐和 CPU 的分母为完成命令数。", "",
           "所有单元格为 **3 rep median [min,max]**。吞吐、CPU/op、RSS/PSS 使用 throughput pass；尾分位数使用独立 latency pass。内存先相加 client 与直接 server PID 的同次样本，再取峰值，包含数据集、缓冲、运行时与 allocator 保留。", "",
           "## I/O threads 4 / 1 的主要配对观察", ""]
    for work, engine, description in [("read", "redis", "吞吐三轮下降、CPU 三轮上升"), ("write", "valkey", "吞吐三轮下降、CPU 三轮上升"), ("read", "valkey", "CPU 三轮上升，吞吐仍有一轮上升"), ("write", "redis", "吞吐与 CPU 各有一轮反向，全部保留")]:
        out.append(f"- {engine} {work}：吞吐比 **{pair(ios,(work,engine,'throughput','operations_per_second'),6)}**；CPU/command 比 **{pair(ios,(work,engine,'throughput','cpu_ns_per_operation'),6)}**；{description}。")
    out += ["", "这些是此 payload、连接数、pipeline 深度和 CPU 预算的有限结果，不意味着 I/O threads=1 对任意部署最优。没有从数值推导未采集的 cache miss、同步等待或硬件因果。", "",
            "## 完整绝对结果", "",
            "吞吐为 M commands/s；CPU 为 ns/command；RSS/PSS 为 MiB；三个尾分位数为整批完成 µs。", "",
            "| Work | Engine | I/O threads | 吞吐 | CPU/command | RSS | PSS | 整批 P95 | 整批 P99 | 整批 P99.9 |",
            "|---|---|---:|---:|---:|---:|---:|---:|---:|---:|"]
    for cfg in CONFIGS:
        vals = list(cfg)
        for (phase, metric), (scale, digits) in zip(METRICS, [(1e6,4),(1,2),(1024,3),(1024,3),(1000,3),(1000,3),(1000,3)]):
            vals.append(cell(cfg, phase, metric, scale, digits))
        row(vals)
    out += ["", "## 同引擎：I/O threads 4 / 1", "",
            "先按同 repetition 计算比值，再汇总，未用独立中位数之比。吞吐比大于 1 更快，其他比值小于 1 更低。", "",
            "| Work | Engine | 吞吐比 | CPU/command 比 | RSS 比 | PSS 比 | 整批 P95 比 | 整批 P99 比 | 整批 P99.9 比 |",
            "|---|---|---:|---:|---:|---:|---:|---:|---:|"]
    for work in ("read", "write"):
        for engine in ("redis", "valkey"):
            row([work, engine] + [pair(ios, (work, engine, phase, metric)) for phase, metric in METRICS])
    out += ["", "## 同 I/O threads：Valkey / Redis", "",
            "这是完整 TCP/RESP 部署路径的配对，不能归因成存储算法单独优势。每项均保留三个 repetition。", "",
            "| Work | I/O threads | 吞吐比 | CPU/command 比 | RSS 比 | PSS 比 | 整批 P95 比 | 整批 P99 比 | 整批 P99.9 比 |",
            "|---|---:|---:|---:|---:|---:|---:|---:|---:|"]
    for work in ("read", "write"):
        for io in (1, 4):
            row([work, io] + [pair(engines, (work, io, phase, metric)) for phase, metric in METRICS])
    out += ["", "## CPU 分量：描述值，不独立评胜", "",
            "下面使用 throughput pass。client CPU 包含 worker/harness，server CPU 来自直接 PID 的 proc ticks；两者相加才是总 CPU/command。较少的平均核心数需要与吞吐共同解释，不能自动标为更高效率。", "",
            "| Work | Engine | I/O threads | Client ns/command | Server ns/command | 平均 cores |",
            "|---|---|---:|---:|---:|---:|"]
    for cfg in CONFIGS:
        row([*cfg] + [cell(cfg, "throughput", q) for q in ("client_cpu_ns_per_operation", "server_cpu_ns_per_operation", "mean_cpu_cores")])
    out += ["", "## 每轮批次样本与 P99.9 资格", "",
            "所有 24 项均达到 100,000 个整批样本；每轮 latency 的完成命令数严格为样本数 × 32。原始命令计数和 worker 分区均已核对。", "",
            "| Work | Engine | I/O threads | rep 0 / 1 / 2 批次样本数 | rep 0 / 1 / 2 整批 P99.9 ns |",
            "|---|---|---:|---|---|"]
    for cfg in CONFIGS:
        rr = [obs[(*cfg, "latency", rep)] for rep in range(3)]
        assert all(x["p999_eligible"] and x["operations"] == x["samples"] * 32 for x in rr)
        row([*cfg, " / ".join(f"{x['samples']:,}" for x in rr), " / ".join(f"{x['metrics']['p999_ns']:,}" for x in rr)])
    out += ["", "## 解释边界", "",
            "客户端先发送整批，再读取全部响应。每个 latency 样本覆盖整个调用完成，不能除以 32 推导单条请求分位数，也不构成固定到达率 SLO。",
            "throughput pass 计划 2 秒、latency pass 计划 8 秒；实际最晚 worker 完成时间计入分母。三个 run 的分位数不跨 run 静默合并；全部慢值和方向相反的重复保留。",
            "共同 guest affinity 和共享锁不是物理独占；无 PMU 因果证据。I/O threads 变化的 CPU/资源成本已计入，没有将额外线程视为免费。",
            "本 suite 不含 in-process Nazo/Kevy、durable 或 changing_write，不能伪装成那些合同的直接比较。完整边界见 `EXTERNAL_RUNNER_REVIEW.md`，逐轮资源/worker 数据见 `PIPELINE_NUMERIC_REVIEW.json`。", ""]
    output = HERE / "PIPELINE_RESULTS.md"
    output.write_text("\n".join(out))
    print(json.dumps({"written": str(output), "observations": 48, "commands": a["pipeline_completed_commands_both_passes"], "batches": a["pipeline_completed_batches_both_passes"], "latency_batch_samples": a["pipeline_latency_batch_samples"]}))

if __name__ == "__main__":
    main()
