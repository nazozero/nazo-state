#!/usr/bin/env python3
"""Read-only arithmetic/identity review of the three fixed #42 controls.

Does not import any runner/summary implementation or execute an engine. Full-path
records do not contain histogram bins or payloads: this reviewer verifies their
counts/eligibility and successful source-defined oracles, not absent raw data.
"""
import hashlib
import json
import math
from collections import Counter, defaultdict
from pathlib import Path
from statistics import median

ROOT = Path(__file__).resolve().parent
checks = []
inputs = {}


def require(condition, name):
    if not condition:
        raise AssertionError(name)
    checks.append(name)


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def read(path):
    inputs[str(path.relative_to(ROOT))] = digest(path)
    return json.loads(path.read_text())


def jsonl(path):
    inputs[str(path.relative_to(ROOT))] = digest(path)
    return [json.loads(line) for line in path.read_text().splitlines()]


def close(a, b):
    return math.isclose(a, b, rel_tol=1e-11, abs_tol=1e-9)


def stats(values):
    return {"per_round": values, "median": median(values), "min": min(values), "max": max(values)}


def block_ratio(rows, label, metric):
    # Same-count geometric paired block estimator, independently implemented.
    a = [row[metric] for row in rows if row.get("engine", row.get("label")) == "A"]
    b = [row[metric] for row in rows if row.get("engine", row.get("label")) == label]
    require(len(a) == len(b) == 2, "two observations per block side")
    return math.sqrt((b[0] * b[1]) / (a[0] * a[1]))


def memory_review():
    base = ROOT / "memory-control"
    result = base / "results/fixed-v2"
    plan = read(result / "plan.json")
    for path, expected in plan["inputs_sha256"].items():
        require(digest(base / path) == expected, f"memory input {path}")
    for name in ("baseline", "p2", "reader"):
        require(digest(base / f"sources/{name}.rs") == plan["source_manifest"]["sources"][name]["sha256"], f"memory source {name}")
    require(digest(Path(plan["fixed_scope"]["binary"])) == plan["binary_sha256"], "memory ELF")
    blocks, phases, runs = [], [], []
    for threads in (1, 4):
        rows = jsonl(result / f"threads-{threads}.jsonl")
        meta, complete = rows[0], rows[-1]
        actual = rows[1:-1]
        env = read(result / f"threads-{threads}-environment.json")
        require(env["returncode"] == 0, f"memory threads {threads} exit")
        require(meta["type"] == "metadata" and meta["source_manifest"] == plan["source_manifest"], "memory manifest")
        require(meta["threads"] == threads and meta["actual_layout_equal"], "memory actual layout")
        require(complete["ok"] and complete["measured_phases"] == complete["warmup_phases"] == len(actual) == 144, "memory completeness")
        require(len({row["phase_id"] for row in actual}) == 144, "memory unique phase IDs")
        groups = defaultdict(list)
        sums = defaultdict(set)
        for row in actual:
            require(row["type"] == "phase" and row["measured"] and row["oracle_ok"], "memory oracle flag")
            require(row["operations"] == meta["ops_per_worker"] * threads, "memory fixed operations")
            require(row["full_state_keys_checked"] == meta["keys"] == 16384, "memory full key count")
            require(row["route_fingerprint_fnv64"] == meta["route_fingerprint_fnv64"] and row["bucket_fingerprint_fnv64"] == meta["bucket_fingerprint_fnv64"], "memory layout fingerprint")
            require(close(row["cpu_ns_per_op"], row["process_cpu_ns"] / row["operations"]), "memory CPU arithmetic")
            require(close(row["throughput_ops_s"], row["operations"] * 1e9 / row["wall_ns"]), "memory throughput arithmetic")
            require(len(row["worker_checksums"]) == threads, "memory worker checksum count")
            sums[row["workload"]].add(tuple(row["worker_checksums"]))
            groups[(row["workload"], row["pair"], row["block"])].append(row)
        require(all(len(s) == 1 for s in sums.values()), "memory identical workload checksums across all aliases/repeats")
        for (work, pair, block), g in sorted(groups.items()):
            label = pair[-1]
            g.sort(key=lambda row: row["slot"])
            want = ["A", label, label, "A"] if block % 2 == 0 else [label, "A", "A", label]
            require([r["slot"] for r in g] == [0, 1, 2, 3] and [r["engine"] for r in g] == want, "memory balanced block order")
            blocks.append({"threads": threads, "workload": work, "pair": pair, "round": block,
                           "throughput_ratio": block_ratio(g, label, "throughput_ops_s"),
                           "cpu_ratio": block_ratio(g, label, "cpu_ns_per_op"),
                           "minimum_cpu_ms": min(r["process_cpu_ns"] for r in g) / 1e6})
        phases += actual
        runs.append({"threads": threads, "recorded_pid": meta["pid"], "route": meta["route_fingerprint_fnv64"], "buckets": meta["bucket_fingerprint_fnv64"], "phase_count": len(actual)})
    cells = []
    for threads in (1, 4):
        for work in ("read", "changing_write", "mixed50", "tx2"):
            out = {"threads": threads, "workload": work}
            for label in ("B", "C", "D"):
                rows = sorted((x for x in blocks if x["threads"] == threads and x["workload"] == work and x["pair"] == f"A_vs_{label}"), key=lambda x: x["round"])
                out[label] = {k: stats([r[k] for r in rows]) for k in ("throughput_ratio", "cpu_ratio")}
            cells.append(out)
    old = read(result / "summary.json")["blocks"]
    indexed = {(r["threads"], r["workload"], r["pair"], r["block"]): r for r in old}
    for row in blocks:
        oldrow = indexed[(row["threads"], row["workload"], row["pair"], row["round"])]
        require(close(row["throughput_ratio"], oldrow["throughput_ratio"]) and close(row["cpu_ratio"], oldrow["cpu_per_op_ratio"]), "independent memory summary agreement")
    return {"runs": runs, "measured_phases": len(phases), "total_operations": sum(x["operations"] for x in phases),
            "cpu_ge_50ms": sum(x["process_cpu_ns"] >= 50_000_000 for x in phases), "minimum_cpu_ms": min(x["process_cpu_ns"] for x in phases) / 1e6,
            "source_manifest": plan["source_manifest"], "cells": cells, "blocks": blocks,
            "limits": "Two process invocations, three within-process blocks each; A/C is not subtracted; no latency or memory-footprint ranking."}


