#!/usr/bin/env python3
"""Recompute every U9 row and paired checkpoint ratios, including adverse runs."""
import csv
import gzip
import hashlib
import json
import math
from pathlib import Path

ROOT = Path(__file__).resolve().parent / "results"
PANELS = ("durability", "memory", "transactions", "trace", "trace-control", "checkpoint")
PLAN_METADATA = {"run_id", "repeat", "variant", "note", "source_identity"}
PAIR_METRICS = ("response_p95_ms", "response_p99_ms", "response_p999_observed_ms",
                "read_p99_ms", "write_p99_ms", "native_cohort_cpu_us_per_op",
                "total_cpu_us_per_op", "all_work_throughput", "deadline_fraction",
                "checkpoint_mean_ms")


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def write_csv(path, rows):
    keys = list(dict.fromkeys(k for row in rows for k in row))
    with path.open("w", newline="") as out:
        writer = csv.DictWriter(out, fieldnames=keys)
        writer.writeheader()
        writer.writerows(rows)


def validate_identity_and_config(plan, record, build):
    variant = plan.get("variant", "parent")
    binary = build["variants"][variant]
    assert record["variant"] == variant
    assert record["binary"] == binary["binary"]
    assert record["binary_sha256_before"] == record["binary_sha256_after"] == binary["sha256"]
    m, c = record["measurement"], record["measurement"]["config"]
    for key, expected in plan.items():
        if key in PLAN_METADATA:
            continue
        if key == "durable":
            actual = (record["server"]["config_get"]["appendonly"] == "yes"
                      if c["engine"] in ("redis", "valkey")
                      else c["engine"] in ("nazo-durable", "kevy-durable"))
        elif key == "server_io_threads":
            actual = int(record["server"]["config_get"]["io-threads"])
        elif key == "trace_file" and expected == "auto":
            assert c["trace_file"] and Path(c["trace_file"]).name == plan["run_id"] + ".csv"
            continue
        else:
            actual = c[{"readers": "reader_workers"}.get(key, key)]
            if key == "worker_cpus" and isinstance(expected, str):
                expected = [int(cpu) for cpu in expected.split(",")]
        assert actual == expected, (plan["run_id"], key, actual, expected)
    for key in ("checkpoint_ms", "maintenance_ms", "spin_ns", "trace_cpu", "hot_percent"):
        assert c[key] == plan.get(key, 0), (plan["run_id"], key)
    assert c["reader_workers"] == plan.get("readers", 0)
    if "worker_cpus" not in plan:
        assert c["worker_cpus"] == list(range(plan["workers"]))
    assert c["background_cpu"] == plan.get("background_cpu", 4)
    traced = plan.get("trace_file") is not None
    assert (m.get("trace") is not None) == traced == (c["trace_file"] is not None)
    if traced:
        trace = m["trace"]
        assert trace["path"] == c["trace_file"]
        assert trace["cpu_probe_enabled"] == bool(c["trace_cpu"])
        assert trace["performance_eligible"] is False and trace["truncated"] is False
        assert trace["records"] == plan["rate"] * (plan["duration_ms"] + plan["warmup_ms"]) // 1000


def paired_ratios(reference, candidate):
    ratios = {}
    for metric in PAIR_METRICS:
        a, b = reference.get(metric), candidate.get(metric)
        ratios[metric + "_ratio"] = b/a if a not in (None, 0) and b is not None else None
    ratios["both_cpu_qualified"] = reference["cpu_qualified"] and candidate["cpu_qualified"]
    ratios["both_strict_cpu_window_qualified"] = (reference["strict_cpu_window_qualified"]
                                                 and candidate["strict_cpu_window_qualified"])
    ratios["both_response_p999_qualified"] = (reference["response_p999_qualified"]
                                             and candidate["response_p999_qualified"])
    return ratios


