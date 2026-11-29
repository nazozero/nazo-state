#!/usr/bin/env python3
"""Render the complete 564-observation audit from saved, independently checked data."""
import argparse
from datetime import datetime, timezone
import hashlib
import json
from pathlib import Path
import statistics

HERE = Path(__file__).resolve().parent
SUITES = ("primary", "maintenance", "tuning", "pipeline", "durable")
FIELDS = ("suite", "workload", "threads", "shards", "pipeline", "io_threads", "engine")
RATIO_METRICS = [("throughput", m) for m in ("operations_per_second", "cpu_ns_per_operation", "sampled_peak_rss_kib", "sampled_peak_pss_kib")]
RATIO_METRICS += [("latency", m) for m in ("p95_ns", "p99_ns", "p999_ns")]

def utc(value):
    return datetime.fromtimestamp(value, timezone.utc).isoformat(timespec="seconds")

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--input", type=Path, default=HERE / "EXTERNAL_NUMERIC_REVIEW.json")
    parser.add_argument("--output", type=Path, default=HERE / "EXTERNAL_RESULTS.md")
    args = parser.parse_args()
    raw = args.input.read_bytes()
    r = json.loads(raw)
    assert r["accepted"] and r["complete_five_suite_campaign"] and r["reviewed_observations"] == 564
    assert {s["suite"] for s in r["suites"]} == set(SUITES)
    assert len({s["identity"]["elf_sha256"] for s in r["suites"]}) == 1
    assert all(s["identity"]["source_sha256"] == r["suites"][0]["identity"]["source_sha256"] for s in r["suites"])
    assert all(all(b["available_and_verified"] for b in s["identity"]["binaries"].values()) for s in r["suites"])
    account = r["accounting"]
    assert account["engine_timed_logical_operations"] + account["generator_iterations"] == r["timed_logical_operations"]
    assert account["pipeline_completed_commands_both_passes"] == account["pipeline_completed_batches_both_passes"] * 32
    assert account["pipeline_latency_completed_commands"] == account["pipeline_latency_batch_samples"] * 32
    assert account["generator_latency_samples"] == 0
    assert account["individual_public_operation_latency_samples"] + account["pipeline_latency_batch_samples"] + account["generator_latency_samples"] == account["all_histogram_samples"]
    groups = {tuple(s[k] for k in FIELDS) + (s["phase"],): s for s in r["summaries"]}
    base_groups = sorted(key[:-1] for key in groups if key[-1] == "throughput")
    pairs = {}
    pair_bases = set()
    for p in r["paired_engine_ratios"]:
        base = tuple(p[k] for k in FIELDS[:-1]) + (p["candidate"], p["reference"])
        pairs[base + (p["phase"], p["metric"])] = p
        if p["candidate"] == "nazo" or p["suite"] == "pipeline":
            pair_bases.add(base)
    io_pairs = {(p["workload"], p["engine"], p["phase"], p["metric"]): p for p in r["pipeline_io_thread_ratios"]}
    observations = r["observations"]
    out = []

    def row(values):
        out.append("| " + " | ".join(map(str, values)) + " |")

    def stat(data, scale=1, digits=3):
        if data is None:
            return "—"
        if data["count"] != 3:
            return f"不可完整三轮（{data['count']}/3）"
        return f"{data['median']/scale:,.{digits}f} [{data['min']/scale:,.{digits}f}, {data['max']/scale:,.{digits}f}]"

    def metric(base, phase, name, scale=1, digits=3):
        summary = groups.get(base + (phase,))
        if summary is None:
            return "—"
        data = summary["metrics"].get(name)
        if name == "p999_ns" and data is None:
            return "不可完整三轮（0/3）"
        return stat(data, scale, digits)

    def ratio(base, phase, name, digits=4):
        p = pairs.get(base + (phase, name))
        if p is None or p["pair_count"] != 3:
            return f"不可完整三轮（{p['pair_count'] if p else 0}/3）"
        return f"{p['median_ratio']:.{digits}f} [{p['minimum_ratio']:.{digits}f}, {p['maximum_ratio']:.{digits}f}]"

    def short_condition(base):
        return f"{base[1]}; {base[2]}w; s{base[3]}; p{base[4]}; io{base[5]}"

    first = min(o["wall_started_unix"] for o in observations)
    last = max(o["wall_started_unix"] + o["process_seconds"] for o in observations)
    out += ["# 完整外部路径：564 项独立审核与全部结果", "",
            "**五个有限 suite 的全部记录通过独立数值审核；这些结果不支持候选在吞吐、CPU、内存和尾延迟上全面胜出，也不支持无整体回退的默认采用结论。** 所有三个重复、反向结果、宽范围与不合格尾样本都保留。", "",
            f"审核快照（UTC）：**{r['snapshot_utc']}**。保存的 child 启动 / 完成时段覆盖 **{utc(first)}—{utc(last)}**；结束值来自 runner 记录的启动时间加完整子进程历时，不是对物理主机占用的证明。", "",
            "本报告只读取冻结结果；独立核对 manifest、argv、源码、编译、资格、实际 ELF、完整 HDR、worker 分区、CPU / rate / memory 算术与同 repetition 比率。没有调用引擎、补测、构建或删除不利结果。最终合并审核与渲染在 CPU 8 完成。", "",
            "## 覆盖与计数单位", "",
            "| Suite | 观察数 | 引擎观察 | Generator 观察 | Throughput / latency | 引擎逻辑操作 | Generator 迭代 | 延迟样本 | 合格 / 全部 P99.9 |",
            "|---|---:|---:|---:|---|---:|---:|---:|---|"]
    for a in r["suite_accounting"]:
        row([a["suite"], a["observations"], a["engine_observations"], a["generator_observations"],
             f"{a['throughput_observations']} / {a['latency_observations']}", f"{a['engine_timed_logical_operations']:,}",
             f"{a['generator_iterations']:,}", f"{a['all_histogram_samples']:,}",
             f"{a['eligible_p999_observations']} / {a['latency_observations']}"])
    out += ["", f"- 共 **{account['engine_observations']} 个引擎观察**和 **{account['generator_observations']} 个无引擎控制**；{account['throughput_observations']} 个 throughput pass、{account['latency_observations']} 个 latency pass。",
            f"- 引擎完成 **{account['engine_timed_logical_operations']:,} 个逻辑操作**，另有 **{account['generator_iterations']:,} 次 generator 迭代**；没有把 generator 计作引擎工作量或从结果中扣除。",
            f"- pipeline 两种 pass 共 **{account['pipeline_completed_commands_both_passes']:,} 条命令 / {account['pipeline_completed_batches_both_passes']:,} 个整批**。",
            f"- pipeline latency 共 **{account['pipeline_latency_completed_commands']:,} 条命令 / {account['pipeline_latency_batch_samples']:,} 个整批样本**；每个样本对应 32 条命令的整个调用完成。",
            f"- 单次公共操作 latency 样本为 **{account['individual_public_operation_latency_samples']:,}**；全部 HDR 数量上的样本合计 **{account['all_histogram_samples']:,}**。这个计数不能用于把不同 workload / batch 分布合并成一个总体延迟 CDF。",
            f"- 合格 P99.9 为 **{account['eligible_p999_observations']} / {account['latency_observations']}**；不合格项逐条列在后文，没有以可用两轮替代完整三轮。", "",
            "逻辑操作的单位随已声明合同不同：tx2 为一个两键事务，churn 为 GETDEL+TTL-SET 对，pipeline 为完成命令，generator 为无引擎迭代；其余为一次公共 byte 操作。不能把这些计数直接合并成统一单位的工作负载吞吐。", "",
            "## 影响采用的配对观察", "",
            "下表全部先按同 repetition 相除，再汇总；没有用独立中位数之比。吞吐比大于 1 更快，CPU/op 与尾部比小于 1 更低。不同配置保持独立，不拼成未运行过的万能配置。", "",
            "| Suite / 条件 | 对照 | 吞吐比 | CPU/op 比 | P99.9 比 |",
            "|---|---|---:|---:|---:|"]
    critical = [
        ("primary", "changing_write", 4, 256, 1, 1, "nazo", "f7"),
        ("primary", "mixed50", 4, 256, 1, 1, "nazo", "f7"),
        ("primary", "read", 4, 256, 1, 1, "nazo", "kevy"),
        ("tuning", "read", 4, 64, 1, 1, "nazo", "kevy"),
        ("tuning", "tx2", 4, 1, 1, 1, "nazo", "kevy"),
        ("tuning", "tx2", 4, 16, 1, 1, "nazo", "f7"),
        ("maintenance", "ttl_read", 4, 256, 1, 1, "nazo", "kevy"),
    ]
    critical += [("durable", "changing_write", w, 256, 1, 1, "nazo", ref) for w in (1,4) for ref in ("kevy","redis","valkey")]
    for base in critical:
        row([f"{base[0]} / {short_condition(base)}", f"{base[-2]} / {base[-1]}",
             ratio(base,"throughput","operations_per_second",6), ratio(base,"throughput","cpu_ns_per_operation",6),
             ratio(base,"latency","p999_ns",6)])
    out += ["", "primary 的 changing_write / mixed50 四 worker 对 F7 有三轮一致的 CPU 与 P99.9 不利方向。64-shard read 中 Kevy 提供更强对照；单 shard tx2 仍验证了候选的事务收益。安全存活 TTL 的候选尾部更低，同时吞吐和 CPU 更差。不能选取一种指标掩盖其他指标。",
            "primary read 四 worker 中，候选独立 CPU 中位数低于 Kevy，但逐轮比率中位数更高；完整结果继续保留该汇总方式差异。native 大 inline 生命周期的既有不利结果也不因这里的某个优势消失。", "",
            "## 全部绝对结果", "",
            "每个单元格为 **3 rep median [min,max]**，不是置信区间，也不是 pooled 请求分位数。CPU/op、RSS/PSS 取 throughput pass；P95/P99/P99.9 取独立 latency pass。单独 CPU 分量及平均 cores 仍在机器报告中，作为描述值不独立判胜。",
            "内存为 client 加直接 server PID 的同次采样总量峰值，包含数据集、trace/记账数组、缓冲、线程、运行时及 allocator 保留；不等同净引擎 bytes/key，也不覆盖文件系统页缓存或任意后代进程。", ""]
    for suite in SUITES:
        rate_scale, rate_digits = (1000,3) if suite=="durable" else (1e6,4)
        rate_unit = "k logical op/s" if suite=="durable" else "M logical op/s"
        latency_label = "整批" if suite=="pipeline" else "公共操作"
        out += [f"### {suite}", "", f"吞吐：{rate_unit}；CPU：ns/op；RSS/PSS：MiB；P95/P99/P99.9：{latency_label} µs。p= pipeline 深度，io=服务端 I/O threads；generator 行的 op 为无引擎迭代。", "",
                "| 条件 | Engine | 吞吐 | CPU/op | RSS | PSS | P95 | P99 | 合格 P99.9 |",
                "|---|---|---:|---:|---:|---:|---:|---:|---:|"]
        for base in base_groups:
            if base[0] != suite:
                continue
            values=[short_condition(base),base[-1],metric(base,"throughput","operations_per_second",rate_scale,rate_digits),
                    metric(base,"throughput","cpu_ns_per_operation",1,2),metric(base,"throughput","sampled_peak_rss_kib",1024),
                    metric(base,"throughput","sampled_peak_pss_kib",1024)]
            values += [metric(base,"latency",q,1000) for q in ("p95_ns","p99_ns","p999_ns")]
            row(values)
        out.append("")
    out += ["## 全部对应配置的逐轮配对", "",
            "保留全部 Nazo 对应对照和 pipeline 的 Valkey/Redis 对照。比率单元格为同 repetition 比值的 median [min,max]。不足三个合格尾部配对时不输出完整三轮比率，原始可用值仍保留在机器报告。", ""]
    for suite in SUITES:
        out += [f"### {suite} 配对", "", "| 条件 | Candidate / reference | 吞吐比 | CPU/op 比 | RSS 比 | PSS 比 | P95 比 | P99 比 | P99.9 比 |",
                "|---|---|---:|---:|---:|---:|---:|---:|---:|"]
        for base in sorted(pair_bases):
            if base[0] == suite:
                row([short_condition(base),f"{base[-2]} / {base[-1]}"]+[ratio(base,phase,m) for phase,m in RATIO_METRICS])
        out.append("")
    out += ["### pipeline：I/O threads 4 / 1", "", "| Work | Engine | 吞吐比 | CPU/op 比 | RSS 比 | PSS 比 | 整批 P95 比 | 整批 P99 比 | 整批 P99.9 比 |",
            "|---|---|---:|---:|---:|---:|---:|---:|---:|"]
    for work in ("read","write"):
        for engine in ("redis","valkey"):
            values=[work,engine]
            for phase,m in RATIO_METRICS:
                p=io_pairs[(work,engine,phase,m)]
                assert p["pair_count"]==3
                values.append(f"{p['median_ratio']:.4f} [{p['minimum_ratio']:.4f}, {p['maximum_ratio']:.4f}]")
            row(values)
    out += ["", "## P99.9 不合格观察：全部保留", "",
            "P99.9 要求至少 100,000 个实际样本；pipeline 要求的是 100,000 批，不是 100,000 条命令。低样本 raw P99.9 只作原始记录，不成为合格 SLO 或完整三轮比值。", "",
            "| Suite | Work | Engine | Workers | Shards / pipeline / io | Rep | 行 | 样本数 | raw P99.9 ns |",
            "|---|---|---|---:|---|---:|---:|---:|---:|"]
    for o in observations:
        if o["phase"]=="latency" and not o["p999_eligible"]:
            row([o["suite"],o["workload"],o["engine"],o["threads"],f"{o['shards']} / {o['pipeline']} / {o['io_threads']}",
                 o["rep"],o["index"],f"{o['samples']:,}",o["metrics"]["p999_raw_ns"]])
    out += ["", f"保留的 VmHWM 下降观察共 **{len(r['memory_anomalies_retained'])} 条**；原始端点、异常位置与数值均在数字报告中，没有修成单调字段或替换为有利端点。", "",
            "## 身份与可重算证据", "",
            f"独立数字报告 SHA-256：`{hashlib.sha256(raw).hexdigest()}`。实际 benchmark ELF：`{r['suites'][0]['identity']['elf_sha256']}`。所有 suite 共享同一份被冻结输入；三个实际执行文件在本次审核时都可用并通过哈希核对。", "",
            "| Suite | 原始解压 JSONL SHA-256 |",
            "|---|---|"]
    for suite in SUITES:
        s=next(s for s in r["suites"] if s["suite"]==suite)
        row([suite,f"`{s['raw_rows_sha256']}`"])
    out += ["", "重算命令：", "", "```sh",
            "taskset -c 8 python research/42-complete-engine-round8/audit/verify_external.py --require-binaries --output research/42-complete-engine-round8/audit/EXTERNAL_NUMERIC_REVIEW.json",
            "taskset -c 8 python research/42-complete-engine-round8/audit/render_external_review.py", "```", "",
            "renderer 对同一数字报告生成相同表格；复算报告的 snapshot_utc 则记录本次审核时间。单 suite 完整说明分别在 PRIMARY_RESULTS、TUNING_RESULTS、MAINTENANCE_RESULTS、PIPELINE_RESULTS、DURABLE_RESULTS 中。", "",
            "## 正确性、持久化与因果边界", "",
            "每个成功子进程执行全部 key 的完整终态检查；计时读仅消费长度和端点 fingerprint。独立离线工具校验源与结果绑定、计数和直方图，不声称重建未导出的 warmup 历史和完整终态，也不把最终状态当作一般并发历史线性化证明。",
            "durable 为四引擎共同 append-only Sync 成功 byte 写路径：不运行自动 compaction/checkpoint；有效 server 配置读回并核验。每项之后的完整干净重开均通过，但最终 sync/clean shutdown 能掩盖早先 ACK 持久化缺陷，因此干净重开不能替代独立 process-kill ACK-prefix 见证、sync-before-ACK 源码顺序或任意故障合同。没有设备掉电、稳定介质或一般 durable tx2 等价证明。",
            "内嵌 API 与 Redis/Valkey TCP/RESP 路径分层呈现；其性能差异不等于哈希表算法差异。pipeline 是整批闭环完成时间，绝不除以深度推导单条请求 SLO。generator 下界也不从任何引擎结果中扣除。",
            "时间受限执行的完成数、随机哈希种子及并发交错不同；配对表示同 repetition/配置/输入生成规则。每个 suite 内的三轮配对不等同物理事件级配对或统计显著性。没有把不同 suite 的不同时段合成一个假想最优配置。",
            "共同 guest CPU 预算和共享锁不证明物理主机独占；无可用动态 PMU 归因。源码减少分配不证明所有 ordinary path、整体生命周期或尾部都改善，亦不能据此把观察回退全部称为噪声。",
            "本次 564 个完整命令成功不抹去早先资格 LOADING 修正或 native ENOSPC 截断；这些历史失败另有保留。所有既有 native 生命周期及整体路径不利结果继续约束候选采用。", ""]
    args.output.write_text("\n".join(out))
    print(json.dumps({"written":str(args.output),"observations":564,"absolute_configurations":len(base_groups),
                      "paired_configurations":len(pair_bases),"snapshot_utc":r["snapshot_utc"],"accounting":account}))

if __name__=="__main__":
    main()
