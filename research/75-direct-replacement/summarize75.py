#!/usr/bin/env python3
"""Read and verify the compact per-run records; recompute tables."""
import argparse
from collections import defaultdict
import csv
import json
from pathlib import Path
from statistics import median

p = argparse.ArgumentParser()
p.add_argument("data", type=Path)
args = p.parse_args()
root = args.data


def load(name, total):
    rows = [json.loads(line) for line in (root / (name + ".jsonl")).read_text().splitlines()]
    assert len(rows) == total and all(r["errors"] == 0 and r["oracle_keys"] == 8192 for r in rows)
    assert len({r["raw_sha256"] for r in rows}) == total
    for r in rows:
        if r["stride"]:
            assert r["api"]["samples"] == r["request"]["samples"] == r["operations"]
    return rows


def mops(r):
    return r["operations"] * r["keys_per_op"] * 1000 / r["wall_ns"]


def cpu(r):
    return r["cpu_ns"] / (r["operations"] * r["keys_per_op"])


def cores(r):
    return r["cpu_ns"] / r["wall_ns"]


def quantile(r, name):
    return r["request"][name] / 1000


def paired(a, b, field):
    a = sorted(a, key=lambda r: r["rep"])
    b = sorted(b, key=lambda r: r["rep"])
    assert len(a) == len(b) and [r["rep"] for r in a] == [r["rep"] for r in b]
    return [field(x) / field(y) for x, y in zip(a, b)]


def ratio(values, low_good=False):
    wins = sum(v < 1 if low_good else v > 1 for v in values)
    return f"{median(values):.3f} [{min(values):.3f}, {max(values):.3f}] {wins}/{len(values)}"


def table(head, rows):
    print("| " + " | ".join(head) + " |")
    print("|" + "|".join("---" for _ in head) + "|")
    for row in rows:
        print("| " + " | ".join(map(str, row)) + " |")
    print()


def metrics(rate, tail):
    med = lambda f: median(f(r) for r in rate)
    tm = lambda k: median(quantile(r, k) for r in tail)
    return [f"{med(mops):.4f}", f"{med(cpu):.1f}", f"{med(cores):.3f}",
            f'{med(lambda r: r["peak"]["rss_kib"] / 1024):.2f}/{med(lambda r: r["peak"]["pss_kib"] / 1024):.2f}',
            f'{tm("p95"):.2f}/{tm("p99"):.2f}/{tm("p999"):.2f}']


data = {1: load("site1", 160), 2: load("site2", 48)}
cases = {1: (("read", 64), ("mix20", 64), ("read", 4096), ("pipe_get4", 64)), 2: (("read", 64),)}
arms = ("nazo", "kevy", "redis", "valkey")
print("## TCP/RESP2")
print()
print("吞吐与 CPU 来自 rate 配对，尾延迟来自单独的逐批计时配对。Pipeline4 的吞吐和 CPU/op 按命令，延迟为完整一批。")
print()
deployed = []
deployed_pairs = []
for site, rows in data.items():
    for work, size in cases[site]:
        groups = {(arm, stride): [r for r in rows if r["context"] == "tcp"
                  and (r["work"], r["size"], r["arm"], r["stride"]) == (work, size, arm, stride)]
                  for arm in arms for stride in (0, 1)}
        assert all(len(v) == 4 for v in groups.values())
        for arm in arms:
            deployed.append([site, f"{work}/{size}", arm, *metrics(groups[arm, 0], groups[arm, 1])])
        for arm in ("kevy", "redis", "valkey"):
            deployed_pairs.append([site, f"{work}/{size}", arm,
                ratio(paired(groups["nazo", 0], groups[arm, 0], mops)),
                ratio(paired(groups["nazo", 0], groups[arm, 0], cpu), True),
                ratio(paired(groups["nazo", 1], groups[arm, 1], lambda r: quantile(r, "p999")), True)])
table(["站点", "工作/字节", "后端", "M 命令/s", "CPU ns/命令", "平均 CPU 核", "RSS/PSS MiB", "P95/P99/P99.9 µs"], deployed)
print("Nazo 桥接相对同轮竞品。括号内为范围，分数为对 Nazo 有利轮次。")
print()
table(["站点", "工作/字节", "竞品", "吞吐", "CPU/命令", "端到端 P99.9"], deployed_pairs)