def flatten(panel, plan, record, build):
    row = {"panel": panel, "run_id": plan["run_id"], "status": "missing" if record is None else record["status"]}
    for key in ("engine", "variant", "work", "repeat", "rate", "duration_ms", "keys", "value_bytes", "checkpoint_ms", "hot_percent", "trace_cpu"):
        row[key] = plan.get(key, "parent" if key == "variant" else 0)
    if record is None or record["status"] != "ok":
        row["error"] = record.get("error") if record else None
        return row
    validate_identity_and_config(plan, record, build)
    m = record["measurement"]
    v = m["metrics"]
    assert m["semantic_checks_pass"] and v["errors"] == m["warmup_errors"] == m["final_payload_errors"] == 0
    assert v["offered"] == v["completed"] == m["expected_offered"] == plan["rate"] * plan["duration_ms"] // 1000
    assert record["coordination"]["held_for_complete_run"]
    background_overhang = max((max(0, e["end_ns"]) for e in m["background_events"]
                               if e["scheduled_ns"] < 0), default=0)
    row.update(offered=v["offered"], completed=v["completed"], errors=v["errors"],
               reads=v["reads"], writes=v["writes"], logical_keys=m["logical_keys_accessed"],
               throughput=m["completed_ops_per_second_including_drain"],
               all_work_throughput=m["completed_ops_per_second_including_background_drain"],
               completed_before_deadline=v["completed_within_measurement_deadline"],
               deadline_fraction=v["completed_within_measurement_deadline"]/v["offered"],
               request_drain_ms=m["request_drain_ns"]/1e6, all_work_drain_ms=m["all_work_drain_ns"]/1e6,
               warmup_backlog_ms=m["warmup_backlog_ns"]/1e6,
               cpu_qualified=m["cpu_accounting_qualified"],
               background_warmup_overhang_ns=background_overhang,
               background_warmup_overhang_ms=background_overhang/1e6,
               strict_cpu_window_qualified=m["cpu_accounting_qualified"] and background_overhang == 0,
               snapshot_late_ms=m["cpu_snapshot_late_ns"]/1e6,
               process_cpu_us_per_op=m["process_cpu_ns_per_completed"]/1e3,
               total_cpu_us_per_op=(m["total_cpu_ns_per_completed"]/1e3 if m["total_cpu_ns_per_completed"] is not None else None),
               native_cohort_cpu_us_per_op=(m["cohort_native_cpu_ns_per_completed"]/1e3 if m["cohort_native_cpu_ns_per_completed"] is not None else None),
               background_cpu_us_per_op=m["cohort_background_cpu_ns"]/v["completed"]/1e3,
               voluntary_switches=m["process"]["voluntary_context_switches"],
               involuntary_switches=m["process"]["involuntary_context_switches"],
               minor_faults=m["process"]["minor_faults"], major_faults=m["process"]["major_faults"],
               rss_kib=m["memory_after"]["rss_kib"], pss_kib=m["memory_after"]["pss_kib"],
               server_rss_kib=(m["server_memory_after"] or {}).get("rss_kib"),
               server_pss_kib=(m["server_memory_after"] or {}).get("pss_kib"),
               performance_eligible=m.get("trace") is None)
    for name, h in (("response", v["arrival_to_finish"]), ("queue", v["arrival_to_start"]),
                    ("service", v["start_to_finish"]),
                    ("read", v["read_latency"]["arrival_to_finish"]),
                    ("write", v["write_latency"]["arrival_to_finish"])):
        if h:
            for q in ("p50", "p95", "p99", "p999_observed", "max", "mean"):
                row[f"{name}_{q}_ms"] = h[q+"_ns"] / 1e6
            row[f"{name}_p999_qualified"] = h["p999_enough_samples"]
    measured_cp = sorted(e["duration_ns"] for e in m["background_events"]
                         if e["kind"] == "checkpoint" and e["scheduled_ns"] >= 0)
    row["checkpoint_events"] = len(measured_cp)
    if measured_cp:
        row.update(checkpoint_mean_ms=sum(measured_cp)/len(measured_cp)/1e6,
                   checkpoint_p99_ms=measured_cp[math.ceil(.99*len(measured_cp))-1]/1e6,
                   checkpoint_max_ms=measured_cp[-1]/1e6)
    row["worst_window_p99_ms"] = max(x["metrics"]["arrival_to_finish"]["p99_ns"] for x in m["windows"]) / 1e6
    return row


