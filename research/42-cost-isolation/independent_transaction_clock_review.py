#!/usr/bin/env python3
"""Read-only audit of the fixed 352140a native control and call-count evidence.

This script never builds or runs a benchmark and never imports its runner.
It derives paired ratios from integer duration/operation fields, then checks
the runner's separate summary. --verify-snapshots needs no git objects or ELF.
"""
import argparse
import hashlib
import json
import math
import statistics
from collections import Counter
from pathlib import Path

HERE = Path(__file__).resolve().parent
CONTROL = HERE / "transaction-clock-control"
COUNT = HERE / "transaction-clock-count"
RESULTS = CONTROL / "results/fixed-five-processes"
SPECS = {
    "baseline": ("af3f425c13d345e168eddb91dec60ee53baee237",
                 "42fbfe23eae90b58c7a8dc713daeee991f2a7d6bf687644fae517d1574df0053", 32788),
    "candidate": ("352140a095a9ea7e0bea85356b6a6bca3704480e",
                  "08a7a773cfdcf80715d0385962c6bc7a077ed01e5281b3f614d3532dc18e503e", 35022),
}
WORKS = ["read", "changing_write", "mixed50", "tx2"]
CHECKS = 0
FILES = {}


def require(condition, message):
    global CHECKS
    CHECKS += 1
    if not condition:
        raise AssertionError(message)


def record(path):
    with path.open("rb") as stream:
        digest = hashlib.file_digest(stream, "sha256").hexdigest()
    item = {"bytes": path.stat().st_size, "sha256": digest}
    FILES[str(path.relative_to(HERE))] = item
    return item


def read_json(path):
    record(path)
    return json.loads(path.read_text())


def verify_file(path, digest, size=None):
    actual = record(path)
    require(actual["sha256"] == digest, f"digest mismatch: {path}")
    if size is not None:
        require(actual["bytes"] == size, f"size mismatch: {path}")


def close(actual, expected, name):
    require(math.isclose(actual, expected, rel_tol=1e-12, abs_tol=1e-12), name)


def verify_snapshots():
    manifests = {}
    for directory in [CONTROL, COUNT]:
        manifest = read_json(directory / "source-manifest.json")
        for name, (commit, digest, size) in SPECS.items():
            row = manifest["sources"][name]
            require((row["commit"], row["sha256"], row["bytes"]) ==
                    (commit, digest, size), f"fixed source identity: {directory.name}/{name}")
            verify_file(directory / "sources" / f"{name}.rs", digest, size)
        main = (directory / "src/main.rs").read_text()
        expected_baseline_definitions = 2 if directory == CONTROL else 1
        require(main.count('#[path = "../sources/baseline.rs"]') == expected_baseline_definitions,
                f"baseline snapshot inclusion: {directory}")
        require(main.count('#[path = "../sources/candidate.rs"]') == 1,
                f"candidate snapshot inclusion: {directory}")
        require('include_str!("../source-manifest.json")' in main,
                f"embedded manifest: {directory}")
        require(not (directory / "build.rs").exists(), f"unexpected build script: {directory}")
        cargo = (directory / "Cargo.toml").read_text()
        require('edition = "2024"' in cargo and 'rust-version = "1.100"' in cargo,
                f"Rust/edition identity: {directory}")
        manifests[directory.name] = manifest
    return manifests


def stats(values, favorable_below):
    return {"median": statistics.median(values), "min": min(values), "max": max(values),
            "favorable": sum(v < 1 if favorable_below else v > 1 for v in values),
            "adverse": sum(v > 1 if favorable_below else v < 1 for v in values),
            "equal": sum(v == 1 for v in values), "n": len(values), "values": values}