print("## 嵌入式、同驱动，无逐笔计时")
print()
cells = []
for site, rows in data.items():
    for work, size in (("read", 64), ("mix20", 64)) if site == 1 else (("read", 64),):
        for n in (131072, 4194304):
            by_arm = [[r for r in rows if r["context"] == "embedded" and
                      (r["work"], r["size"], r["operations"], r["arm"]) == (work, size, n, arm)]
                      for arm in arms[:2]]
            assert all(len(v) == 4 for v in by_arm)
            a, b = by_arm
            cells.append([site, work, n, f"{median(map(mops,a)):.3f}/{median(map(mops,b)):.3f}",
                          ratio(paired(a, b, mops)), ratio(paired(a, b, cpu), True)])
table(["站点", "工作", "调用数", "Nazo/Kevy M op/s", "吞吐比", "CPU/op 比"], cells)

print("## 同一 ELF 的发送合并消融")
print()
flush = load("flush", 32)
cells = []
flush_pairs = []
for work in ("read", "pipe_get4"):
    groups = {(policy, stride): [r for r in flush if (r["work"],r["policy"],r["stride"]) == (work,policy,stride)]
              for policy in ("immediate", "coalesce") for stride in (0,1)}
    assert all(len(v) == 4 for v in groups.values())
    for policy in ("immediate", "coalesce"):
        a, b = groups[policy, 0], groups[policy, 1]
        cells.append([work, policy, *metrics(a, b), f'{median(r["worker_write_all"] / r["worker_commands"] for r in a):.4f}'])
    a, b = groups["coalesce", 0], groups["immediate", 0]
    at, bt = groups["coalesce", 1], groups["immediate", 1]
    flush_pairs.append([work, ratio(paired(a,b,mops)), ratio(paired(a,b,cpu), True),
                        ratio(paired(at,bt,lambda r: quantile(r,"p999")), True)])
table(["工作", "策略", "M 命令/s", "CPU ns/命令", "平均 CPU 核", "RSS/PSS MiB", "P95/P99/P99.9 µs", "write_all/命令"], cells)
table(["合并/立即", "吞吐", "CPU/命令", "端到端 P99.9"], flush_pairs)
print(f'限速计数增量，TCP/嵌入式/消融全部进程最大 {max(r["throttled"] for r in data[1]+data[2]+flush)}。')
print()

print("## F 应用边界的独立复验")
print()
with (root / "f42-rep.csv").open(newline="") as f:
    frows = list(csv.DictReader(f))
assert len(frows) == 240 and len({r["elf_sha256"] for r in frows}) == 1
assert all(int(r["operations"]) == int(r["checked_calls"]) and int(r["errors"]) == 0 and
           int(r["oracle_keys"]) == int(r["keys"]) for r in frows)
conditions = defaultdict(list)
for r in frows:
    k = r["family"], r["work"], int(r["keys"]), int(r["operations"]), r["engine"], r["path"], r["history"]
    conditions[k].append({k: int(v) if k in ("rep", "operations", "wall_ns", "worker_cpu_ns") else v for k, v in r.items()})
assert all(len(v) == 6 for v in conditions.values())
wtp = lambda r: r["operations"] / r["wall_ns"]
wcpu = lambda r: r["worker_cpu_ns"] / r["operations"]
cells = []
for work in ("read", "mix20"):
    for n in (131072, 6400000):
        g = lambda e, path: conditions["dispatch", work, 65536, n, e, path, "none"]
        generic, single = [(g("nazo", path), g("kevy", path)) for path in ("generic", "single")]
        cells.append([work, n, ratio(paired(*generic, wtp)), ratio(paired(*generic, wcpu), True),
                      ratio(paired(*single, wtp)), ratio(paired(*single, wcpu), True)])
table(["工作", "固定调用数", "通用吞吐 N/K", "通用线程 CPU N/K", "单键吞吐 N/K", "单键线程 CPU N/K"], cells)
cells = []
for work in ("read","mix20"):
    for key in (8192, 65536):
        g = lambda e, h: conditions["history", work, key, 131072, e, "single", h]
        cells.append([work, key, *(
            ratio(paired(g("nazo",h),g("kevy",h),wcpu), True) for h in ("none","target","other")
        ), *(
            ratio(paired(g("nazo","target"),g("nazo",h),wcpu), True) for h in ("none","other")
        )])
table(["工作", "键", "未预读 CPU N/K", "目标预读 CPU N/K", "另一表预读 CPU N/K",
       "Nazo 目标/无预读线程 CPU", "Nazo 目标/另一表线程 CPU"], cells)

