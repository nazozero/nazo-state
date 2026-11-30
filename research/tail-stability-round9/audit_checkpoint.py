#!/usr/bin/env python3
"""Independent CP receipt/source audit; no benchmark execution or row exclusion.

Run with taskset -c 8. The shared timing lock is held for the whole audit.
Floating point isclose is used only to check serialized derived arithmetic;
adoption directions use raw integer observations with no numerical tolerance.
"""
import csv
import fcntl
import gzip
import hashlib
import json
import math
import subprocess
from functools import lru_cache
from pathlib import Path

ROOT = Path(__file__).resolve().parent
REPO = ROOT.parent.parent
RESULTS = ROOT / "results"
F8 = "cb6b816923bd6f074599e7eda7afed3dea2df7d5"
SOURCE = "03d81b36cfb2a50a06f1203fb84f7b0faf3116e4"
LOCK = "/tmp/nazo-state-round5-timing.lock"
SCOPES = ("response", "read", "write")
QUANTILES = ("p95", "p99", "p999_observed")


def sha(data):
    return hashlib.sha256(data).hexdigest()


def equal(a, b):
    if isinstance(a, float) or isinstance(b, float):
        assert math.isclose(a, b, rel_tol=1e-12, abs_tol=1e-12), (a, b)
    else:
        assert a == b, (a, b)


def ledger(name):
    raw = RESULTS / (name + ".jsonl")
    data = raw.read_bytes() if raw.exists() else gzip.decompress(raw.with_suffix(".jsonl.gz").read_bytes())
    return [json.loads(line) for line in data.splitlines()], sha(data)


@lru_cache(None)
def git_bytes(commit, path):
    return subprocess.check_output(["git", "show", f"{commit}:{path}"], cwd=REPO)


def write_csv(path, rows):
    fields = list(dict.fromkeys(key for row in rows for key in row))
    with path.open("w", newline="") as stream:
        writer = csv.DictWriter(stream, fieldnames=fields)
        writer.writeheader()
        writer.writerows(rows)


def mix(v):
    mask = (1 << 64) - 1
    v = (v + 0x9e3779b97f4a7c15) & mask
    v = ((v ^ (v >> 30)) * 0xbf58476d1ce4e5b9) & mask
    v = ((v ^ (v >> 27)) * 0x94d049bb133111eb) & mask
    return v ^ (v >> 31)


@lru_cache(None)
def expected_counts(work, seed, rate, duration_ms, warmup_ms, workers, readers):
    first = rate * warmup_ms // 1000
    count = rate * duration_ms // 1000
    by_worker = [{"reads": 0, "writes": 0} for _ in range(workers)]
    for j in range(first, first + count):
        lane = j % workers
        write = lane >= readers if work == "split" else work == "mixed20" and mix(mix(j ^ seed) ^ 0xbb67ae8584caa73b) % 100 < 20
        by_worker[lane]["writes" if write else "reads"] += 1
    return by_worker


def check_hist(h, n):
    if not n:
        assert h is None
        return
    assert h["samples"] == n
    assert h["p999_enough_samples"] == (n >= 100000)
    assert h["p999_ns"] == (h["p999_observed_ns"] if n >= 100000 else None)
    q = [h[k + "_ns"] for k in ("p50", "p95", "p99", "p999_observed", "max")]
    assert q == sorted(q)


def check_metrics(v):
    assert v["reads"] + v["writes"] == v["offered"] == v["completed"]
    assert v["errors"] == 0 and v["first_error"] is None
    assert 0 <= v["completed_within_measurement_deadline"] <= v["completed"]
    for h in ("arrival_to_finish", "arrival_to_start", "start_to_finish"):
        check_hist(v[h], v["completed"])
        for scope in ("read", "write"):
            check_hist(v[scope + "_latency"][h], v[scope + "s"])


def hist(v, scope):
    return v["arrival_to_finish"] if scope == "response" else v[scope + "_latency"]["arrival_to_finish"]