def audit_native(manifest):
    plan = read_json(RESULTS / "plan.json")
    build = read_json(CONTROL / "build-receipt.json")
    published = read_json(RESULTS / "summary.json")
    require(plan["source_manifest"] == manifest, "plan manifest identity")
    require(build["elf_sha256"] == plan["binary_sha256"] == published["binary_sha256"],
            "ELF digest agreement")
    require("rustc 1.100.0" in build["compiler"], "compiler version")
    verify_file(CONTROL / "target/release/transaction-clock-control", plan["binary_sha256"])
    for name, digest in build["inputs_sha256"].items():
        verify_file(CONTROL / name, digest)
    for name, digest in plan["inputs_sha256"].items():
        verify_file(CONTROL / name, digest)
        require(build["inputs_sha256"][name] == digest, "plan/build source agreement")
    scope = plan["fixed_scope"]
    expected_scope = {"threads": "1,4", "ops": 2097152, "warmup": 4096, "rounds": 1,
                      "processes": 5, "round_start": 0, "keys": 16384, "shards": 256,
                      "seed": 42, "workloads": ",".join(WORKS), "pin_cpus": "0,1,2,3"}
    for field, value in expected_scope.items():
        require(scope[field] == value, f"fixed scope: {field}")
    expected_order = [(i, t) for i in range(5) for t in ([1, 4] if i % 2 == 0 else [4, 1])]
    require([(r["process_index"], r["threads"]) for r in plan["commands"]] == expected_order,
            "fixed process order")
    require(len(list(RESULTS.glob("*.jsonl"))) == 10, "exact raw process-file count")
    processes, blocks, phase_rows = [], [], []
    previous_end = None
    for command in plan["commands"]:
        index, threads = command["process_index"], command["threads"]
        stem = f"pid-{index:02}-threads-{threads}"
        raw_path = RESULTS / f"{stem}.jsonl"
        record(raw_path)
        rows = [json.loads(line) for line in raw_path.read_text().splitlines()]
        environment = read_json(RESULTS / f"{stem}-environment.json")
        require(record(RESULTS / f"{stem}.stderr")["bytes"] == 0, f"empty stderr: {stem}")
        require(environment["returncode"] == 0, f"successful exit: {stem}")
        start, end = environment["before"]["time_ns"], environment["after"]["time_ns"]
        require(start < end and (previous_end is None or previous_end < start),
                f"sequential process intervals: {stem}")
        previous_end = end
        types = Counter(row["type"] for row in rows)
        require(types == {"metadata": 1, "worker_affinity": 1, "phase": 32, "complete": 1},
                f"record types/counts: {stem}")
        meta = next(r for r in rows if r["type"] == "metadata")
        pin = next(r for r in rows if r["type"] == "worker_affinity")
        done = next(r for r in rows if r["type"] == "complete")
        measured = [r for r in rows if r["type"] == "phase"]
        require(meta["source_manifest"] == manifest, f"ELF embedded manifest: {stem}")
        require(meta["actual_layout_equal"] is True and meta["retained_stores"] == 3,
                f"A/B/C actual initial-layout equality: {stem}")
        require(meta["threads"] == threads and meta["round_start"] == index and
                meta["rounds"] == 1 and meta["request_seed"] == 42 + index,
                f"process identity: {stem}")
        require(meta["ops_per_worker"] == scope["ops"] and
                meta["warmup_ops_per_worker"] == scope["warmup"] and
                meta["keys"] == scope["keys"] and meta["shards"] == scope["shards"],
                f"work counts: {stem}")
        require(meta["value"] == "native [u64;8], 64 bytes" and meta["per_op_timing"] is False,
                f"native value/no per-op timer: {stem}")
        require(meta["clock"] == "CLOCK_PROCESS_CPUTIME_ID", f"CPU clock: {stem}")
        cpus = list(range(threads))
        require(meta["requested_worker_cpus"] == pin["requested"] ==
                pin["observed_cpu_after_setup"] == cpus and pin["applied"] is True,
                f"worker pinning: {stem}")
        require(pin["exclusive_hardware"] is False, f"no physical-exclusivity assertion: {stem}")
        for when in ["before", "after"]:
            require(all(cpu in environment[when]["affinity"] for cpu in cpus),
                    f"worker CPUs in coordinator-allowed mask: {stem}/{when}")
        require(done == {"measured_phases": 32, "ok": True, "persistent_workers": threads,
                         "type": "complete", "warmup_phases": 32}, f"completion: {stem}")
        argv = command["argv"]
        flags = dict(zip(argv[1::2], argv[2::2]))
        require(Path(argv[0]).name == "transaction-clock-control", f"command executable: {stem}")
        require(flags == {"--threads": str(threads), "--ops": str(scope["ops"]),
                          "--warmup": str(scope["warmup"]), "--rounds": "1",
                          "--round-start": str(index), "--keys": str(scope["keys"]),
                          "--shards": str(scope["shards"]), "--seed": str(42 + index),
                          "--workloads": ",".join(WORKS),
                          "--pin-workers": ",".join(map(str, cpus))}, f"command flags: {stem}")
        expected_sequence = []
        pairs = [("A_vs_B", "B"), ("A_vs_C", "C")]
        if index % 2:
            pairs.reverse()
        work_order = WORKS[index % 4:] + WORKS[:index % 4]
        for work in work_order:
            for pair, other in pairs:
                order = ["A", other, other, "A"] if index % 2 == 0 else [other, "A", "A", other]
                expected_sequence.extend((work, pair, slot, engine) for slot, engine in enumerate(order))
        require([(r["workload"], r["pair"], r["slot"], r["engine"]) for r in measured] ==
                expected_sequence, f"whole phase order: {stem}")
        require([r["phase_id"] for r in measured] == list(range(1, 64, 2)), f"phase IDs: {stem}")
        for row in measured:
            require(row["measured"] is True and row["oracle_ok"] is True,
                    f"measured oracle: {stem}/{row['phase_id']}")
            require(row["threads"] == threads and row["block"] == index and
                    row["operations"] == threads * scope["ops"] and
                    row["full_state_keys_checked"] == scope["keys"], f"phase counts: {stem}")
            require(row["route_fingerprint_fnv64"] == meta["route_fingerprint_fnv64"] and
                    row["bucket_fingerprint_fnv64"] == meta["bucket_fingerprint_fnv64"],
                    f"reported layout fingerprint consistency: {stem}")
            require(len(row["worker_checksums"]) == threads, f"checksum role count: {stem}")
            require(row["process_cpu_ns"] >= 50_000_000 and row["wall_ns"] > 0,
                    f"at least 50 ms process CPU: {stem}")
            close(row["cpu_ns_per_op"], row["process_cpu_ns"] / row["operations"], "CPU/op arithmetic")
            close(row["throughput_ops_s"], row["operations"] * 1e9 / row["wall_ns"], "throughput arithmetic")
        for work in WORKS:
            same_work = [r for r in measured if r["workload"] == work]
            require(len({tuple(r["worker_checksums"]) for r in same_work}) == 1,
                    f"all aliases/repeats same operation-return checksum: {stem}/{work}")
            for pair, other in [("A_vs_B", "B"), ("A_vs_C", "C")]:
                group = [r for r in same_work if r["pair"] == pair]
                a = [r for r in group if r["engine"] == "A"]
                b = [r for r in group if r["engine"] == other]
                # Derive directly from integer timings. Each side has two equal-count phases.
                tp = math.sqrt(math.prod(r["wall_ns"] for r in a) /
                               math.prod(r["wall_ns"] for r in b))
                cpu = math.sqrt(math.prod(r["process_cpu_ns"] for r in b) /
                                math.prod(r["process_cpu_ns"] for r in a))
                item = {"process_index": index, "pid": meta["pid"], "threads": threads,
                        "workload": work, "pair": pair, "throughput_ratio": tp,
                        "cpu_per_op_ratio": cpu, "phase_ids": [r["phase_id"] for r in group],
                        "minimum_phase_cpu_ns": min(r["process_cpu_ns"] for r in group),
                        "minimum_phase_wall_ns": min(r["wall_ns"] for r in group)}
                existing = [r for r in published["blocks"] if r["process_index"] == index and
                            r["threads"] == threads and r["workload"] == work and r["pair"] == pair]
                require(len(existing) == 1, f"one independent published ratio: {stem}/{work}/{pair}")
                for field in ["throughput_ratio", "cpu_per_op_ratio"]:
                    close(item[field], existing[0][field], f"published {field}: {stem}/{work}/{pair}")
                for field in ["pid", "phase_ids", "minimum_phase_cpu_ns", "minimum_phase_wall_ns"]:
                    require(item[field] == existing[0][field], f"published {field}: {stem}/{work}/{pair}")
                blocks.append(item)
        phase_rows.extend(measured)
        processes.append({"process_index": index, "threads": threads, "pid": meta["pid"],
                          "request_seed": meta["request_seed"], "round_start": index,
                          "route_fingerprint_fnv64": meta["route_fingerprint_fnv64"],
                          "bucket_fingerprint_fnv64": meta["bucket_fingerprint_fnv64"],
                          "actual_initial_layout_equal": True, "affinity": pin,
                          "coordinator_affinity": environment["before"]["affinity"],
                          "start_time_ns": start, "end_time_ns": end,
                          "cgroup_cpu_stat_available": environment["before"]["cgroup_cpu_stat"]["available"],
                          "cgroup_cpu_max_available": environment["before"]["cgroup_cpu_max"]["available"],
                          "measured_phases": 32, "warmup_phases": 32,
                          "timed_api_operations": sum(r["operations"] for r in measured)})
    require(len({p["pid"] for p in processes}) == 10, "ten distinct recorded process IDs")
    require(len(phase_rows) == 320 and len(blocks) == len(published["blocks"]) == 80,
            "global phase/block counts")
    aggregated = []
    for threads in [1, 4]:
        for work in WORKS:
            for pair in ["A_vs_B", "A_vs_C"]:
                group = sorted((b for b in blocks if b["threads"] == threads and
                                b["workload"] == work and b["pair"] == pair), key=lambda b: b["process_index"])
                require([b["process_index"] for b in group] == list(range(5)), "five independent samples per cell")
                aggregated.append({"threads": threads, "workload": work, "pair": pair,
                                   "throughput_ratio": stats([b["throughput_ratio"] for b in group], False),
                                   "cpu_per_op_ratio": stats([b["cpu_per_op_ratio"] for b in group], True)})
    return {"candidate_commit": SPECS["candidate"][0], "elf_sha256": plan["binary_sha256"],
            "compiler": build["compiler"], "processes": processes, "blocks": blocks,
            "adverse_candidate_observations": [b for b in blocks if b["pair"] == "A_vs_B" and
                                               (b["throughput_ratio"] < 1 or b["cpu_per_op_ratio"] > 1)],
            "aggregated": aggregated, "process_count": 10, "measured_phase_count": 320,
            "warmup_phase_count": 320, "all_measured_oracles_ok": True,
            "all_phase_cpu_at_least_50ms": True,
            "minimum_phase_cpu_ns": min(r["process_cpu_ns"] for r in phase_rows),
            "minimum_phase_wall_ns": min(r["wall_ns"] for r in phase_rows),
            "timed_api_operations": sum(r["operations"] for r in phase_rows),
            "warmup_api_operations": sum(32 * p["threads"] * scope["warmup"] for p in processes),
            "full_state_keys_checked_after_measured_phases": sum(r["full_state_keys_checked"] for r in phase_rows),
            "unique_route_fingerprints": len({p["route_fingerprint_fnv64"] for p in processes}),
            "unique_bucket_fingerprints": len({p["bucket_fingerprint_fnv64"] for p in processes})}


