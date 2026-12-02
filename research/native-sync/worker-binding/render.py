#!/usr/bin/env python3
from pathlib import Path
from collections import defaultdict
import json
import statistics

root=Path(__file__).resolve().parent
def read(name):
    return json.loads((root/name).read_text(encoding="utf-8"))

screen=read("worker-summary.json")["summary"]
full=read("confirm-summary.json")["summary"]
extra=read("extra-summary.json")["summary"]
confirm=[json.loads(s) for s in (root/"confirm-rounds.jsonl").read_text().splitlines()]
rows=["# 逐轮数据摘要","","吞吐、CPU/op、RSS/PSS 使用不逐笔计时进程。P95、P99、P99.9 使用独立计时进程，衡量公开 API 调用至返回。混合格主表延迟为写角色。单位分别为 ops/s、µs/op、MiB、ms。— 表示样本门不足。",""]

def m(stats,name,div=1,digits=3):
    v=stats.get(name)
    return f'{v["median"]/div:.{digits}f}' if v else "—"

def p(stats,k):
    v=stats[k]
    vals=v["rounds"]
    good=sum(x>1 if k=="ops_s" else x<1 for x in vals)
    return f'{statistics.median(vals):.3f} [{min(vals):.3f},{max(vals):.3f}] {good}/{len(vals)}'

headers=["| 格 | 实现 | 吞吐 | CPU/op | RSS | PSS | 写 P95 | 写 P99 | 写 P99.9 |",
         "|---|---|---:|---:|---:|---:|---:|---:|---:|"]
for title,keys,source,prefix in (
    ("初筛",("four4k","one4k"),screen,""),
    ("独立六轮",("four4k","one4k","four64-mixed20","four4k-mixed20"), full,"write_"),
):
    rows += [f"## {title}","",*headers]
    for key in keys:
        cell=source[key]
        for arm in ("plain","key","worker","kevy"):
            if arm not in cell: continue
            s=cell[arm]
            result=[
                m(s,"ops_s",1,0),m(s,"cpu_ns_op",1000,2),m(s,"rss_kib",1024,2),m(s,"pss_kib",1024,2),
                m(s,prefix+"p95_ns",1e6),m(s,prefix+"p99_ns",1e6),m(s,prefix+"p999_ns",1e6),
            ]
            rows.append("| "+" | ".join([key,arm,*result])+" |")
    rows += ["","| 格 | worker ÷ 对照 | 吞吐 | CPU/op | 写 P95 | 写 P99 |",
             "|---|---|---|---|---|---|"]
    for key in keys:
        for cmp in ("plain","key","kevy"):
            name="worker/"+cmp
            if name not in source[key]: continue
            s=source[key][name]
            rows.append("| "+" | ".join([key,cmp,*[p(s,k) for k in ("ops_s","cpu_ns_op","p95_ns","p99_ns")]])+" |")
    rows.append("")

rows += ["## 一轮达到样本门的 4×4 KiB 写入尾部","",
    "| 实现 | 实际写样本数 | 写 P95 (ms) | 写 P99 (ms) | 写 P99.9 (ms) |",
    "|---|---:|---:|---:|---:|"]
for r in sorted((r for r in confirm if r["cell"]=="four4k-tail100k"),key=lambda r:r["arm"]):
    api=r["roles"]["write"]["api"]
    samples=api.get("samples",api.get("count"))
    assert samples==100_000 and api["p999_ns"] is not None
    rows.append("| "+" | ".join([r["arm"],str(samples),*[f"{api[k]/1e6:.3f}" for k in ("p95_ns","p99_ns","p999_ns")]])+" |")

rows += ["","## 80/20 的普通命中读","", "| 格 | 实现 | 读 P95 (µs) | 读 P99 (µs) |",
         "|---|---|---:|---:|"]
for cell in ("four64-mixed20","four4k-mixed20"):
    for arm in ("plain","worker","kevy"):
        s=full[cell][arm]
        rows.append("| "+" | ".join([cell,arm,m(s,"read_p95_ns",1000),m(s,"read_p99_ns",1000)])+" |")

rows += ["","## 两个活跃调用线程的稀疏负控","",
         "| 实际路由 | 吞吐 (ops/s) | CPU µs/op |",
         "|---|---:|---:|"]
for arm in ("same","different"):
    a=extra[arm]
    rows.append(f'| {arm} | {m(a,"ops_s",1,0)} | {m(a,"cpu_ns_op",1000,2)} |')

rows += ["","## 生命周期","",
         "单位为 ms。checkpoint 取每进程的三个窗口中位数。Kevy 使用 256 分片官方逐分片 save_snapshot。三臂均先停止写入再执行维护。不同的跨文件崩溃合同在此保持分列。","",
         "| 实现 | 初始化打开 | 512 键初始化写 | checkpoint | 正常重开 | 完整墙钟 | 完整 CPU |",
         "|---|---:|---:|---:|---:|---:|---:|"]
for arm in ("plain","worker","kevy"):
    keys=("open_wall_ns","fill_wall_ns","checkpoint_wall_ns","reopen_wall_ns","total_wall_ns","total_cpu_ns")
    rows.append("| "+" | ".join([arm,*[m(extra[arm],k,1e6,2) for k in keys]])+" |")
(root/"TABLES.md").write_text("\n".join(rows)+"\n",encoding="utf-8")

