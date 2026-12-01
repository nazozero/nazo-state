#!/usr/bin/env python3
"""Recompute compact evidence and report paired distributions."""
import argparse
from collections import defaultdict
import json
from pathlib import Path
from statistics import median

parser = argparse.ArgumentParser()
parser.add_argument("dir", type=Path)
root = parser.parse_args().dir
ARMS = ("nazo", "redis", "valkey")


def read(name, expected):
    rows = [json.loads(s) for s in (root / (name + ".jsonl")).read_text().splitlines()]
    assert len(rows) == expected, (name, len(rows))
    return rows


def table(cols, rows):
    fmt = lambda row: "| " + " | ".join(map(str, row)) + " |"
    print(fmt(cols))
    print(fmt(["---"] * len(cols)))
    for row in rows:
        print(fmt(row))
    print()


def groups(rows, fields):
    result = defaultdict(list)
    for r in rows:
        result[tuple(r[k] for k in fields)].append(r)
    return result


def stat(a, f, spec=".3f"):
    return format(median(map(f, a)), spec)


def ratio(a, b, f, lower=False):
    a = sorted(a, key=lambda r: r["rep"])
    b = sorted(b, key=lambda r: r["rep"])
    assert [r["rep"] for r in a] == [r["rep"] for r in b]
    v = [f(x) / f(y) for x, y in zip(a, b)]
    wins = sum(x < 1 if lower else x > 1 for x in v)
    return f"{median(v):.3f} [{min(v):.3f}, {max(v):.3f}] {wins}/{len(v)}"


print("# #75 独立服务候选逐轮汇总")
print()
print("## 闭环 TCP")
print()
print("CPU 含服务端与客户端。每格三轮。Pipeline4 中吞吐和 CPU/命令按命令，P95/P99/P99.9 为整批。")
print()
overall_closed = []
pairs = []
for site, n in (("a", 90), ("b", 36)):
    rows = read("closed76-" + site, n)
    assert all(r["errors"] == 0 and r["oracle_keys"] == 8192 and r["operations"] == 131072 for r in rows)
    assert all(r["request"]["samples"] == 131072 if r["stride"] else r["request"]["samples"] == 0 for r in rows)
    for (w, size), rows in groups(rows, ("work", "size")).items():
        scenarios = groups(rows, ("arm", "stride"))
        tp = lambda r: r["operations"] * r["keys_per_op"] * 1e3 / r["wall_ns"]
        cpu = lambda r: r["cpu_ns"] / (r["operations"] * r["keys_per_op"])
        p9 = lambda r: r["request"]["p999"] / 1000
        for arm in ARMS:
            rate, tail = (scenarios[arm, mode] for mode in (0, 1))
            assert len(rate) == len(tail) == 3
            overall_closed.append([site, f"{w}/{size}", arm, stat(rate,tp),
                stat(rate,cpu,".0f"), stat(rate,lambda r: r["cpu_ns"]/r["wall_ns"]),
                f'{stat(rate,lambda r:r["peak"]["rss_kib"]/1024,".2f")}/{stat(rate,lambda r:r["peak"]["pss_kib"]/1024,".2f")}',
                "/".join(stat(tail,lambda r:r["request"][p]/1000,".2f") for p in ("p95","p99","p999"))])
        for arm in ARMS[1:]:
            a, b = scenarios["nazo",0], scenarios[arm,0]
            pairs.append([site, f"{w}/{size}", arm, ratio(a,b,tp), ratio(a,b,cpu,True),
                          ratio(scenarios["nazo",1],scenarios[arm,1],p9,True)])
table(["站点","任务/字节","引擎","M 命令/s","CPU ns/命令","平均 CPU 核","RSS/PSS MiB","P95/P99/P99.9 µs"],overall_closed)
table(["站点","任务/字节","Nazo 相对","吞吐比","CPU/命令比","P99.9 比"],pairs)

