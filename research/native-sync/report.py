#!/usr/bin/env python3
"""Write the compact report for the predeclared native Sync panel."""
import csv
import hashlib
import json
from collections import defaultdict
from pathlib import Path
import statistics
import sys


CELLS = ("q4-4k", "q1-4k", "q1-64")
ARMS = ("plain", "direct", "reuse", "kevy")


def load(path):
    return json.loads(path.read_text())


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def median(values):
    return statistics.median(values)


def fmt(value, digits=2):
    return f"{value:.{digits}f}" if value is not None else "—"


def markdown(path, rows, plan):
    groups = defaultdict(dict)
    for r in rows:
        groups[r["cell"], r["pass_name"], r["arm"]][r["rep"]] = r

    def group(cell, phase, arm):
        return groups[cell, phase, arm]

    def vals(g, metric):
        return [r["measures"][metric] for r in g.values() if r["measures"].get(metric) is not None]

    def paired(g, b, metric):
        ratio = [g[k]["measures"][metric] / b[k]["measures"][metric] for k in g.keys() & b.keys()
                 if g[k]["measures"].get(metric) is not None and b[k]["measures"].get(metric)]
        if not ratio:
            return "—"
        wins = sum(x > 1 if metric == "throughput" else x < 1 for x in ratio)
        return f"{median(ratio):.3f} [{min(ratio):.3f}, {max(ratio):.3f}] {wins}/{len(ratio)}"

    o = [
        "# 强同步覆盖实验数据",
        "",
        "吞吐和 CPU/op 取不逐笔计时阶段。RSS/PSS 取该阶段进程采样峰值。P95 和 P99 取另一组逐笔计时进程，衡量公开 API 从调用到返回的时间。P99.9 每个进程需有 100,000 个样本。所有变化均为同轮配对，括号为范围，末列计数为有利轮数。",
        "",
        "| 并发与大小 | 实现 | ops/s | CPU µs/op | RSS MiB | PSS MiB | P95 ms | P99 ms | P99.9 ms | 逐笔样本/轮 |",
        "|---|---|---:|---:|---:|---:|---:|---:|---:|---:|",
    ]
    for cell in CELLS:
        for arm in ARMS:
            t, l = (group(cell, phase, arm) for phase in ("throughput", "latency"))
            metrics = [
                (t, "throughput", 1, 0), (t, "cpu_ns_per_op", 1000, 2),
                (t, "rss_kib", 1024, 2), (t, "pss_kib", 1024, 2),
                (l, "p95_ns", 1e6, 3), (l, "p99_ns", 1e6, 3), (l, "p999_ns", 1e6, 3),
            ]
            values = []
            for g, key, scale, decimals in metrics:
                v = vals(g, key)
                values.append(fmt(median(v) / scale if v else None, decimals))
            counts = [p["aggregate_sample_count"] for p in l.values()]
            o.append("| " + " | ".join([cell, arm, *values, f"{min(counts)}–{max(counts)}"]) + " |")

    o += [
        "",
        "| 并发与大小 | 实现 ÷ 对照 | 吞吐 | CPU/op | P95 | P99 |",
        "|---|---|---|---|---|---|",
    ]
    for cell in CELLS:
        for arm in ARMS[1:]:
            cells = [cell, f"{arm} ÷ plain"]
            for phase, metric in (("throughput","throughput"), ("throughput","cpu_ns_per_op"),
                                  ("latency","p95_ns"), ("latency","p99_ns")):
                cells.append(paired(group(cell, phase, arm), group(cell, phase, "plain"), metric))
            o.append("| " + " | ".join(cells) + " |")
    o.append("| plain-check | plain ÷ stock | " + " | ".join([
        paired(group("plain-check", "throughput", "plain"), group("plain-check", "throughput", "stock"), metric)
        for metric in ("throughput", "cpu_ns_per_op")
    ]) + " | — | — |")

    o += [
        "",
        "以下仅为独立拦截计数进程的中位数。用户态系统调用阻塞时间按各线程累加，可含调度时间。每个进程内文件描述符去重，拦截到的重叠指系统调用边界。",
        "",
        "| 并发与大小 | 实现 | malloc/op | realloc/op | malloc bytes/op | write+writev/op | 写入 bytes/op | 同步/op | 同步阻塞 µs/op | 同步 FD | 峰值重叠 |",
        "|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|",
    ]
    for diagnostic, label in (("diagnostic4", "q4-4k"), ("diagnostic1", "q1-64")):
        for arm in ARMS:
            records = group(diagnostic,"throughput",arm)
            values = defaultdict(list)
            for r in records.values():
                d = r["diag_counts"]
                n = r["measures"]["operations"]
                for k in ("malloc", "realloc", "malloc_bytes", "bytes", "sync"):
                    values[k].append(d[k] / n)
                values["write_calls"].append((d["write"] + d["writev"]) / n)
                values["wait_us"].append(d["sync_ns_sum"] / n / 1000)
                for k in ("sync_fd_distinct", "sync_peak"):
                    values[k].append(d[k])
            keys = ("malloc","realloc","malloc_bytes","write_calls","bytes","sync","wait_us","sync_fd_distinct","sync_peak")
            o.append("| " + " | ".join([label, arm, *[fmt(median(values[k]), 3) for k in keys]]) + " |")

    checks = sum(bool(r["final_oracle"]["passed"] and r["reopen"]["passed"]) for r in rows)
    o += ["", f"完成 {len(rows)}/{len(plan['rows'])} 个独立进程。{checks} 个进程通过 1024 个键全值比对和正常重开。"]
    path.write_text("\n".join(o) + "\n", encoding="utf-8")


