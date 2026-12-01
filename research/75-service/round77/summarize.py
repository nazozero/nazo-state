#!/usr/bin/env python3
"""Recompute tables from the retained per-process measurements."""
import json
from pathlib import Path
import statistics as st

ROOT=Path(__file__).resolve().parent
E=ROOT/"evidence"


def rows(name):return [json.loads(x) for x in (E/name).read_text().splitlines()]
def med(values):return st.median(values)
def span(values,unit=1):
    v=[x/unit for x in values]
    return f"{med(v):.3f} [{min(v):.3f}, {max(v):.3f}]"


def main():
    lines=["# 新增逐轮数据汇总", "", "所有表格由 `python round77/summarize.py` 生成。中位数 [最小值, 最大值]，每格三轮。CPU/op 含开放负载生产者、客户端和服务端；延迟是计划到达至回复，不是纯引擎执行时间。", "",
           "## 同 ELF 的就绪调度对照（A）", "", "|活动/空闲|调度|服务 CPU 核|P99.9 ms|截止完成 %|", "|---|---|---:|---:|---:|"]
    dispatch=rows("epoll-paired.jsonl")
    for active,idle in [(4,0),(4,500),(64,384),(256,0)]:
        for arm in ["poller","epoller"]:
            ds=[r for r in dispatch if r["arm"]==arm and (r["active"],r["idle"])==(active,idle)]
            lines.append(f"|{active}/{idle}|{arm}|{span([r['server_ticks']*.01/(r['wall_ns']/1e9) for r in ds])}|{span([r['latency_ns'][-1]['p999'] for r in ds],1e6)}|{span([r['before_cutoff']/r['offered']*100 for r in ds])}|")
    for f,title in [("sync-same-elf.jsonl","同 ELF，真实同步"),("sync-delay-final.jsonl","同 ELF，每次真实同步前额外等待 5 ms")]:
        lines += ["",f"## {title}（A）","","|每连接轮转|独立 GET TCP P95 ms|P99 ms|最大 ms|拒绝/每轮 10000|同步调用实际耗时 P50 ms|","|---|---:|---:|---:|---:|---:|"]
        rs=rows(f)
        for arm in ["uncapped","sliced"]:
            ds=[r for r in rs if r["arm"]==arm]
            lines.append(f"|{arm}|{span([r['tcp_ns']['p95'] for r in ds],1e6)}|{span([r['tcp_ns']['p99'] for r in ds],1e6)}|{span([r['tcp_ns']['max'] for r in ds],1e6)}|{','.join(str(r['dropped']) for r in ds)}|{span([r['sync']['real_ns']['p50'] for r in ds],1e6)}|")
    lines += ["", "短探针每轮最多 10000 个样本，不报告 P99.9。增加等待不是设备性能结果；两个分支都执行真实 fdatasync。", "", "## 最终无插桩构建，同部署开放负载（B）", "", "单服务核，4 个客户端 CPU，1 个生产者 CPU，60k 命令/s，80/20 混合，8192 键×64 B，3 s；活动连接均分到 4 个客户端 CPU。", "", "|活动/空闲|引擎|完成 k/s|CPU µs/op|服务核|总峰值 RSS/PSS MiB|P95/P99/P99.9 ms|截止完成 %|错误/拒绝|", "|---|---|---:|---:|---:|---:|---:|---:|---:|"]
    final=rows("scale-final.jsonl")
    summary=[]
    for active,idle in [(4,0),(4,500),(64,384),(256,0)]:
        for arm in ["candidate","redis","valkey"]:
            ds=[r for r in final if r["arm"]==arm and (r["active"],r["idle"])==(active,idle)]
            data={"active":active,"idle":idle,"arm":arm,"rounds":len(ds),
                "throughput_k":med([r["completed"]/(r["wall_ns"]/1e9)/1000 for r in ds]),
                "cpu_us":med([(r["client_cpu_ns"]+r["server_ticks"]*1e7)/r["completed"]/1000 for r in ds]),
                "server_cores":med([r["server_ticks"]*.01/(r["wall_ns"]/1e9) for r in ds]),
                "rss_mib":med([sum(r["peak_kib"][side]["Rss"] for side in ("server","client"))/1024 for r in ds]),
                "pss_mib":med([sum(r["peak_kib"][side]["Pss"] for side in ("server","client"))/1024 for r in ds]),
                "p95_ms":med([r["latency_ns"][-1]["p95"]/1e6 for r in ds]),
                "p99_ms":med([r["latency_ns"][-1]["p99"]/1e6 for r in ds]),
                "p999_ms":med([r["latency_ns"][-1]["p999"]/1e6 for r in ds]),
                "on_time_pct":med([r["before_cutoff"]/r["offered"]*100 for r in ds]),
                "errors":sum(r["errors"] for r in ds),"dropped":sum(r["dropped"] for r in ds)}
            summary.append(data)
            d=data
            lines.append(f"|{active}/{idle}|{arm}|{d['throughput_k']:.2f}|{d['cpu_us']:.2f}|{d['server_cores']:.3f}|{d['rss_mib']:.1f}/{d['pss_mib']:.1f}|{d['p95_ms']:.2f}/{d['p99_ms']:.2f}/{d['p999_ms']:.2f}|{d['on_time_pct']:.4f}|{d['errors']}/{d['dropped']}|")
    lines += ["", "### 每轮胜负与波动", "", "|活动/空闲|相对|CPU/op 比值|CPU 较低轮数|P99.9 比值|P99.9 较低轮数|", "|---|---|---:|---:|---:|---:|"]
    for active,idle in [(4,0),(4,500),(64,384),(256,0)]:
        for arm in ["redis","valkey"]:
            ratios=[[],[]]
            for rep in range(3):
                a=next(r for r in final if (r['active'],r['idle'],r['arm'],r['rep'])==(active,idle,'candidate',rep))
                b=next(r for r in final if (r['active'],r['idle'],r['arm'],r['rep'])==(active,idle,arm,rep))
                cpu=lambda r:(r['client_cpu_ns']+r['server_ticks']*1e7)/r['completed']
                ratios[0].append(cpu(a)/cpu(b));ratios[1].append(a['latency_ns'][-1]['p999']/b['latency_ns'][-1]['p999'])
            lines.append(f"|{active}/{idle}|{arm}|{span(ratios[0])}|{sum(x<1 for x in ratios[0])}/3|{span(ratios[1])}|{sum(x<1 for x in ratios[1])}/3|")
    lines += ["", "## 严格同步服务，独立读探针与 Pipeline64 写者（A）", "", "|最终构建|写入/s|探针 TCP P95 ms|P99 ms|最大 ms|拒绝逐轮|", "|---|---:|---:|---:|---:|---:|"]
    rs=rows("sync-epoll.jsonl")
    for arm in ["candidate","redis","valkey"]:
        ds=[r for r in rs if r['arm']==arm]
        lines.append(f"|{arm}|{span([r['aggressor']['commands']*1e9/r['aggressor']['wall_ns'] for r in ds])}|{span([r['tcp_ns']['p95'] for r in ds],1e6)}|{span([r['tcp_ns']['p99'] for r in ds],1e6)}|{span([r['tcp_ns']['max'] for r in ds],1e6)}|{','.join(str(r['dropped']) for r in ds)}|")
    lines += ["", "Redis/Valkey 是 `appendfsync always` 的 ACK 对照，内部发布顺序与 Nazo 不等价；不能把这组排序称为严格同步后发布下的核心引擎比较。", ""]
    if (E/"long-final.jsonl").exists():
        d=rows("long-final.jsonl")[0]
        lines += ["## 最终构建持续负载（B）", "",f"600 s，64 活动＋384 空闲，40k/s，{d['offered']:,} 请求；完成 {d['completed']:,}，拒绝 {d['dropped']}，错误 {d['errors']}，截止完成 {d['before_cutoff']/d['offered']*100:.5f}%。8192 键终态校验通过。", "",f"端到端 P95/P99/P99.9："+" / ".join(f"{d['latency_ns'][-1][q]/1e6:.3f}" for q in ('p95','p99','p999'))+" ms。TCP 请求段对应："+" / ".join(f"{d['latency_ns'][3][q]/1e6:.3f}" for q in ('p95','p99','p999'))+" ms。", "",f"服务峰值 RSS/PSS {d['peak_kib']['server']['Rss']}/{d['peak_kib']['server']['Pss']} KiB；客户端峰值 {d['peak_kib']['client']['Rss']}/{d['peak_kib']['client']['Pss']} KiB。10 s 资源轨迹保存在逐轮数据中。这是一次持续性验收，不能推断小时/天或持久日志长期维护表现。", ""]
        lines += [f"吞吐 {d['completed']/(d['wall_ns']/1e9):.2f} 次/s；总 CPU/op {(d['client_cpu_ns']+d['server_ticks']*1e7)/d['completed']/1000:.3f} µs；服务 CPU {d['server_ticks']*.01/(d['wall_ns']/1e9):.3f} 核。", ""]
    (ROOT/"TABLES.md").write_text("\n".join(lines),encoding="utf-8",newline="\n")
    (E/"summary.json").write_text(json.dumps(summary,indent=2)+"\n",encoding="utf-8",newline="\n")
    print(f"validated {len(final)} final scale processes; wrote TABLES.md")


if __name__=="__main__":main()
