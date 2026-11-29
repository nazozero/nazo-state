#!/usr/bin/env python3
"""Render the finite append-only Sync tier, retaining ineligible tail observations."""
import hashlib
import json
from pathlib import Path

HERE = Path(__file__).resolve().parent
ENGINES = ("nazo", "kevy", "redis", "valkey")
METRICS = [("throughput", m) for m in ("operations_per_second", "cpu_ns_per_operation", "sampled_peak_rss_kib", "sampled_peak_pss_kib")]
METRICS += [("latency", m) for m in ("p95_ns", "p99_ns", "p999_ns")]

def main():
    raw=(HERE/"DURABLE_NUMERIC_REVIEW.json").read_bytes()
    r=json.loads(raw)
    assert r["accepted"] and r["reviewed_observations"]==48
    assert len(r["suites"])==1 and r["suites"][0]["suite"]=="durable"
    assert all(o["clean_reopen_oracle"]==o["oracle"] and o["oracle"]["passed"] for o in r["observations"])
    groups={(s["threads"],s["engine"],s["phase"]):s for s in r["summaries"]}
    pairs={(p["threads"],p["reference"],p["phase"],p["metric"]):p for p in r["paired_engine_ratios"] if p["candidate"]=="nazo"}
    observations={(o["threads"],o["engine"],o["phase"],o["rep"]):o for o in r["observations"]}
    out=[]
    def row(values):
        out.append("| "+" | ".join(map(str,values))+" |")
    def cell(workers,engine,phase,metric,scale=1,digits=3):
        data=groups[(workers,engine,phase)]["metrics"].get(metric)
        if data is None or data["count"]!=3:
            return f"不可完整三轮（{data['count'] if data else 0}/3）"
        return f"{data['median']/scale:,.{digits}f} [{data['min']/scale:,.{digits}f}, {data['max']/scale:,.{digits}f}]"
    def ratio(workers,reference,phase,metric,digits=4):
        p=pairs.get((workers,reference,phase,metric))
        if p is None or p["pair_count"]!=3:
            return f"不可完整三轮（{p['pair_count'] if p else 0}/3）"
        return f"{p['median_ratio']:.{digits}f} [{p['minimum_ratio']:.{digits}f}, {p['maximum_ratio']:.{digits}f}]"
    out += ["# Durable：48 项 append-only Sync 路径的独立复算", "",
            "**全部成功写观察及对应完整干净重开通过独立审核；性能结论限定于本次 append-only Sync 成功路径。** 不将干净重开当成每次 ACK 的崩溃证明，也不将本组数据扩大为任意故障或一般持久化事务合同等价。", "",
            "## 完整性与合同", "",
            f"- 审核快照 UTC：**{r['snapshot_utc']}**。48 / 48 项、24 份 HDR、{r['histogram_samples_recomputed']:,} 个延迟样本；P99.9 合格 **{r['eligible_p999_observations']} / 24**。",
            f"- 两种 pass 合计 {r['timed_logical_operations']:,} 次完成写；48 项完整 payload oracle 与相同目录的 clean reopen oracle 均通过。",
            f"- 原始流 SHA-256：`{r['suites'][0]['raw_rows_sha256']}`。数字报告 SHA-256：`{hashlib.sha256(raw).hexdigest()}`。",
            f"- 源码、最终资格和实际 ELF 已核验，benchmark ELF 为 `{r['suites'][0]['identity']['elf_sha256']}`；保留 {len(r['memory_anomalies_retained'])} 条 VmHWM 下降观察。",
            "- 本次仅在 CPU 8 离线计算，没有运行负载或构建。核心、benchmark、runner 的冻结输入未改。", "",
            "条件为 1 / 4 worker、1,024 keys、16-byte key、64-byte payload、256 embedded shards、pipeline 1；每个 key 由一个 worker 拥有，所有成功写交替完整 payload，warmup 计数连续。每轮吞吐和延迟使用不同新进程 / 新数据目录。",
            "Nazo 使用 DurableStore；Kevy 使用 Always 策略且 manual reaper，无本组 tick；server AOF/always、no-appendfsync-on-rewrite=no、auto-aof-rewrite-percentage=0 均读回确认。没有自动 compaction/checkpoint；数据目录位于记录的 workspace 文件系统。",
            "throughput 计划 3 秒；latency 的 1 worker 计划 90 秒、4 worker 计划 50 秒。实际最后 worker 完成计入阶段分母，不因结果好坏延长或重跑。Baseline/F7 没有本组 durable 控制，因此不能单凭这张跨产品表隔离退休 patch 的收益。", "",
            "所有单元格为 **3 rep median [min,max]**；比值先按同 repetition 相除，再取中位数，不以独立中位数之比替代。", "",
            "## 全部绝对分布", "",
            "吞吐 k writes/s；CPU µs/write；峰值 RSS/PSS MiB；P95/P99/P99.9 µs。CPU 和内存来自 throughput pass，尾部分位数来自独立 latency pass。", "",
            "| Workers | Engine | 吞吐 | CPU/write | RSS | PSS | P95 | P99 | 合格 P99.9 |",
            "|---:|---|---:|---:|---:|---:|---:|---:|---:|"]
    for workers in (1,4):
        for engine in ENGINES:
            values=[workers,engine,cell(workers,engine,"throughput","operations_per_second",1000),
                    cell(workers,engine,"throughput","cpu_ns_per_operation",1000),
                    cell(workers,engine,"throughput","sampled_peak_rss_kib",1024),
                    cell(workers,engine,"throughput","sampled_peak_pss_kib",1024)]
            values += [cell(workers,engine,"latency",q,1000) for q in ("p95_ns","p99_ns","p999_ns")]
            row(values)
    out += ["", "## 候选 / 对照的逐轮比值", "",
            "吞吐比大于 1 更快；CPU/write、进程内存和合格尾分位数比小于 1 更低。不足三个合格 P99.9 配对时保留资格缺口，不用部分中位数冒充完整三轮。", "",
            "| Workers | Reference | 吞吐比 | CPU/write 比 | RSS 比 | PSS 比 | P95 比 | P99 比 | P99.9 比 |",
            "|---:|---|---:|---:|---:|---:|---:|---:|---:|"]
    for workers in (1,4):
        for reference in ("kevy","redis","valkey"):
            row([workers,reference]+[ratio(workers,reference,phase,m) for phase,m in METRICS])
    out += ["", "### 各轮方向，避免仅看汇总", "",
            "下表显示各比较中候选低于对照的轮数；对于吞吐，低于对照意味着更慢；对于 CPU/尾部则意味着更低。", "",
            "| Workers | Reference | 吞吐较低 | CPU/write 较低 | P95 较低 | P99 较低 | 合格 P99.9 较低 |",
            "|---:|---|---|---|---|---|---|"]
    for workers in (1,4):
        for reference in ("kevy","redis","valkey"):
            values=[workers,reference]
            for phase,m in [("throughput","operations_per_second"),("throughput","cpu_ns_per_operation"),("latency","p95_ns"),("latency","p99_ns"),("latency","p999_ns")]:
                p=pairs.get((workers,reference,phase,m))
                values.append(f"{p['ratio_below_one_count']}/{p['pair_count']} 合格对" if p else "无合格配对")
            row(values)
    out += ["", "## 每轮样本、原始 P99.9 与资格", "",
            "仅当每个 run 至少 100,000 样本时，其 P99.9 才合格。raw P99.9 保留，不升级为 SLO；没有用更多 worker 的结果代替 1 worker 的资格。", "",
            "| Workers | Engine | rep 0 / 1 / 2 样本数 | rep 0 / 1 / 2 raw P99.9 ns | rep 0 / 1 / 2 合格 |",
            "|---:|---|---|---|---|"]
    for workers in (1,4):
        for engine in ENGINES:
            rr=[observations[(workers,engine,"latency",rep)] for rep in range(3)]
            row([workers,engine," / ".join(f"{o['samples']:,}" for o in rr),
                 " / ".join(f"{o['metrics']['p999_raw_ns']:,}" for o in rr),
                 " / ".join("是" if o["p999_eligible"] else "否" for o in rr)])
    out += ["", "## 证据与解释边界", "",
            "计时写包含输入复制、完整公共写调用和等待同步成功的路径；初始化、最终 full-payload scan、最终 sync / clean shutdown 与 reopen 在计时之外。Kevy 的最后显式 sync 和 server 的干净关闭可让重开成功，因此重开不能独立证明每个响应之前的 fsync 顺序。另行的 SIGKILL ACK-prefix 见证和源码顺序属于不同证据。",
            "成功写与最终完整恢复没有证明跨产品任意 I/O 错误的发布/回滚一致、一般 durable tx2、设备掉电或稳定介质保证。所有失败语义和持久化说明继续以各产品源码及独立 fault histories 为准，不由吞吐排行替代。",
            "append-only tier 不测试自动压缩、长期日志增长治理或维持有限磁盘占用。RSS/PSS 为 client + 直接 server PID 的采样值，包含运行时/allocator；不含文件系统页缓存，也不等于持续存储 bytes/key。",
            "闭环 CPU/write 是实际完成工作成本，不是同固定到达率的资源占用。三个重复和共同 guest affinity 不证明物理独占、统计显著性或 PMU 因果。全部慢值、反向方向与资格缺口保留，不能从总体结论中删去。",
            "完整计数和逐轮资源在 `DURABLE_NUMERIC_REVIEW.json`；联合五 suite 结果在 `EXTERNAL_RESULTS.md`，源码合同在 `EXTERNAL_RUNNER_REVIEW.md`。", ""]
    output=HERE/"DURABLE_RESULTS.md"
    output.write_text("\n".join(out))
    print(json.dumps({"written":str(output),"observations":48,"p999_eligible":r["eligible_p999_observations"],
                      "all_clean_reopens_passed":True,"snapshot_utc":r["snapshot_utc"]}))

if __name__=="__main__":
    main()
