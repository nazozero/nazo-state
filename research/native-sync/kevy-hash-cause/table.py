#!/usr/bin/env python3
from pathlib import Path
import json

root=Path(__file__).resolve().parent
data=json.loads((root/"summary.json").read_text(encoding="utf-8"))["summary"]
rounds=[json.loads(s) for s in (root/"rounds.jsonl").read_text().splitlines()]
cells=("hit65k","miss65k","hit8k","mixed65k")
arms=("nazo","official","dispatch","random")
o=["# 普通 Memory API 测量","",
   "四调用者、256 分片、64 B 值。吞吐和 CPU/op 来自不逐笔计时的独立进程。P95、P99、P99.9 来自另外的 262,144 样本进程。— 表示该格未预注册尾时延检查。CPU/op 包含进程窗口的生成与线程收尾。","",
   "| 负载 | 实现 | Mop/s | CPU ns/op | RSS MiB | PSS MiB | P95 ns | P99 ns | P99.9 ns |",
   "|---|---|---:|---:|---:|---:|---:|---:|---:|"]
for cell in cells:
    for arm in arms:
        arm_data=data[cell][arm]
        cols=[cell,arm]
        for k,scale,d in (("throughput",1e6,2),("cpu_ns_per_op",1,2),("rss_kib",1024,2),("pss_kib",1024,2),
                          ("p95_ns",1,0),("p99_ns",1,0),("p999_ns",1,0)):
            cols.append(f'{arm_data[k]["median"]/scale:.{d}f}' if k in arm_data else "—")
        o.append("| "+" | ".join(cols)+" |")
o+=["","每个单元格是三轮先配对后取中位。方括号是范围，末尾为对分子的有利轮数。","",
    "| 负载 | 分子 ÷ 分母 | 吞吐 | CPU/op |",
    "|---|---|---|---|"]
for cell in cells:
    for arm in ("official/nazo","dispatch/official","random/dispatch","random/nazo"):
        cols=[cell,arm]
        for k in ("throughput","cpu_ns_per_op"):
            v=data[cell][arm][k]
            good=sum((x>1 if k=="throughput" else x<1) for x in v["rounds"])
            cols.append(f'{v["median"]:.3f} [{v["min"]:.3f},{v["max"]:.3f}] {good}/{len(v["rounds"])}')
        o.append("| "+" | ".join(cols)+" |")
o+=["","## 真实调用次数","",
    "独立计数的每个进程按相同工作执行 16,384 次。同一 PID 使用同一个随机状态逐项检查数组和借用 slice，包括实际命中键与缺失键。诊断数字只使用调用计数和自身验证结果。","",
    "| 负载 | 分片数 | 同 ELF 模式 | 实际 hash 调用 | hash/API | 验证键数 |",
    "|---|---:|---|---:|---:|---:|"]
for row in rounds:
    if row["diagnostic"]:
        d=row["hash_counts"]
        o.append(f'| {row["cell"]} | {row["shards"]} | {row["arm"]} | {d["reached"]} | {d["per_api_op"]:.0f} | {d["salt_verified_actual_keys"]} |')
(root/"TABLES.md").write_text("\n".join(o)+"\n",encoding="utf-8")