def write_rounds(path, rows):
    fields = [
        "id","cell","arm","rep","pass","workers","payload","seed","ops","ops_s","cpu_ns_op","rss_kib",
        "pss_kib","samples","p95_ns","p99_ns","p999_ns","window_ns","process_wall_ns","process_cpu_ns",
        "changed_keys","oracle","reopen","malloc","realloc","malloc_bytes","write","writev","bytes","sync",
        "sync_ns_sum","sync_fd_distinct","sync_peak","raw_sha256","stderr_sha256",
    ]
    with path.open("w", encoding="utf-8", newline="") as f:
        c = csv.writer(f)
        c.writerow(fields)
        for r in rows:
            m, d = r["measures"], r.get("diag_counts",{})
            c.writerow([
                *[r[k] for k in ("id","cell","arm","rep","pass_name","workers","payload","seed")],
                m["operations"], round(m["throughput"],3), round(m["cpu_ns_per_op"],3),
                m["rss_kib"], m["pss_kib"], r["aggregate_sample_count"], m["p95_ns"], m["p99_ns"], m["p999_ns"],
                r["window_ns"],r["lifecycle_wall_ns"],r["lifecycle_cpu_ns"],r["final_oracle"]["changed_keys"],
                r["final_oracle"]["passed"],r["reopen"]["passed"],
                *[d.get(k) for k in fields[23:33]], r["raw_sha256"],r["stderr_sha256"],
            ])


def main():
    measured, out = map(Path, sys.argv[1:])
    p, records = measured / "plan.json", measured / "reruns.jsonl"
    plan = load(p)
    rows = [json.loads(line) for line in records.read_text().splitlines()]
    assert [r["id"] for r in rows] == [r["id"] for r in plan["rows"]], "incomplete or changed order"
    assert all(r["status"] == "recorded" for r in rows), "failed rows remain in the raw receipts"
    assert all(r["plan_sha256"] == sha(p) for r in rows)
    out.mkdir(exist_ok=True)
    write_rounds(out / "rounds.csv", rows)
    markdown(out / "TABLES.md", rows, plan)
    receipt = {k:v for k,v in plan.items() if k!="rows"}
    receipt.update(plan_sha256=sha(p), reruns_sha256=sha(records), completed=len(rows),
                   rounds_sha256=sha(out / "rounds.csv"))
    (out / "receipt.json").write_text(json.dumps(receipt, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