def validate_record(plan, r, build, plan_sha):
    assert r["run_id"] == plan["run_id"] and r["plan_row"] == plan
    assert r["plan_sha256"] == plan_sha and r["status"] == "ok" and r["exit_code"] == 0
    assert r["source"]["repository_head"] == SOURCE
    assert r["source"]["runner_sha256"] == sha(git_bytes(SOURCE, "research/tail-stability-round9/run_campaign.py"))
    b = build["variants"][plan["variant"]]
    assert r["variant"] == plan["variant"] and r["binary"] == b["binary"]
    assert r["binary_sha256_before"] == r["binary_sha256_after"] == b["sha256"]
    assert r["coordination"]["lock_path"] == LOCK and r["coordination"]["held_for_complete_run"]
    m, v = r["measurement"], r["measurement"]["metrics"]
    c = m["config"]
    metadata = {"run_id", "variant", "repeat", "source_identity", "note"}
    for key, value in plan.items():
        if key not in metadata:
            assert c[{"readers": "reader_workers"}.get(key, key)] == value
    assert c["worker_cpus"] == [0, 1, 2, 3] and c["background_cpu"] == 4
    assert c["trace_cpu"] == c["spin_ns"] == c["hot_percent"] == c["maintenance_ms"] == 0
    assert c["trace_file"] is None and m["trace"] is None
    assert c["engine"] == "nazo-durable" and c["seed"] == 5573589319906701683
    assert c["reader_workers"] == plan.get("readers", 0)
    assert r["command"][0] == b["binary"] and len(r["command"]) % 2 == 1
    args = dict(zip(r["command"][1::2], r["command"][2::2]))
    for key, value in plan.items():
        if key not in metadata:
            assert args["--" + key.replace("_", "-")] == str(value)
    assert args["--worker-cpus"] == "0,1,2,3" and args["--background-cpu"] == "4"
    assert args["--durable-dir"] == c["durable_dir"]
    expected = c["rate"] * c["duration_ms"] // 1000
    assert m["expected_offered"] == m["api_calls"] == m["logical_keys_accessed"] == v["completed"] == expected
    assert m["expected_warmup_offered"] == c["rate"] * c["warmup_ms"] // 1000
    assert m["semantic_checks_pass"] and m["warmup_errors"] == m["final_payload_errors"] == 0
    check_metrics(v)
    expected_worker = expected_counts(c["work"], c["seed"], c["rate"], c["duration_ms"], c["warmup_ms"], c["workers"], c["reader_workers"])
    assert len(m["workers"]) == c["workers"] == 4
    for lane, w in enumerate(m["workers"]):
        assert w["worker"] == w["configured_cpu"] == lane
        for key, value in expected_worker[lane].items():
            assert w["metrics"][key] == value
        assert w["usage"] == m["worker_usage"][lane]
        assert w["first_measured_start_ns"] == m["worker_first_measured_start_ns"][lane]
        check_metrics(w["metrics"])
    assert len(m["windows"]) == math.ceil(c["duration_ms"] / 1000)
    for i, w in enumerate(m["windows"]):
        assert w["scheduled_window"] == i
        assert w["metrics"]["offered"] == c["rate"] * w["duration_ms"] // 1000
        check_metrics(w["metrics"])
    for key in ("offered", "completed", "reads", "writes", "errors", "completed_within_measurement_deadline", "late_starts"):
        assert v[key] == sum(w["metrics"][key] for w in m["windows"]) == sum(w["metrics"][key] for w in m["workers"])
    duration = c["duration_ms"] * 1_000_000
    period = c["checkpoint_ms"]
    expected_due = [(i * period - c["warmup_ms"]) * 1_000_000 for i in range(1, (c["duration_ms"] + c["warmup_ms"] - 1) // period + 1)] if period else []
    events = m["background_events"]
    assert [e["scheduled_ns"] for e in events] == expected_due
    for i, e in enumerate(events):
        assert e["kind"] == "checkpoint" and e["error"] is None
        assert e["scheduled_ns"] <= e["start_ns"] <= e["end_ns"]
        assert e["duration_ns"] == e["end_ns"] - e["start_ns"]
        assert not i or events[i - 1]["end_ns"] <= e["start_ns"]
    assert len(m["background_usage"]) == bool(period)
    if period:
        assert m["background_usage"][0]["scheduled_measurement_events"] == sum(e["scheduled_ns"] >= 0 for e in events)
    overhang = max((max(e["end_ns"], 0) for e in events if e["scheduled_ns"] < 0), default=0)
    assert m["cohort_worker_cpu_ns"] == sum(w["usage"]["cpu_ns"] for w in m["workers"])
    assert m["cohort_background_cpu_ns"] == sum(w["cpu_ns"] for w in m["background_usage"])
    assert m["cohort_native_cpu_ns"] == m["cohort_worker_cpu_ns"] + m["cohort_background_cpu_ns"]
    assert m["cohort_client_cpu_ns"] is None and m["server_cpu_ns"] is None
    for field, total in (("cohort_native_cpu_ns_per_completed", m["cohort_native_cpu_ns"]), ("process_cpu_ns_per_completed", m["process"]["cpu_ns"]), ("total_cpu_ns_per_completed", m["process"]["cpu_ns"])):
        equal(m[field], total / expected)
    equal(m["completed_ops_per_second_including_drain"], expected * 1e9 / (duration + m["request_drain_ns"]))
    equal(m["completed_ops_per_second_including_background_drain"], expected * 1e9 / (duration + m["all_work_drain_ns"]))
    equal(m["completed_before_deadline_per_second"], v["completed_within_measurement_deadline"] * 1000 / c["duration_ms"])
    assert m["all_work_drain_ns"] >= m["request_drain_ns"]
    assert duration + m["all_work_drain_ns"] >= max((e["end_ns"] for e in events), default=0)
    assert m["warmup_backlog_ns"] == max(w["warmup_backlog_ns"] for w in m["workers"])
    brackets = m["cpu_sample_brackets"]
    for name in ("process_before", "process_after", "server_before", "server_after"):
        s = brackets[name]
        assert s["end_ns"] - s["start_ns"] == s["duration_ns"] >= 0
    assert brackets["process_before"]["end_ns"] <= brackets["server_before"]["start_ns"]
    assert brackets["process_after"]["end_ns"] <= brackets["server_after"]["start_ns"]
    assert brackets["process_after"]["start_ns"] >= duration + m["all_work_drain_ns"]
    assert m["cpu_snapshot_late_ns"] == max(0, brackets["process_before"]["start_ns"])
    qualified = m["warmup_backlog_ns"] == 0 and m["cpu_snapshot_late_ns"] <= 1_000_000
    assert m["cpu_accounting_qualified"] == qualified
    measured_cp = [e["duration_ns"] for e in events if e["scheduled_ns"] >= 0]
    row = {"run_id": r["run_id"], "work": c["work"], "checkpoint_ms": period, "variant": r["variant"], "repeat": plan["repeat"], "calls": expected, "reads": v["reads"], "writes": v["writes"], "errors": 0, "duration_ns": duration, "cpu_qualified": qualified, "strict_cpu_window_qualified": qualified and overhang == 0, "warmup_backlog_ns": m["warmup_backlog_ns"], "background_warmup_overhang_ns": overhang, "cpu_snapshot_late_ns": m["cpu_snapshot_late_ns"], "native_cohort_cpu_ns": m["cohort_native_cpu_ns"], "native_cohort_cpu_us_per_op": m["cohort_native_cpu_ns"] / expected / 1000, "total_cpu_us_per_op": m["process"]["cpu_ns"] / expected / 1000, "cohort_background_cpu_us_per_op": m["cohort_background_cpu_ns"] / expected / 1000, "all_work_drain_ns": m["all_work_drain_ns"], "request_drain_ns": m["request_drain_ns"], "all_work_throughput": m["completed_ops_per_second_including_background_drain"], "deadline_fraction": v["completed_within_measurement_deadline"] / expected, "checkpoint_events": len(measured_cp), "checkpoint_mean_ms": sum(measured_cp) / len(measured_cp) / 1e6 if measured_cp else None, "checkpoint_max_ms": max(measured_cp) / 1e6 if measured_cp else None}
    for scope in SCOPES:
        h = hist(v, scope)
        row[scope + "_samples"] = h["samples"] if h else 0
        row[scope + "_p999_qualified"] = bool(h and h["p999_enough_samples"])
        for q in QUANTILES:
            row[f"{scope}_{q}_ns"] = h[q + "_ns"] if h else None
            row[f"{scope}_{q}_ms"] = h[q + "_ns"] / 1e6 if h else None
    return row


def ratios(a, b):
    fields = [f"{scope}_{q}_ms" for scope in SCOPES for q in QUANTILES]
    fields += ["native_cohort_cpu_us_per_op", "total_cpu_us_per_op", "all_work_throughput", "deadline_fraction", "checkpoint_mean_ms"]
    out = {field + "_ratio": b[field] / a[field] if a[field] not in (None, 0) and b[field] is not None else None for field in fields}
    out.update(both_cpu_qualified=a["cpu_qualified"] and b["cpu_qualified"], both_strict_cpu_window_qualified=a["strict_cpu_window_qualified"] and b["strict_cpu_window_qualified"], both_response_p999_qualified=a["response_p999_qualified"] and b["response_p999_qualified"])
    return out


def direction(a, b):
    failures = []
    for scope in SCOPES:
        if not a[scope + "_samples"]:
            continue
        for q in QUANTILES:
            if q == "p999_observed" and not (a[scope + "_p999_qualified"] and b[scope + "_p999_qualified"]):
                continue
            if b[f"{scope}_{q}_ns"] > a[f"{scope}_{q}_ns"]:
                failures.append(f"{scope}_{q}_increased")
    if b["native_cohort_cpu_ns"] > a["native_cohort_cpu_ns"]:
        failures.append("native_cohort_cpu_increased_observation")
    if b["all_work_drain_ns"] > a["all_work_drain_ns"]:
        failures.append("all_work_throughput_decreased_observation")
    if b["deadline_fraction"] < a["deadline_fraction"]:
        failures.append("deadline_fraction_decreased_observation")
    return failures


def compare_export(path, generated, key):
    saved = list(csv.DictReader(path.open()))
    assert len(saved) == len(generated)
    lookup = {key(row): row for row in generated}
    for old in saved:
        new = lookup[key(old)]
        for k, value in new.items():
            if k not in old or not (k.endswith("_ratio") or k.startswith("both_")):
                continue
            if value is None:
                assert old[k] == ""
            elif isinstance(value, bool):
                assert old[k] == str(value)
            else:
                equal(float(old[k]), value)


def main():
    with open(LOCK, "a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        print("checkpoint independent audit lock acquired", flush=True)
        audit()
    print("checkpoint independent audit lock released", flush=True)


def audit():
    plan_bytes = (RESULTS / "checkpoint-plan.json").read_bytes()
    plan = json.loads(plan_bytes)
    records, raw_sha = ledger("checkpoint")
    build_bytes = (RESULTS / "build/receipt.json").read_bytes()
    build = json.loads(build_bytes)
    assert len(plan) == len(records) == 30
    assert len({r["run_id"] for r in records}) == len({p["run_id"] for p in plan}) == 30
    assert [r["run_id"] for r in records] == [p["run_id"] for p in plan]
    source_checks = []
    for variant, b in build["variants"].items():
        binary = Path(b["binary"])
        binary_verified = binary.exists()
        if binary_verified:
            assert sha(binary.read_bytes()) == b["sha256"] and binary.stat().st_size == b["bytes"]
        for path, expected in b["inputs"].items():
            commit = SOURCE if variant == "candidate" or path.startswith("research/tail-stability-round9/") else F8
            actual = sha(git_bytes(commit, path))
            assert actual == expected, (variant, path, commit, actual, expected)
            source_checks.append({"variant": variant, "path": path, "source_commit": commit, "sha256": actual})
        source_checks.append({"variant": variant, "ELF_sha256": b["sha256"], "scratch_ELF_rehashed": binary_verified})
    changed = [p for p, h in build["variants"]["parent"]["inputs"].items() if h != build["variants"]["candidate"]["inputs"][p]]
    assert changed == ["src/commit.rs", "src/durable.rs"]
    for command in build["commands"]:
        assert command["exit"] == 0
        assert sha((RESULTS / "build" / (command["label"] + ".log")).read_bytes()) == command["log_sha256"]
    rows = [validate_record(p, r, build, sha(plan_bytes)) for p, r in zip(plan, records)]
    by_key = {(r["work"], r["checkpoint_ms"], r["variant"], r["repeat"]): r for r in rows}
    pairs = []
    for work, period in (("read", 0), ("read", 100), ("mixed20", 0), ("mixed20", 100), ("split", 100)):
        for repeat in range(3):
            a, b = (by_key[work, period, variant, repeat] for variant in ("parent", "candidate"))
            assert a["reads"] == b["reads"] and a["writes"] == b["writes"]
            pairs.append({"work": work, "checkpoint_ms": period, "repeat": repeat, "parent": a["run_id"], "candidate": b["run_id"], **ratios(a, b), "strict_directional_adverse_observations": ";".join(direction(a, b)), "eligible_for_CPU_neutral_claim": False, "adopt": False})
    no_cp = []
    for work in ("read", "mixed20"):
        for variant in ("parent", "candidate"):
            for repeat in range(3):
                a, b = (by_key[work, period, variant, repeat] for period in (0, 100))
                no_cp.append({"work": work, "variant": variant, "repeat": repeat, "checkpoint_ms": 100, "without_checkpoint": a["run_id"], "with_checkpoint": b["run_id"], "ratio_direction": "with_checkpoint / without_checkpoint", **ratios(a, b)})
    compare_export(RESULTS / "checkpoint-pairs.csv", pairs, lambda r: r["parent"])
    compare_export(RESULTS / "checkpoint-no-cp-pairs.csv", no_cp, lambda r: r["without_checkpoint"])
    published = {r["run_id"]: r for r in csv.DictReader((RESULTS / "summary.csv").open())}
    for row in rows:
        old = published[row["run_id"]]
        for key in ("native_cohort_cpu_us_per_op", "total_cpu_us_per_op", "all_work_throughput", "deadline_fraction", "checkpoint_mean_ms"):
            assert old[key] == "" if row[key] is None else math.isclose(float(old[key]), row[key], rel_tol=1e-12)
        for scope in SCOPES:
            for q in QUANTILES:
                key = f"{scope}_{q}_ms"
                assert old.get(key, "") == "" if row[key] is None else float(old[key]) == row[key]
    assert all(not r["cpu_qualified"] and not r["strict_cpu_window_qualified"] for r in rows)
    assert all(r["background_warmup_overhang_ns"] == 0 for r in rows)
    global_cpu, global_strict, global_calls, global_logical = 0, 0, 0, 0
    for phase in ("durability", "memory", "transactions", "trace", "trace-control", "checkpoint"):
        phase_rows, _ = ledger(phase)
        for r in phase_rows:
            m = r["measurement"]
            qualified = m["warmup_backlog_ns"] == 0 and m["cpu_snapshot_late_ns"] <= 1000000
            assert qualified == m["cpu_accounting_qualified"]
            overhang = any(e["scheduled_ns"] < 0 and e["end_ns"] > 0 for e in m["background_events"])
            global_cpu += qualified
            global_strict += qualified and not overhang
            global_calls += m["api_calls"]
            global_logical += m["logical_keys_accessed"]
    assert (global_cpu, global_strict, global_calls, global_logical) == (23, 23, 13860000, 14040156)
    out = RESULTS / "checkpoint-independent-review"
    out.mkdir(exist_ok=True)
    write_csv(out / "runs.csv", rows)
    write_csv(out / "parent-candidate-pairs.csv", pairs)
    write_csv(out / "checkpoint-no-cp-pairs.csv", no_cp)
    audit = {"schema": "u9-independent-checkpoint-audit-v1", "source_commit": SOURCE, "parent_core_commit": F8, "audit_script_sha256": sha(Path(__file__).read_bytes()), "checkpoint_plan_sha256": sha(plan_bytes), "checkpoint_raw_jsonl_sha256": raw_sha, "build_receipt_sha256": sha(build_bytes), "planned_recorded_validated": 30, "row_omissions": 0, "measurement_calls": sum(r["calls"] for r in rows), "parent_candidate_pairs": len(pairs), "checkpoint_no_cp_pairs": len(no_cp), "aggregate_p999_qualified_runs": sum(r["response_p999_qualified"] for r in rows), "read_p999_qualified_runs": sum(r["read_p999_qualified"] for r in rows), "write_p999_qualified_runs": sum(r["write_p999_qualified"] for r in rows), "cpu_qualified_runs": sum(r["cpu_qualified"] for r in rows), "strict_cpu_window_qualified_runs": sum(r["strict_cpu_window_qualified"] for r in rows), "global_84_cpu_qualified": global_cpu, "global_84_strict_cpu_qualified": global_strict, "global_84_calls": global_calls, "global_84_logical_keys": global_logical, "warmup_backlog_ns_range": [min(r["warmup_backlog_ns"] for r in rows), max(r["warmup_backlog_ns"] for r in rows)], "snapshot_late_ns_range": [min(r["cpu_snapshot_late_ns"] for r in rows), max(r["cpu_snapshot_late_ns"] for r in rows)], "background_warmup_overhang_runs": 0, "production_files_changed": changed, "source_checks": source_checks, "published_summary_and_27_pairs_recomputed": True, "adoption": {"decision": "do not adopt", "numerical_tolerance": None, "reasons": ["Mixed20 CP r2 aggregate/read/write P99 regresses, as do qualified aggregate/read P99.9", "Split CP r0 aggregate/write tails regress severely despite improving read tails", "Read CP r0 qualified aggregate/read P99.9 regresses", "Observed native cohort CPU is not non-increasing in all repeats; no CP row passes process CPU window qualification", "All-work completion throughput is retained without tolerance and does not improve or stay equal in all repeats", "No-CP pairs also vary widely, so temporal/ELF effects cannot be separated into patch-only causality"]}, "limits": ["Receipt arithmetic, identities, deterministic workload counts and recorded schedules verified; no per-operation raw CP timestamps are retained", "HDR quantiles checked for counts/qualification/order and against receipts, not independently recomputed from absent raw histograms", ">=100000 sample rule is the preregistered reporting threshold, not a confidence interval", "Process CPU window overlaps unfinished warmup in every CP run; native calling-thread cohort excludes warmup calling intervals but group commit can cross cohorts", "Shared flock serializes owned experiments only; no proof of physical host exclusivity", "Single CP background thread; concurrent-CP amplification not dynamically exercised", "split has no no-checkpoint control; no split CP-increment estimate"]}
    (out / "audit.json").write_text(json.dumps(audit, indent=2) + "\n")
    report(rows, pairs, no_cp, audit)
    print(json.dumps({key: audit[key] for key in ("planned_recorded_validated", "measurement_calls", "parent_candidate_pairs", "checkpoint_no_cp_pairs", "cpu_qualified_runs", "aggregate_p999_qualified_runs", "read_p999_qualified_runs", "write_p999_qualified_runs", "global_84_cpu_qualified")}))


def table(headers, rows):
    return "\n".join(["| " + " | ".join(headers) + " |", "| " + " | ".join("---" for _ in headers) + " |", *("| " + " | ".join(map(str, row)) + " |" for row in rows)])


def report(rows, pairs, no_cp, audit):
    by_id = {r["run_id"]: r for r in rows}
    def fmt(x, digits=4):
        return "—" if x is None else f"{x:.{digits}f}"
    def q3(row, scope):
        return "/".join(fmt(row[f"{scope}_{q}_ms_ratio"]) for q in QUANTILES)
    lines = ["# U9 checkpoint：独立结果及采用审查", "", "结论：**不采用、不合入**。最小 CP handoff 候选缩短了代码中的全分片锁覆盖范围，read+CP 的 P95/P99 三轮下降，但它没有在全部重复实验中满足尾延迟、CPU、完整排空吞吐同时不退化的要求。此结论不引入新的数值容差，也不删除反向轮次。", "", "## 1. 输入、计数和源代码身份", "", f"从预注册 30 行计划逐行核验原始 receipt；30/30 成功，{audit['measurement_calls']:,} 个测量期 API 调用、相同数量逻辑键访问，warmup/测量/最终 payload/background event 错误均为零。15 个 candidate/parent 配对及 12 个 with-CP/no-CP 配对全部重建，并与主汇总逐字段一致。split 没有 no-CP 对照。", "", f"冻结运行 source 为 `{SOURCE}`；parent 的核心来自 F8 `{F8}`。build receipt 的 24 项源输入 hash、两份 ELF 的运行前/后 hash、当前 ELF hash、编译/测试日志 hash、plan hash、runner hash 全部一致；生产文件仅 `src/commit.rs`、`src/durable.rs` 不同。相同 frozen harness，关闭 trace、spin、hot 控制，worker CPU 0–3 / background CPU 4。互斥锁只能证明本项目拥有的运行互斥，不能证明物理主机独占。", "", "每行按冻结随机数及全局 job 序号重新生成 read/write 数，逐 worker 和逐秒窗口与总计核对；每个预定 CP（含 warmup）均保留并核对开始/结束/时长/错误。正常请求和 background 全部排空后才算 complete-drain throughput。分位值来自 receipt 的 HDR 3 位有效数字分布；未保留的 CP 原始每请求时间戳不能倒推出，因此本审查不声称重新生成了原始直方图。", "", "## 2. CPU 资格与样本资格", "", f"**30/30 CP 行的原始 process CPU 窗口均不合格，严格窗口也均不合格。全矩阵是 23/84 合格，而非 84/84。** 所有 CP 行都有 warmup 请求跨入测量期：backlog {audit['warmup_backlog_ns_range'][0]/1e6:.6f}–{audit['warmup_backlog_ns_range'][1]/1e6:.6f} ms。process 起始快照延迟 {audit['snapshot_late_ns_range'][0]/1e6:.6f}–{audit['snapshot_late_ns_range'][1]/1e6:.6f} ms，全部在既定 1 ms 条件内；本次不合格原因是请求 warmup 跨界，不是快照迟到。background warmup overhang 为零，不会修复前者。", "", "主表 CPU 使用调用线程 cohort：worker 在首个测量 job 的 wait_until 返回后、API 调用前采样，CP 在首个测量期预定 event 的 wait_until 返回后采样，累计到各线程结束；包含随后 pacing、记录和 background 调用，排除首次采样前的 job 准备/等待、warmup 调用区间及 controller。它改善了区间归属，但一次 group commit 可能为不同 cohort 的请求共同工作，因此不是逐请求精确 CPU，也不能据此给 process 窗口补发合格资格。process/total CPU 与 cohort 原值都完整保留。", "", "所有 30 行 aggregate 样本至少 120,000，P99.9 满足既定 ≥100,000 条门槛。read / mixed20 的 read 子组满足，共 24 行；split read 只有 90,000，不满足。任何 write 子组均不满足（约 30,000，read 场景为零）：其 P99.9 只作 observed 描述。P95/P99 全部保留，门槛并非置信区间或统计显著性保证。", "", "## 3. 三轮逐行 parent → candidate", "", "单位为 ms；CPU 单位 μs/API call。分位均为 arrival→finish。每一行保留，包括候选变差或尾部极端的行。完整 P95/P99/P99.9、read/write 子组、CPU 两种口径和所有排空字段见机器 CSV。", ""]
    data = []
    for p in pairs:
        a, b = by_id[p["parent"]], by_id[p["candidate"]]
        data.append([f"{p['work']} / {p['checkpoint_ms']}", p["repeat"], f"{fmt(a['response_p99_ms'],6)} → {fmt(b['response_p99_ms'],6)}", f"{fmt(a['response_p999_observed_ms'],6)} → {fmt(b['response_p999_observed_ms'],6)}", f"{fmt(a['native_cohort_cpu_us_per_op'])} → {fmt(b['native_cohort_cpu_us_per_op'])}", fmt(p["all_work_throughput_ratio"],8)])
    lines += [table(["work / CP ms", "r", "P99 parent → candidate", "P99.9 parent → candidate", "cohort CPU parent → candidate", "完整排空吞吐 C/P"], data), "", "## 4. 全部方向和 read/write 子组", "", "以下比值全部是 candidate / parent。分位/CPU 大于 1 表示观察值增加，吞吐小于 1 表示观察值下降；没有误差容忍带。write P99.9 与 split read P99.9 均不具报告资格，只保留描述，不用它们替代已合格指标。", "", table(["work / CP ms", "r", "总 P95/P99/P99.9", "read P95/P99/P99.9", "write P95/P99/P99.9", "cohort CPU"], [[f"{p['work']} / {p['checkpoint_ms']}", p["repeat"], q3(p,"response"), q3(p,"read"), q3(p,"write"), fmt(p["native_cohort_cpu_us_per_op_ratio"])] for p in pairs]), "", "read+CP 的 P95/P99 三轮均改善，但 r0 的合格 P99.9 从 11.263999 上升至 13.680639 ms；r1/r2 cohort CPU 观察值增加。mixed20+CP 的 r0/r1 大幅改善，r2 aggregate P99 9.289727→10.502143 ms、P99.9 24.461311→31.752191 ms，read/write P99 也增加。split+CP 三轮 read P99 都下降，但 r0 aggregate P99 13.049855→358.088703 ms、P99.9 52.920319→376.176639 ms，write P99 比值 11.9685。不能以读改善覆盖写入与总尾恶化。", "", "CP=0 下候选没有执行新增 checkpoint 路径，但 mixed20 r0 P99 仍达 parent 的 11.7856 倍。这既是必须保留的反例，也说明时间 cohort、ELF 布局和共享环境等未隔离因素尚在；不能把全部 paired 差异归因于 handoff，也不能把所有恶化简单判为噪声后删去。", "", "## 5. 同 variant 的 CP/no-CP 对照", "", "以下为 with checkpoint / without checkpoint；每行同 workload、variant、repeat，其余配置一致。它是时间上分开运行的对照，而非同一随机环境的因果反事实；不作边际分位相减或 CPU floor 相减。", "", table(["work", "variant", "r", "总 P95/P99/P99.9", "read P99", "write P99", "cohort CPU", "完整排空吞吐"], [[p["work"], p["variant"], p["repeat"], q3(p,"response"), fmt(p["read_p99_ms_ratio"]), fmt(p["write_p99_ms_ratio"]), fmt(p["native_cohort_cpu_us_per_op_ratio"]), fmt(p["all_work_throughput_ratio"],8)] for p in no_cp]), "", "## 6. 可交付边界", "", "候选只在 checkpoint 已编码为 owned bytes、已取得 journal ownership 并安装 unwind 清理之后释放 shard guards。代码审查支持其减少 CP 文件 I/O 期间不必要的 shard 占有；尚未消除全分片编码、writer 的持久化顺序等待，也未测量并发 CP 重获全分片锁的放大路径。零错误和已有正确性测试不是线性化或物理断电等价性证明。", "", "现有三轮不足以证明 CPU 不增加或完整排空吞吐不降低，而且已有合格 P99/P99.9 的方向性反例。严格采用结论为 **不采用**；保留最小候选供 F 审查，不把它宣传成 mixed20 旧 0.372–44.204 ms 波动的解决方案。旧 memory mixed20 并不执行 checkpoint，该问题的直接动态路径排除与 CP 候选的价值分开记录。", "", "机器审计与重算入口：", "", "- [audit_checkpoint.py](audit_checkpoint.py)：只读 receipt / git 冻结源及已留日志，持共享锁运行；支持 `.jsonl.gz` 发布包。", "- [audit.json](results/checkpoint-independent-review/audit.json)：源身份、计数、资格、审查边界及采用结论。", "- [runs.csv](results/checkpoint-independent-review/runs.csv)：30 行全部原始指标和样本资格。", "- [parent-candidate-pairs.csv](results/checkpoint-independent-review/parent-candidate-pairs.csv)：15 对全部 P95/P99/P99.9 及反向项。", "- [checkpoint-no-cp-pairs.csv](results/checkpoint-independent-review/checkpoint-no-cp-pairs.csv)：12 对 CP/no-CP。", "", "重算命令：`taskset -c 8 python3 research/tail-stability-round9/audit_checkpoint.py`。若当前 scratch ELF 已不存在，脚本仍核对 frozen source 与运行期 before/after/build hashes，并在机器审计明确标记本地 ELF 未重哈希；不伪造再现了二进制重建。", ""]
    (ROOT / "CHECKPOINT_RESULTS.md").write_text("\n".join(lines))


if __name__ == "__main__":
    main()