def audit_call_counts(manifest):
    result = read_json(COUNT / "result.json")
    receipt = read_json(COUNT / "receipt.json")
    require(receipt["run_exit_code"] == 0 and "rustc 1.100.0" in receipt["rustc"], "count run/compiler")
    for name, identity in receipt["files"].items():
        verify_file(COUNT / name, identity["sha256"], identity["bytes"])
    require(result["manifest"] == manifest, "call-count embedded manifest")
    for name in ["src/main.rs", "interpose.c"]:
        verify_file(COUNT / name, manifest[name]["sha256"], manifest[name]["bytes"])
    require(result["status"] == "observed" and result["positive_control"] == 1 and
            result["performance_measured"] is False and result["all_matched"] is True,
            "working call counter and non-performance scope")
    require(result["fixed_api_calls_per_cell"] == 10000 and result["warmup_calls_per_cell"] == 128,
            "fixed count scope")
    cells = ["empty", "missing", "untimed", "ttl_two_keys"]
    require([(r["label"], r["cell"]) for r in result["results"]] ==
            [(label, cell) for label in ["baseline", "candidate"] for cell in cells], "exact eight count cells")
    for row in result["results"]:
        expected = 10000 if row["label"] == "baseline" or row["cell"] == "ttl_two_keys" else 0
        expected_checksum = {"empty": 0, "missing": 0, "untimed": 330000, "ttl_two_keys": 770000}[row["cell"]]
        require(row["api_calls"] == 10000 and
                row["monotonic_clock_calls"] == row["expected_clock_calls"] == expected,
                f"actual call count: {row['label']}/{row['cell']}")
        require(row["checksum"] == expected_checksum and row["callback_results_verified"] is True and
                row["matches_expectation"] is True, f"call result: {row['label']}/{row['cell']}")
    return {"status": result["status"], "positive_control": 1, "cells": result["results"],
            "api_calls_total": 80000, "warmup_calls_total": 1024,
            "counted_monotonic_calls_excluding_positive_control": 50000,
            "performance_measured": False,
            "elf_sha256": receipt["files"]["target/release/transaction-clock-count"]["sha256"],
            "interposer_sha256": receipt["files"]["target/libnazo_clock_count.so"]["sha256"]}


