import argparse
import csv
import json
from pathlib import Path
from statistics import median

parser = argparse.ArgumentParser()
parser.add_argument("out", type=Path)
args = parser.parse_args()
out = args.out
rows = [json.loads(l) for l in (out / "raw.jsonl").read_text().splitlines()]
with (out / "pairs.csv").open() as f:
    paired = {(r["profile"], r["comparison"], r["metric"]):r for r in csv.DictReader(f)}
with (out / "absolute.csv").open() as f:
    absolute = {(r["profile"],r["arm"]):r for r in csv.DictReader(f)}
profiles = ["get32", "mix32-p16", "hot-incr", "get65536"]
names = ["32 B GET", "32 B 混合 P16", "共享热键 INCR", "64 KiB GET"]
print("# TCP Memory 跨路径对照")
print()
print(f"以相同服务参数和完整回复校验客户端，交替运行同一基线的两个进程和基线/候选两个进程。另运行 Kevy 7.0.0、KiviDB 1.2.2、Redis 8.12.0 和 Valkey 9.2.1。六轮合计 {len(rows)} 个进程、{sum(r['ops'] for r in rows):,} 条计时命令，逐条核对实际回复与最终状态。")
print()
print("8 个连接、64 键/连接，热键 INCR 共享同一个计数器。混合负载为 75% GET、25% SET，每连接流水深度 16。其他格每连接一个在途请求。服务绑定 CPU 0–2，客户端 CPU 3–4。六类比较块轮换次序，两个 Nazo 比较块分别交换配对顺序。绝对值取六次中位数；相对值先在每轮配对，再取中位数。")
print()
print("| 场景 | 主线 | 候选 | Kevy | KiviDB | Redis | Valkey |")
print("|---|---:|---:|---:|---:|---:|---:|")
for p, name in zip(profiles, names):
    print("| "+ " | ".join([name] + [f"{float(absolute[p,a]['ops_s'])/1000:,.1f}" for a in ["baseline","candidate","kevy","kivi","redis","valkey"]]) + " |")
print()
print("单位为千条命令/秒。下面为候选/基线与同一基线第二臂/第一臂比值。括号内为六轮最小至最大。延迟按批次往返统计。")
for metric in ["ops_s","p99_us","p999_us","cpu_us_op","pss_kib"]:
    print()
    print("| "+metric+" | 候选/基线 | 同一基线 A/A |")
    print("|---|---:|---:|")
    for p, name in zip(profiles,names):
        cells=[]
        for comp in ["candidate/baseline","a2/a1"]:
            r = paired[p,comp,metric]
            cells.append(f"{float(r['median']):.3f} ({float(r['minimum']):.3f}–{float(r['maximum']):.3f})")
        print("| "+" | ".join([name]+cells)+" |")
print()
print("CPU 使用 /proc 进程计数，分辨率为 10 ms；进程 PSS 在连接尚存、计时阶段结束时读取。每次大值 GET 只有 8,192 条计时命令，其 P99.9 由约八个最慢样本决定。该闭环对照描述此工作集、并发、主机和进程的实际范围。")
