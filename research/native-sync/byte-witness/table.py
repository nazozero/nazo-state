#!/usr/bin/env python3
import json
from pathlib import Path
import statistics

root=Path(__file__).resolve().parent
rows=json.loads((root/"summary.json").read_text(encoding="utf-8"))["summary"]
reopen=json.loads((root/"recovery-receipt.json").read_text(encoding="utf-8"))
cells=("four4k","four64-mixed","four4k-mixed","one64")
arms=("plain-vec","plain-bulk","v2-vec","v2-bulk","kevy")
o=["# 七项指标和同轮比较","",
   "吞吐、CPU/op、RSS/PSS 用独立不逐笔计时进程。主表尾部是公开写 API 的调用到返回，来自独立计时进程。P99.9 的同过程同角色 100,000 样本门无法在短格满足。混合各角色的样本和请求延迟留在逐轮表。","",
   "| 负载 | 路径 | ops/s | CPU µs/op | RSS MiB | PSS MiB | 写 P95 ms | 写 P99 ms | P99.9 |",
   "|---|---|---:|---:|---:|---:|---:|---:|---:|"]
def value(c,a,k,div,digits):
    q=rows[c][a].get(k)
    return f'{q["median"]/div:.{digits}f}' if q else "—"
for cell in cells:
    for a in arms:
        v=[cell,a]
        for k,div,n in (
            ("ops_s",1,1),("cpu_ns_op",1000,2),("rss_kib",1024,2),("pss_kib",1024,2),
            ("write_p95_ns",1e6,3),("write_p99_ns",1e6,3),("write_p999_ns",1e6,3),
        ):
            v.append(value(cell,a,k,div,n))
        o.append("| "+" | ".join(v)+" |")

o+=["","| 负载 | 分子 ÷ 分母 | 吞吐 | CPU/op | 写 P95 | 写 P99 |",
    "|---|---|---|---|---|---|"]
for c in cells:
    for a in ("plain-bulk/plain-vec","v2-bulk/v2-vec","v2-vec/kevy","v2-bulk/kevy","v2-bulk/plain-vec"):
        v=[c,a]
        for k in ("ops_s","cpu_ns_op","write_p95_ns","write_p99_ns"):
            s=rows[c][a][k]
            favorable=sum(x>1 if k=="ops_s" else x<1 for x in s["rounds"])
            v.append(f'{s["median"]:.3f} [{s["min"]:.3f},{s["max"]:.3f}] {favorable}/3')
        o.append("| "+" | ".join(v)+" |")

o+=["","以上比值先按同轮相除。末尾为分子的有利轮数。","",
    "| 4×4 KiB 覆盖 | 初始化打开墙钟 ms | 重开墙钟 ms | 重开 CPU ms | 完整进程 CPU ms |",
    "|---|---:|---:|---:|---:|"]
for a in arms:
    v=[a]
    for k in ("initial_open_wall_ns","clean_reopen_wall_ns","clean_reopen_cpu_ns","lifecycle_cpu_ns"):
        v.append(value("four4k",a,k,1e6,3))
    o.append("| "+" | ".join(v)+" |")
o+=["","## 同一真实 V2 映像的重开消融","",
    "| 分子 ÷ 分母 | 进程 CPU | 墙钟 |",
    "|---|---:|---:|"]
v=["Bulk ÷ Vec"]
for k in ("open_cpu_ns","open_wall_ns"):
    z={(r["rep"],r["codec"]):r[k] for r in reopen["rows"]}
    ratios=[z[i,"bulk"]/z[i,"vec"] for i in range(6)]
    v.append(f"{statistics.median(ratios):.3f} [{min(ratios):.3f},{max(ratios):.3f}] {sum(x<1 for x in ratios)}/6")
o.append("| "+" | ".join(v)+" |")
o+=["","## 混合读取延迟","",
    "| 负载 | 路径 | 读 P95 ms | 读 P99 ms |",
    "|---|---|---:|---:|"]
for c in ("four64-mixed","four4k-mixed"):
    for a in arms:
        o.append("| "+" | ".join([c,a,value(c,a,"read_p95_ns",1e6,4),value(c,a,"read_p99_ns",1e6,4)])+" |")
(root/"TABLES.md").write_text("\n".join(o)+"\n",encoding="utf-8")