def main():
    rows, panels, originals = [], {}, {}
    build = json.loads((ROOT/"build/receipt.json").read_text())
    for panel in PANELS:
        plan_path = ROOT / (panel+"-plan.json")
        if not plan_path.exists():
            continue
        plan = json.loads(plan_path.read_text())
        raw = ROOT / (panel+".jsonl")
        compressed = ROOT / (panel+".jsonl.gz")
        data = raw.read_bytes() if raw.exists() else gzip.decompress(compressed.read_bytes()) if compressed.exists() else b""
        records = [json.loads(line) for line in data.splitlines()]
        by_id = {r["run_id"]:r for r in records}
        assert len(by_id) == len(records)
        assert set(by_id).issubset({p["run_id"] for p in plan})
        for p in plan:
            record = by_id.get(p["run_id"])
            if record:
                assert record["plan_row"] == p and record["plan_sha256"] == sha(plan_path)
                originals[p["run_id"]] = record
            rows.append(flatten(panel,p,record,build))
        panels[panel] = {"planned":len(plan),"recorded":len(records),
                         "ok":sum(r["status"]=="ok" for r in records),
                         "plan_sha256":sha(plan_path),
                         "raw_jsonl_sha256":hashlib.sha256(data).hexdigest()}
    pairs = []
    checkpoint = [r for r in rows if r["panel"]=="checkpoint" and r["status"]=="ok"]
    for parent in (r for r in checkpoint if r["variant"]=="parent"):
        key = (parent["work"],parent["checkpoint_ms"],parent["repeat"])
        matches = [r for r in checkpoint if r["variant"]=="candidate" and (r["work"],r["checkpoint_ms"],r["repeat"])==key]
        if not matches:
            continue
        assert len(matches)==1
        candidate=matches[0]
        pair={"work":key[0],"checkpoint_ms":key[1],"repeat":key[2],"parent":parent["run_id"],"candidate":candidate["run_id"]}
        assert {k:v for k,v in originals[parent["run_id"]]["plan_row"].items() if k not in PLAN_METADATA} == {
            k:v for k,v in originals[candidate["run_id"]]["plan_row"].items() if k not in PLAN_METADATA}
        pair.update(paired_ratios(parent, candidate))
        pairs.append(pair)
    no_cp_pairs = []
    for on in (r for r in checkpoint if r["work"] in ("read", "mixed20") and r["checkpoint_ms"] > 0):
        key = (on["work"], on["variant"], on["repeat"])
        matches = [r for r in checkpoint if r["checkpoint_ms"] == 0
                   and (r["work"], r["variant"], r["repeat"]) == key]
        if not matches:
            continue
        assert len(matches) == 1
        off = matches[0]
        ignored = PLAN_METADATA | {"checkpoint_ms"}
        assert {k:v for k,v in originals[off["run_id"]]["plan_row"].items() if k not in ignored} == {
            k:v for k,v in originals[on["run_id"]]["plan_row"].items() if k not in ignored}
        no_cp_pairs.append({"work":key[0], "variant":key[1], "repeat":key[2],
                            "checkpoint_ms":on["checkpoint_ms"], "without_checkpoint":off["run_id"],
                            "with_checkpoint":on["run_id"], "ratio_direction":"checkpoint on / checkpoint off",
                            **paired_ratios(off, on)})
    write_csv(ROOT/"summary.csv",rows)
    write_csv(ROOT/"checkpoint-pairs.csv",pairs)
    write_csv(ROOT/"checkpoint-no-cp-pairs.csv",no_cp_pairs)
    manifest={"schema":"u9-matrix-audit-v1","panels":panels,
              "planned":len(rows),"ok":sum(r["status"]=="ok" for r in rows),
              "missing":[r["run_id"] for r in rows if r["status"]=="missing"],
              "errors":[r["run_id"] for r in rows if r["status"] not in ("ok","missing")],
              "measurement_api_calls":sum(r.get("completed",0) for r in rows),
              "logical_keys":sum(r.get("logical_keys",0) for r in rows),
              "cpu_qualified":sum(r.get("cpu_qualified",False) for r in rows),
              "strict_cpu_window_qualified":sum(r.get("strict_cpu_window_qualified",False) for r in rows),
              "background_warmup_overhang_runs":[r["run_id"] for r in rows if r.get("background_warmup_overhang_ns",0)>0],
              "build_receipt_sha256":sha(ROOT/"build/receipt.json"),
              "checkpoint_no_cp_pairs":len(no_cp_pairs),
              "checkpoint_workloads_without_no_cp_control":sorted({r["work"] for r in rows if r["panel"]=="checkpoint"}
                  - {r["work"] for r in rows if r["panel"]=="checkpoint" and r["checkpoint_ms"]==0}),
              "accounting_notes":[
                  "Native cohort CPU includes worker plus background calling-thread intervals; background attribution starts at the first event scheduled in measurement, excluding late-running warmup events.",
                  "Process CPU uses snapshot boundaries and can include CPU from background events scheduled in warmup; strict_cpu_window_qualified additionally requires no warmup background end beyond measurement start.",
                  "Original cpu_qualified and all raw values are unchanged. A qualification flag is an accounting boundary check, not a performance acceptance gate.",
                  "Checkpoint/noCP ratios compare each read/mixed20 variant and repeat; split has no noCP control and no checkpoint-increment estimate.",
                  "Ratios are descriptive. PLAN.md registers no numerical tolerance; adoption requires repeated tail improvement without more CPU, lower completion/drain throughput or weaker correctness."],
              "no_main_merge_or_performance_promotion_implied":True}
    (ROOT/"completeness.json").write_text(json.dumps(manifest,indent=2)+"\n")
    print(json.dumps(manifest,indent=2))


if __name__=="__main__":
    main()