def clock_review():
    base = ROOT / "clock-control"
    execution_plan = read(ROOT / "execution/PLAN.json")
    require(digest(base / "target/release/clock-control") == execution_plan["clock_elf_sha256"], "clock ELF")
    output = []
    for size, count in ((64, 96), (4096, 24)):
        rows = jsonl(ROOT / f"execution/clock{size}.stdout")
        manifest, end = rows[0], rows[-1]
        data = [x for x in rows if x["kind"] == "measurement"]
        validations = [x for x in rows if x["kind"] == "validation"]
        receipt = read(ROOT / f"execution/clock{size}.receipt.json")
        require(receipt["returncode"] == 0 and end["ok"] and len(data) == end["runs"] == count, "clock completeness")
        require(sum(x["operations"] for x in data) == end["frames"], "clock frame total")
        source = manifest["source_manifest"]
        for name, entry in source["sources"].items():
            require(digest(base / f"sources/{name}.rs") == entry["sha256"], f"clock frozen source {name}")
        for name, entry in source["wrappers"].items():
            require(digest(base / "wrappers" / name) == entry["sha256"], f"clock wrapper {name}")
        require(digest(base / "src/main.rs") == source["main"]["sha256"], "clock main source")
        groups = defaultdict(list)
        fixed_totals = defaultdict(set)
        for row in data:
            require(row["operations"] == manifest["operations_per_run"] and row["value_bytes"] == size, "clock fixed work")
            require(close(row["cpu_ns_per_frame"], row["thread_cpu_ns"] / row["operations"]), "clock CPU arithmetic")
            require(close(row["frames_per_second"], row["operations"] * 1e9 / row["wall_ns"]), "clock throughput arithmetic")
            require(row["cpu_window_ge_50ms"] == (row["thread_cpu_ns"] >= 50_000_000), "clock CPU eligibility")
            fixed_totals[row["cell"]].add((row["encoded_bytes"], row["checksum"]))
            groups[(row["cell"], row["comparison"], row["round"])].append(row)
        for cell, totals in fixed_totals.items():
            if cell != "ttl":
                require(len(totals) == 1, "clock untimed checksum/byte counts")
        for cell in fixed_totals:
            v = [x for x in validations if x["cell"] == cell]
            require({x["when"] for x in v} == {"before", "after"} and all(x["logical_payloads_equal"] for x in v), "clock before/after decode oracle")
            require(all(x["equal_bytes"] == (cell != "ttl") for x in v), "clock exact byte comparison boundary")
        blocks = []
        for (cell, comparison, block), g in sorted(groups.items()):
            label = "C" if comparison == "AA" else "B"
            g.sort(key=lambda r: r["position"])
            want = ("ACCA" if comparison == "AA" else "ABBA") if block % 2 == 0 else ("CAAC" if comparison == "AA" else "BAAB")
            require("".join(x["label"] for x in g) == want and all(x["order"] == want for x in g), "clock block order")
            blocks.append({"cell": cell, "comparison": comparison, "round": block,
                           "cpu_ratio": block_ratio(g, label, "cpu_ns_per_frame"), "throughput_ratio": block_ratio(g, label, "frames_per_second")})
        cells = []
        for cell in sorted(fixed_totals):
            item = {"cell": cell}
            for pair in ("AA", "AB"):
                group = sorted((x for x in blocks if x["cell"] == cell and x["comparison"] == pair), key=lambda x: x["round"])
                item[pair] = {key: stats([x[key] for x in group]) for key in ("cpu_ratio", "throughput_ratio")}
            cells.append(item)
        output.append({"bytes": size, "runs": count, "frames": end["frames"], "minimum_cpu_ms": min(x["thread_cpu_ns"] for x in data)/1e6,
                       "cpu_ge_50ms": sum(x["thread_cpu_ns"] >= 50_000_000 for x in data), "cells": cells, "blocks": blocks,
                       "wrapper_addresses": manifest["wrapper_addresses"], "source_manifest": source})
    return output