def format_stat(item):
    return f"{item['median']:.3f} [{item['min']:.3f}, {item['max']:.3f}]; {item['favorable']}/{item['n']}"


def report(data):
    native = data["native"]
    lines = ["# 352140a 事务时钟控制：独立数值复核", "",
             "结论：固定样本内无 TTL `tx2` 的 CPU/op 信号为 1/4 调用者各 5/5 有利；普通读写无一致收益。A/A 有较大波动，不能声称普通路径零退化，也不把 A/A 用作校正系数。此项仅绑定 `352140a` 的 native `[u64;8]` 控制，不包括此前 durable 编码 lazy、reader reservation 或后续 Vec/四引擎实验。", "",
             "## 身份与完整性", "",
             f"- baseline `{SPECS['baseline'][0]}`；candidate `{SPECS['candidate'][0]}`；A/C 为同一 baseline 文件的两个模块定义，B 为 candidate。",
             f"- baseline Store SHA-256 `{SPECS['baseline'][1]}`；candidate Store SHA-256 `{SPECS['candidate'][1]}`。",
             f"- native ELF SHA-256 `{native['elf_sha256']}`；Rust 1.100.0 / Edition 2024。源码、Cargo.lock、runner、prepare、内嵌 manifest 与 build/plan receipts 全部核对。",
             f"- 10 个不同 PID；每 1/4 调用者各 5 个独立进程；320 measured phase + 320 warmup phase；计时 API 操作 {native['timed_api_operations']:,}，warmup API 操作 {native['warmup_api_operations']:,}。每次 `tx2` 算一次 API 操作，写两个键。",
             f"- 320/320 measured oracle 为真；每个 phase 对 16,384 个键验证全部值，计时后共检查 {native['full_state_keys_checked_after_measured_phases']:,} 个键；同 PID/同 workload 的 8 个 phase 返回 checksum 一致。全部退出 0、stderr 为空；warmup 成功依据 source 验证流程与 complete 记录，原始 JSON 不另存成功 warmup 行。",
             f"- 320/320 phase 的 process CPU ≥50 ms；最短 {native['minimum_phase_cpu_ns']/1e6:.3f} ms。计时边界包括开始/结束 barrier；无每操作计时。原始 state 值未写入 JSON，本复核检查 oracle 代码和运行记录，未重放十亿级操作。",
             "- 同 PID 的 A/B/C 复用克隆的 RandomState，source 比较实际完整 shard/bucket/capacity 布局后才开始；每个 phase 的已记录 fingerprint 一致。10 个 PID 的 route/bucket fingerprint 各有 10 个不同值，跨 PID 不假装使用相同 hash seed。",
             "- worker 分别固定到 CPU `[0]` / `[0,1,2,3]`，10/10 记录 applied=true 且 setup 后所见 CPU 与请求一致；源码验证实际单 CPU affinity mask。协调线程允许 0–8。guest affinity 不等于独占物理 CPU；cgroup cpu.stat/cpu.max 在记录环境不可读，不能由缺失推断无节流。", "",
             "## 独立配对计算", "",
             "每进程/每 workload 用同一 ABBA 或 BAAB 四槽：两次测试 phase 几何均值 / 两次 A phase 几何均值。这里直接从整数 wall/process CPU 和相同操作数复算，再与原 runner 的 80 个 block 核对；没有导入 runner。下表为 5 个进程配对比值的 median [min, max]；末项是有利次数（吞吐 >1，CPU/op <1）。不混合 PID，不合并两对中的 A，不对 A/A 做除法校正。", "",
             "| 调用者 | workload | B/A 吞吐；有利 | B/A CPU/op；有利 | C/A 吞吐；有利 | C/A CPU/op；有利 |",
             "|---:|---|---|---|---|---|"]
    lookup = {(r["threads"], r["workload"], r["pair"]): r for r in native["aggregated"]}
    for threads in [1, 4]:
        for work in WORKS:
            b, c = (lookup[threads, work, pair] for pair in ["A_vs_B", "A_vs_C"])
            lines.append(f"| {threads} | {work} | {format_stat(b['throughput_ratio'])} | {format_stat(b['cpu_per_op_ratio'])} | {format_stat(c['throughput_ratio'])} | {format_stat(c['cpu_per_op_ratio'])} |")
    lines += ["", "### 必须保留的反向与边界", "",
              "- 单调用者 `read` 为吞吐/CPU 1/5 有利，`mixed50` 为 2/5；不能把 `tx2` 的结果泛化为普通操作普遍加速。",
              "- 四调用者 `tx2` 第 3 号进程吞吐比 0.974811，虽然该进程 CPU/op 比 0.943382；CPU 消耗与 wall 吞吐必须分别报告。",
              "- 四调用者 `changing_write` 第 0/2 号进程分别吞吐 0.717047/0.689161、CPU/op 1.274252/1.517958；四调用者 `read` 第 1 号进程吞吐 0.845837、CPU/op 1.322117。它们都保留在原始数据与本复核 JSON，不按噪声标签删除。",
              "- 同源码 C/A 亦出现单调用者 changing_write 吞吐最高 1.553049、四调用者 tx2 最高 1.734600；说明此次布局、时序和环境下的控制幅度很大，既不能拿它扣除候选退化，也不能借它证明所有候选差异都是噪声。",
              "- 5 个独立进程补足了此控制的预定重复数；它仍是固定 native 值、无 TTL、同 executable 中保留三份 Store 的机制控制。没有 RSS/PSS、角色尾延迟、持久化或官方对手测量；不替代完整引擎/等合同的晋级证据。", "",
              "## 实际时钟调用计数：另一个 executable", "",
              "`transaction-clock-count/result.json` 的 8 个 cell 全匹配。每 cell 10,000 次完整 transaction API；计数器开启前完成构造、装载和 128 次 warmup。阳性对照 `Instant::now()` 实际计数为 1，避免把失效 interposer 当作零调用。", "",
              "| cell | baseline CLOCK_MONOTONIC 调用 | candidate 调用 | 返回值 checksum |",
              "|---|---:|---:|---:|",
              "| 空声明 | 10,000 | 0 | 0 |",
              "| 两个缺失键 | 10,000 | 0 | 0 |",
              "| 两个无 TTL 驻留键 | 10,000 | 0 | 330,000 |",
              "| 两个远期 TTL 驻留键 | 10,000 | 10,000 | 770,000 |", "",
              "已逐条核对 api_calls、计数、expected、checksum、callback_verified 和 source manifest；ELF/interposer/源码/结果 SHA 与 receipt 一致。该诊断是单线程、无争用的动态库调用计数；`clock_gettime` 可经 vDSO，不能称作内核 syscall 次数，也不能用插桩程序执行时间估算性能收益。双 TTL 键证明本次执行每事务共同采样一次；不证明所有平台/所有近 deadline 调度行为相同。", "",
              f"计数 ELF `{data['call_counts']['elf_sha256']}`；interposer `{data['call_counts']['interposer_sha256']}`。", "",
              "## 无历史 commit 时从 snapshot 复现构建", "",
              "两套 `prepare.py` 当前都直接 `git show`，**没有自动 snapshot 回退**。它们只是重新提取源码的可选步骤：Cargo 的 `#[path]` 直接使用已经提交的完整 `sources/baseline.rs` / `sources/candidate.rs`，没有 build.rs 调用 git。历史对象缺失时应跳过 prepare；本复核提供只读 snapshot 校验路径，不修改已被 plan hash 绑定的输入。", "",
              "从 `research/42-cost-isolation`，已安装 Rust 1.100.0 与锁定依赖缓存的环境可执行（此复核没有执行构建）：", "",
              "```sh", "python independent_transaction_clock_review.py --verify-snapshots",
              "cd transaction-clock-control", "cargo +1.100.0 build --release --offline --locked", "```", "",
              "计数 executable 同理可在 `transaction-clock-count` 目录直接 Cargo build；interposer 仍需该目录 README 的 C 编译步骤。缺少依赖缓存时需补齐依赖，和历史 commit/二进制制品是否存在无关。", "",
              "## 复核产物", "",
              "- `independent_transaction_clock_review.py`：只读原始证据、独立计算，默认仅写本报告与 `TRANSACTION_CLOCK_REVIEW.json`；不启动引擎、编译器或 benchmark。",
              f"- `TRANSACTION_CLOCK_REVIEW.json`：{data['checks_passed']:,} 项断言通过，保留每进程的全部 80 个配对 block、16 个聚合 cell、affinity/计数及输入 SHA；未改动既有 `NUMERIC_REVIEW.*` 或任何 raw。",
              "- 复算入口：`python independent_transaction_clock_review.py`。此报告不提前归因或推断后续 Vec / 公平四引擎公开 API 结果。", ""]
    adverse_lines = ["以下列出全部候选反向进程号（每种调用者独立编号 0–4）；完整比值均在 JSON 的 `blocks` 与 `adverse_candidate_observations` 中。没有按结果排除任何 phase。", "",
                     "| 调用者 | workload | 吞吐反向进程号 | CPU/op 反向进程号 |",
                     "|---:|---|---|---|"]
    for threads in [1, 4]:
        for work in WORKS:
            group = sorted((b for b in native["blocks"] if b["threads"] == threads and
                            b["workload"] == work and b["pair"] == "A_vs_B"), key=lambda b: b["process_index"])
            tp = ", ".join(str(b["process_index"]) for b in group if b["throughput_ratio"] < 1) or "无"
            cpu = ", ".join(str(b["process_index"]) for b in group if b["cpu_per_op_ratio"] > 1) or "无"
            adverse_lines.append(f"| {threads} | {work} | {tp} | {cpu} |")
    adverse_lines.append("")
    insert_at = lines.index("## 实际时钟调用计数：另一个 executable")
    lines[insert_at:insert_at] = adverse_lines
    return "\n".join(lines)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--verify-snapshots", action="store_true", help="verify fixed source copies without git, ELF, build or timing")
    args = parser.parse_args()
    manifests = verify_snapshots()
    if args.verify_snapshots:
        print(json.dumps({"snapshot_verification": "passed", "checks_passed": CHECKS,
                          "historical_git_objects_required": False, "build_or_benchmark_executed": False,
                          "source_identities": manifests, "files": FILES}, indent=2))
        return
    native = audit_native(manifests[CONTROL.name])
    counts = audit_call_counts(manifests[COUNT.name])
    data = {"schema": 1, "kind": "independent read-only numeric audit", "checks_passed": CHECKS,
            "candidate": SPECS["candidate"][0], "native": native, "call_counts": counts,
            "files": FILES, "a_a_numerical_correction_applied": False,
            "benchmark_or_build_executed": False,
            "reproduction": {"prepare_auto_snapshot_fallback": False,
                             "direct_cargo_build_from_verified_snapshots": True,
                             "historical_git_objects_required_for_direct_build": False},
            "limitations": ["descriptive fixed native-value mechanism control, not adoption",
                            "no RSS/PSS, latency, persistence, TTL-timing or competitor claim",
                            "success flags/checksums audited; raw full-state payload not retained",
                            "guest affinity does not establish exclusive hardware or absent cgroup throttling"]}
    (HERE / "TRANSACTION_CLOCK_REVIEW.json").write_text(json.dumps(data, indent=2) + "\n")
    (HERE / "TRANSACTION_CLOCK_REVIEW.md").write_text(report(data))
    print(json.dumps({"checks_passed": CHECKS, "measured_phases": native["measured_phase_count"],
                      "processes": native["process_count"], "timed_api_operations": native["timed_api_operations"],
                      "minimum_phase_cpu_ms": native["minimum_phase_cpu_ns"] / 1e6,
                      "clock_count_cells": len(counts["cells"]), "benchmark_executed": False}))


if __name__ == "__main__":
    main()