print("## 有界队列开放负载")
print()
print("截止完成占名义到达，拒绝为用户态队列满。CPU/命令含独立生产者、客户端和服务端，服务端核数单列。已接受迟到请求继续排空。")
print()
oprows = []
decomp = []
qual = []
for site, n in (("a", 81), ("b", 27), ("long-b", 3)):
    label = "long76-b" if site == "long-b" else "open76-" + site
    ticks = json.loads((root / (label + ".manifest.json")).read_text())["clock_ticks"]
    rows = read(label, n)
    assert all(r["errors"] == 0 and r["oracle_keys"] == 8192 and
               r["completed"] + r["dropped"] == r["offered"] for r in rows)
    for (w, size, rate), group in groups(rows, ("work", "size", "rate_jobs")).items():
        peak_rate = []
        for arm in ARMS:
            rs = [r for r in group if r["arm"] == arm]
            assert len(rs) == (1 if site == "long-b" else 3)
            width = rs[0]["commands_per_job"]
            window = 30 if site == "long-b" else 1.5
            combined = lambda r: r["client_cpu_ns"] + r["server_ticks"] * 1e9/ticks
            cpu = lambda r: combined(r) / (r["completed"] * width)
            frac = lambda r: 100 * r["before_cutoff"] / r["offered"]
            drop = lambda r: 100 * r["dropped"] / r["offered"]
            def lat(i, p="p999", factor=1000):
                values = [r["latency_ns"][i][p] / factor for r in rs if r["latency_ns"][i][p] is not None]
                return f"{median(values):.2f}" if values else "—"
            oprows.append([site, f"{w}/{size}", rate * width, arm,
                           stat(rs,lambda r:r["before_cutoff"]*width/window,".0f"),
                           stat(rs,frac), stat(rs,drop), stat(rs,cpu,".0f"),
                           stat(rs,lambda r:combined(r)/r["wall_ns"],".2f"),
                           stat(rs,lambda r:r["server_ticks"]/ticks*1e9/r["wall_ns"],".2f"),
                           stat(rs,lambda r:r["peak_rss_kib"]/1024,".2f")+"/"+stat(rs,lambda r:r["peak_pss_kib"]/1024,".2f"),
                           "/".join(lat(4,p,1e6) for p in ("p95","p99","p999"))])
            decomp.append([site,f"{w}/{size}",rate*width,arm,lat(0,factor=1e6),lat(1,factor=1e6),
                           lat(2),lat(3),lat(4,factor=1e6)])
            if all(r["dropped"] == 0 and frac(r) >= 99 and not r["throttled"] for r in rs):
                peak_rate.append(arm)
        qual.append([site, f"{w}/{size}", rate * width, ", ".join(peak_rate) or "—",
                     max(r["throttled"] for r in group)])
table(["站点","任务/字节","目标命令/s","引擎","截止命令/s","截止完成 %","拒绝 %",
       "CPU ns/命令","总 CPU 核","服务 CPU 核","峰值 RSS/PSS MiB","端到端 P95/P99/P99.9 ms"],oprows)
print("各段 P99.9 独立取分位，不能相加。TCP 请求段包含套接字与服务进程内的等待、执行及发送。")
print()
table(["站点","任务/字节","目标命令/s","引擎","生成迟到 ms","用户队列 ms","编码 µs",
       "TCP µs","端到端 ms"],decomp)
table(["站点","任务/字节","目标命令/s","各轮均 ≥99% 截止完成且零拒绝、零可见节流","本 cgroup 最大节流增量"],qual)

print("## 单连接 Sync ACK、普通 overlay")
print()
rows = read("sync76", 9)
assert all(r["reopened_verified_keys"] == 128 and not r["p999_ns"] for r in rows)
ps = []
for arm in ARMS:
    rs = [r for r in rows if r["arm"] == arm]
    ps.append([arm,stat(rs,lambda r:r["ops_s"],".0f"),stat(rs,lambda r:r["total_cpu_ns_op"],".0f"),
               stat(rs,lambda r:r["server_cpu_ns_op"],".0f"),
               stat(rs,lambda r:r["rss_kib"]/1024,".2f")+"/"+stat(rs,lambda r:r["pss_kib"]/1024,".2f"),
               stat(rs,lambda r:r["p95_ns"]/1e6),stat(rs,lambda r:r["p99_ns"]/1e6),
               "3/3"])
table(["引擎","写入/s","总 CPU ns/op","服务 CPU ns/op","RSS/PSS MiB","P95 ms","P99 ms","SIGKILL 后重开校验"],ps)