def full_review():
    base = ROOT / "full-path/results/fixed-001"
    plan, build = read(base / "PLAN.json"), read(base / "BUILD.json")
    require(digest(ROOT / "full-path/main.rs") == build["harness_sha256"], "full harness source")
    for variant in build["variants"]:
        directory = Path(variant["elf"]).parents[2]
        require(digest(Path(variant["elf"])) == variant["elf_sha256"], f"full ELF {variant['label']}")
        for name, expected in variant["source_sha256"].items():
            require(digest(directory / "source" / name) == expected, f"full source {variant['label']}/{name}")
        require(digest(directory / "harness/Cargo.lock") == variant["cargo_lock_sha256"], "full dependency lock")
    require(len(plan) == len({x["id"] for x in plan}) == 90, "full plan count")
    require({p.stem for p in base.glob('*.json') if p.name not in ('BUILD.json','PLAN.json')} == {x["id"] for x in plan}, "full exact receipt set")
    data = []
    role_eligibility = Counter()
    variants = {v["label"]: v for v in build["variants"]}
    for scheduled in plan:
        require(scheduled["elf_sha256"] == variants[scheduled["label"]]["elf_sha256"]
                and scheduled["command"][0] == variants[scheduled["label"]]["elf"], "full schedule bound to build")
        row = read(base / (scheduled["id"] + ".json"))
        require(all(row[k] == scheduled[k] for k in scheduled), "full planned command/identity")
        require(row["returncode"] == 0 and row["stderr"] == "", "full successful process")
        observation = json.loads(row["stdout"])
        require(observation["final_and_clean_reopen_oracle"] and not observation["physical_power_loss_test"], "full oracle and crash boundary")
        require(observation["label"] == row["label"], "full label")
        cpu, wall = observation["process_cpu_seconds"], observation["wall_seconds_with_drain"]
        writes, reads = observation["writer_ops"], observation["reader_ops"]
        require(close(observation["writer_tp"], writes/wall) and close(observation["reader_tp"], reads/wall), "full throughput arithmetic")
        require(close(observation["cpu_us_per_durable_write_including_readers"], cpu*1e6/writes), "full CPU/write arithmetic")
        require(close(observation["cpu_ns_per_all_completed_op"], cpu*1e9/(reads+writes)), "full CPU/all arithmetic")
        for role in ("writer", "reader"):
            selected = [r for r in observation["roles"] if r["role"] == role]
            require(len(selected) == observation[role+"s"], "full role worker count")
            require(sum(r["count"] for r in selected) == observation[role+"_ops"], "full role operation count")
            require(len({r["id"] for r in selected}) == len(selected), "full role IDs")
            for r in selected:
                count = r["count"] if observation["pass"] == "latency" else 0
                require(r["samples"] == count, "full per-role sample count")
                require(r["p999_qualified"] == (count >= 100_000) and (r["p999_ns"] is not None) == (count >= 100_000), "full P999 eligibility")
                if count:
                    quantiles = [r[k] for k in ("p50_ns", "p95_ns", "p99_ns", "p999_ns", "max_ns") if r[k] is not None]
                    require(quantiles == sorted(quantiles) and quantiles[0] >= 0, "full quantile ordering")
                    role_eligibility[(row["cell"], row["label"], role, r["p999_qualified"])] += 1
                else:
                    require(all(r[k] is None for k in ("p50_ns","p95_ns","p99_ns","p999_ns","max_ns")), "full nonlatency absent quantiles")
        data.append(observation | {"cell": row["cell"], "round": row["round"], "id": row["id"]})
    indexed = {(x["cell"],x["pass"],x["round"],x["label"]):x for x in data}
    cells = []
    for cell in ("write64", "write4096x4", "mixed64", "mixed_ttl64", "mixed_tx2"):
        for candidate in ("lazy", "reader"):
            item = {"cell":cell,"candidate":candidate,"mixed_work_counts_differ":cell.startswith("mixed")}
            for metric in ("writer_tp","reader_tp","cpu_us_per_durable_write_including_readers","cpu_ns_per_all_completed_op","process_cpu_seconds"):
                values=[]
                for rep in range(3):
                    a,b=(indexed[(cell,"throughput",rep,label)] for label in ("baseline",candidate))
                    if a[metric]: values.append(b[metric]/a[metric])
                item[metric]=stats(values) if values else None
            for kind in ("rss_kib","pss_kib"):
                item["post_"+kind]=stats([indexed[(cell,"throughput",rep,candidate)]["memory_post"][kind]/indexed[(cell,"throughput",rep,"baseline")]["memory_post"][kind] for rep in range(3)])
            item["tails"]={}
            for role in ("writer","reader"):
                item["tails"][role]={}
                for percentile in ("p95_ns","p99_ns","p999_ns"):
                    per_round=[]
                    for rep in range(3):
                        a,b=(indexed[(cell,"latency",rep,label)] for label in ("baseline",candidate))
                        aroles={x["id"]:x for x in a["roles"] if x["role"]==role}
                        broles={x["id"]:x for x in b["roles"] if x["role"]==role}
                        ratios=[broles[i][percentile]/x[percentile] for i,x in aroles.items() if x[percentile] is not None and broles[i][percentile] is not None]
                        per_round.append({"round":rep,"paired_worker_ratios":ratios})
                    # Do not pool histograms or call a statistic of workers a role percentile.
                    item["tails"][role][percentile]=per_round
            cells.append(item)
    return {"processes":len(data),"source_build":build,"cpu_ge_50ms":sum(x["process_cpu_seconds"]>=.05 for x in data),
            "cpu_below_50ms":[x["id"] for x in data if x["process_cpu_seconds"]<.05],
            "operations":{"writer":sum(x["writer_ops"] for x in data),"reader":sum(x["reader_ops"] for x in data)},
            "role_p999_eligibility":[{"cell":k[0],"label":k[1],"role":k[2],"qualified":k[3],"populations":v} for k,v in sorted(role_eligibility.items())],
            "cells":cells,"observations":data,
            "limits":["Only counts, eligibility and quantile ordering can be recomputed; histogram bins and original payloads are absent from these small JSON records.",
                      "Clean-reopen oracle is source-defined and all successful receipts assert it; no independent replay of absent payload logs was performed.",
                      "PSS/RSS are pre/post endpoints, not sampled peaks or engine-exclusive memory.",
                      "Mixed variants execute different reader counts. Neither CPU/write nor CPU/all is a same-work cost comparison.",
                      "Three exploratory fresh-process rounds do not replace five independent formal acceptance rounds."]}


def triple(s):
    return f"{s['median']:.3f} [{s['min']:.3f}, {s['max']:.3f}]"


def main():
    output={"schema":1,"scope":"Independent arithmetic/identity audit; not a new measurement or production adoption", "memory":memory_review(),"clock":clock_review(),"full_path":full_review()}
    output["checks_passed"]=len(checks)
    output["inputs_sha256"]=inputs
    (ROOT/"NUMERIC_REVIEW.json").write_text(json.dumps(output,indent=2,ensure_ascii=False)+"\n")
    lines=["# 独立数值复核：本轮三类固定控制", "", "本复核直接读取原始 JSON/JSONL，用独立 Python 算术实现检查身份、计数、配对比值和资格；没有调用 runner 的汇总代码，没有运行引擎，没有改写原件。仅覆盖 memory fixed-v2、clock64/4096 和 full-path fixed-001，不包含后续 ordinary lazy-clock 候选。", "", "## 1. 完整性与证据边界", "",
           f"- Memory：2 个进程调用、{output['memory']['measured_phases']} measured phases、同数 warmup；{output['memory']['total_operations']:,} 次计时操作。每 phase 的完整键数/返回 checksum/oracle 标记通过，所有变体共享实测路由/桶布局；CPU ≥50 ms 为 {output['memory']['cpu_ge_50ms']}/288，最短 {output['memory']['minimum_cpu_ms']:.3f} ms。",
           f"- Encoding：96+24={sum(x['runs'] for x in output['clock'])} 次测量、{sum(x['frames'] for x in output['clock']):,} 个 frame；untimed byte/checksum 相同、前后 decode 检查通过。CPU ≥50 ms 为 {sum(x['cpu_ge_50ms'] for x in output['clock'])}/120。TTL 仅比较逻辑 payload 和未来截止存在性，不要求不同取时的绝对 timestamp 字节相同。",
           f"- 完整 strict 引擎：{output['full_path']['processes']} 个预定 fresh-process 收据齐全、返回码 0、clean-reopen oracle 标记全部通过；{output['full_path']['operations']['writer']:,} 次 writer 操作、{output['full_path']['operations']['reader']:,} 次 reader 操作。CPU ≥50 ms 为 {output['full_path']['cpu_ge_50ms']}/90。",
           "- 已重新校验固定源码、wrapper、harness、依赖锁与现存 ELF SHA-256 对应收据；所有计数比值由原始整数时长/计数计算。Memory 既有 summary 的全部 block 数值与独立结果一致。",
           "- 完整路径小 JSON 没有 HDR 桶或 payload 日志：可复核每 worker/role 的 samples、P99.9 资格、分位顺序与成功 oracle 的代码范围，不能从不存在的数据独立重建分位秩或回放 payload。内存只记录前后端点，不是峰值。", "", "## 2. Ordinary memory：候选/A 的 CPU/op", "", "每 block 先对两次同侧 phase 取几何均值再相除；表为三 block 比例中位 [最小,最大]。C 是第二份 baseline 定义；不能把 C/A 从候选结果扣掉。", "", "| 线程 | 负载 | P2 B/A | Reader D/A | A/A C/A |", "|---:|---|---:|---:|---:|"]
    for c in output['memory']['cells']:
        lines.append(f"| {c['threads']} | {c['workload']} | {triple(c['B']['cpu_ratio'])} | {triple(c['D']['cpu_ratio'])} | {triple(c['C']['cpu_ratio'])} |")
    lines += ["", "A/A 幅度与候选不利 block 都保留；源码/布局控制排除了部分混杂，两个进程和三个同进程 block 不能证明所有应用 ELF 零回归。此控制没有逐操作时钟、RSS 排名或尾延迟结论。", "", "## 3. Lazy 持久编码：B/A", "", "| payload | cell | CPU/frame 比 | frame 吞吐比 | A/A CPU 比 |", "|---:|---|---:|---:|---:|"]
    for group in output['clock']:
        for c in group['cells']:
            lines.append(f"| {group['bytes']} | {c['cell']} | {triple(c['AB']['cpu_ratio'])} | {triple(c['AB']['throughput_ratio'])} | {triple(c['AA']['cpu_ratio'])} |")
    lines += ["", "该组件执行真实私有编码器、Postcard、输出分配/析构；不包括哈希、锁、callback、原生发布、WAL 或 sync。非 TTL 的省读钟幅度不能乘到完整引擎上。", "", "## 4. 完整 strict 路径：候选/baseline", "", "仅 throughput pass；三轮先逐轮相除，再取中位 [最小,最大]。mixed 为独立 writer 与 reader 闭环，而非固定读写比例。", "", "| 负载 | 候选 | Writer 吞吐比 | Reader 吞吐比 | CPU/写 比（混合时含不同读工作） |", "|---|---|---:|---:|---:|"]
    for c in output['full_path']['cells']:
        reader=triple(c['reader_tp']) if c['reader_tp'] else "—"
        lines.append(f"| {c['cell']} | {c['candidate']} | {triple(c['writer_tp'])} | {reader} | {triple(c['cpu_us_per_durable_write_including_readers'])} |")
    lines += ["", "reader 候选在无旧 TTL 时允许读者跨同步工作，可能完成数千倍额外读取：CPU/写升高不能当等量工作 CPU 退化，CPU/全部操作下降也不能当等量工作省 CPU。仍须单列实际 writer 吞吐、各角色尾延迟、总 CPU 和完成数；不能把增加的 reader 工作隐去。纯写两格才具有相同角色组合的 CPU/写解释。", "", "## 5. 尾部资格与采用限制", "", "| 负载 | 变体 | writer 合格 P99.9 群体 | reader 合格 P99.9 群体 |", "|---|---|---:|---:|"]
    elig=output['full_path']['role_p999_eligibility']
    for cell in ("write64","write4096x4","mixed64","mixed_ttl64","mixed_tx2"):
        for label in ("baseline","lazy","reader"):
            parts=[]
            for role in ("writer","reader"):
                g=[e for e in elig if e['cell']==cell and e['label']==label and e['role']==role]
                parts.append(f"{sum(e['populations'] for e in g if e['qualified'])}/{sum(e['populations'] for e in g)}" if g else "—")
            lines.append(f"| {cell} | {label} | {parts[0]} | {parts[1]} |")
    lines += ["", "资格严格按同进程、同 worker/role 的实际 ≥100,000 样本检查。缺资格的 P99.9 必须为空；不能拼三轮、合并 writer 或借 reader 样本。Reader 单方合格而 baseline 不合格时，没有可报告的配对 P99.9 改善比。P95/P99 也仅是该短探索总体的分位，不是最终稳定尾部承诺。", "", "下表只取单 writer+单 reader 的 reader 候选，同轮对应角色 P99 比值；没有混合多 worker 分位。来自不同完成数量的短总体，不能替代固定到达率下的延迟比较。", "", "| 负载 | Writer P99 比 | Reader P99 比 |", "|---|---:|---:|"]
    for c in output['full_path']['cells']:
        if c['candidate']=='reader' and c['cell'].startswith('mixed'):
            role_stats=[]
            for role in ('writer','reader'):
                values=[row['paired_worker_ratios'][0] for row in c['tails'][role]['p99_ns']]
                role_stats.append(triple(stats(values)))
            lines.append(f"| {c['cell']} | {role_stats[0]} | {role_stats[1]} |")
    lines += ["", "本轮只有三轮、每过程约两秒、fresh-process 默认 RandomState，未进行等到达速率或固定角色工作量完整验收，也没有本轮竞品测量。它验证有限机制并保留局部正反证据，不能替代 baseline 的五轮独立正式验收，不能晋级为全面胜出。详细各轮、各 worker 尾部和原始端点值保存在 NUMERIC_REVIEW.json。", "", f"独立复核通过 {len(checks)} 项身份/算术/资格断言。脚本 independent_numeric_review.py 可只读重放该复核；不重跑实验。"]
    (ROOT/'NUMERIC_REVIEW.md').write_text('\n'.join(lines)+'\n')
    print(json.dumps({'checks':len(checks),'memory_phases':output['memory']['measured_phases'],'clock_runs':sum(x['runs'] for x in output['clock']),'full_processes':output['full_path']['processes'],'full_cpu_ge_50ms':output['full_path']['cpu_ge_50ms']}))


if __name__ == '__main__':
    main()
