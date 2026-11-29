#!/usr/bin/env python3
"""Audit formal receipts and summarize run quantiles without averaging or pooling them."""
import argparse
from collections import defaultdict
import csv
import gzip
import hashlib
import json
import math
from pathlib import Path
from statistics import median
import subprocess

DEFAULTS = dict(engine="nazo", work="mixed20", keys=65536, shards=256, workers=4,
                readers=0, rate=100000, duration_ms=5000, warmup_ms=1000, value_bytes=64,
                hot_percent=0, spin_ns=0, late_ns=1000000, checkpoint_ms=0,
                maintenance_ms=0, ttl_ms=60000, seed=5573589319906701683)
QUANTILES = ("samples", "p95_ns", "p99_ns", "p999_ns", "p999_observed_ns", "max_ns")
KINDS = {"arrival": "arrival_to_finish", "queue": "arrival_to_start", "service": "start_to_finish"}
# The local timing commit and published commit have the identical Git tree.
# These are explicit source identities, not a rule accepting arbitrary later heads.
LOCAL_SOURCE = "45b2c4756963a4755ad6b1181cde8217d8f4c404"
PUBLISHED_SOURCE = "e412862b47c5d2a94f94ee47336554539538b55b"
SOURCE_TREE = "af661b511d4c7a2d7cc43f1cda6ce144cb0e70c5"
RUNNER_SHA = "4d94f463c2efc8e4608a54d36fc19e3623484dedab960b5ecf4f61c32f3cac21"
HARNESS_SHA = "de4c05062fd252d0f06613a975704fb87d64eca23168b7ef26e79d5c5ca683b6"
RESUMED_LOCAL_SOURCE = "11aa9a4be395c1e39dc7210be0ea60359baedc65"
RESUMED_SOURCE = "224a684d4eb7e19c7e1a13038c6eb4f74d943d16"
RESUMED_TREE = "edd9370254218942229c8f33c2b8b9eba677c19f"
RESUMED_RUNNER_SHA = "60b2e650d20a5c3747ec388e3da6d7e94b42a9c07b4234d01ca9401de8126bb8"
SOURCE_RUNNERS = {LOCAL_SOURCE: RUNNER_SHA, PUBLISHED_SOURCE: RUNNER_SHA, RESUMED_SOURCE: RESUMED_RUNNER_SHA}
RETAINED_PREFIX_SHA = "16831b1ebd07a2866d9bda31241aacc426b99acac1ffb6d79ee6cf870d26ed05"


def sha(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def read_receipt(path):
    """Prefer the active plain ledger; otherwise read the lossless gzip archive."""
    artifact = path if path.exists() else path.with_suffix(path.suffix+".gz")
    if not artifact.exists():
        return None, None
    stored = artifact.read_bytes()
    compressed = artifact.suffix == ".gz"
    raw = gzip.decompress(stored) if compressed else stored
    return raw, dict(path=str(artifact), compression="gzip" if compressed else "none",
                     stored_sha256=hashlib.sha256(stored).hexdigest(),
                     raw_sha256=hashlib.sha256(raw).hexdigest(),
                     stored_bytes=len(stored), raw_bytes=len(raw))


def get(value, *keys):
    for key in keys:
        value = value.get(key) if isinstance(value, dict) else None
    return value


def spread(values):
    good = [v for v in values if isinstance(v, (int, float)) and not isinstance(v, bool) and math.isfinite(v)]
    return dict(n=len(good), missing=len(values)-len(good), complete_three=len(values) == len(good) == 3,
                median=median(good) if good else None,
                min=min(good) if good else None, max=max(good) if good else None)


def condition(campaign, plan):
    c = {k: plan.get(k, default) for k, default in DEFAULTS.items()}
    c.update(campaign=campaign, variant=plan.get("variant", "candidate"),
             durable=plan.get("durable", c["engine"].endswith("-durable")),
             io_threads=plan.get("server_io_threads", 4) if c["engine"] in ("redis", "valkey") else None)
    return c


def validate(record, plan, fingerprint, build, source):
    problems = []
    def check(ok, message):
        if not ok:
            problems.append(message)
    check(record.get("plan_sha256") == fingerprint, "plan SHA mismatch")
    check(record.get("plan_row") == plan, "plan row mismatch")
    expected_sha = get(build, "binaries", plan.get("variant", "candidate"), "sha256")
    check(record.get("variant") == plan.get("variant", "candidate"), "variant label mismatch")
    check(record.get("binary_sha256_before") == expected_sha == record.get("binary_sha256_after"), "ELF identity mismatch")
    head = get(record, "source", "repository_head")
    check(head in source, "formal source commit mismatch")
    check(head in source and get(record, "source", "runner_sha256") == source.get(head), "frozen source/runner pair mismatch")
    if head == RESUMED_SOURCE:
        check(get(record, "coordination", "acquisition") == "blocking", "resumed acquisition label mismatch")
    check(get(record, "coordination", "held_for_complete_run") is True and
          get(record, "coordination", "lock_path") == "/tmp/nazo-state-round5-timing.lock", "missing shared timing-lock receipt")
    m = record.get("measurement")
    if not m:
        check(record.get("status") != "ok", "successful receipt has no measurement")
        return problems
    c = condition("", plan)
    aliases = {"readers": "reader_workers", "late_ns": "late_threshold_ns"}
    for key in DEFAULTS:
        check(get(m, "config", aliases.get(key, key)) == c[key], "config mismatch: " + key)
    total = (c["warmup_ms"]+c["duration_ms"]) * c["rate"] // 1000
    warm = (c["warmup_ms"] * c["rate"] + 999) // 1000
    expected, metrics = total-warm, m.get("metrics", {})
    check(m.get("expected_offered") == expected == metrics.get("offered"), "expected/offered mismatch")
    check(m.get("expected_warmup_offered") == warm, "warmup offered mismatch")
    for a, b in (("reads", "writes"), ("completed", "errors")):
        check(metrics.get(a, 0)+metrics.get(b, 0) == expected, a+"/"+b+" count mismatch")
    windows, count = m.get("windows", []), (c["duration_ms"]+999)//1000
    check(len(windows) == count and [w.get("scheduled_window") for w in windows] == list(range(count)), "window inventory mismatch")
    for i, w in enumerate(windows):
        start = c["warmup_ms"]+i*1000
        end = min(c["warmup_ms"]+c["duration_ms"], start+1000)
        n = min(total, (end*c["rate"]+999)//1000)-min(total, (start*c["rate"]+999)//1000)
        check(w.get("duration_ms") == end-start and get(w, "metrics", "offered") == n, f"window {i} duration/count mismatch")
    for field in ("offered", "reads", "writes", "completed", "errors", "late_starts", "completed_within_measurement_deadline"):
        check(sum(get(w, "metrics", field) or 0 for w in windows) == metrics.get(field), "window sum mismatch: "+field)
    for label, bucket, n in (("all", metrics, expected), ("read", metrics.get("read_latency", {}), metrics.get("reads", 0)), ("write", metrics.get("write_latency", {}), metrics.get("writes", 0))):
        for kind, key in KINDS.items():
            q = bucket.get(key)
            check((q is None and n == 0) or (isinstance(q, dict) and q.get("samples") == n), f"{label} {kind} samples mismatch")
            if q:
                check(q.get("p999_enough_samples") == (n >= 100000), f"{label} {kind} sample gate mismatch")
                check(q.get("p999_ns") == (q.get("p999_observed_ns") if n >= 100000 else None), f"{label} {kind} P99.9 gate mismatch")
    qualified = m.get("warmup_backlog_ns") == 0 and (m.get("cpu_snapshot_late_ns") or 0) <= 1000000
    check(m.get("cpu_accounting_qualified") == qualified, "CPU qualification mismatch")
    for name, bracket in m.get("cpu_sample_brackets", {}).items():
        if isinstance(bracket, dict):
            check(bracket.get("end_ns", 0)-bracket.get("start_ns", 0) == bracket.get("duration_ns"), "CPU bracket mismatch: "+name)
    for kind, period in (("checkpoint", c["checkpoint_ms"]), ("maintenance", c["maintenance_ms"])):
        events = [e for e in m.get("background_events", []) if e.get("kind") == kind]
        # Frozen harness excludes an event exactly at the arrival-window end.
        expected_count = max(c["warmup_ms"]+c["duration_ms"]-1, 0)//period if period else 0
        check(len(events) == expected_count, kind+" event-count mismatch")
        for i, event in enumerate(events, 1):
            check(event.get("scheduled_ns") == (i*period-c["warmup_ms"])*1000000, kind+" scheduled-time mismatch")
            check(event.get("end_ns", 0)-event.get("start_ns", 0) == event.get("duration_ns"), kind+" elapsed-time mismatch")
    if "server" in record:
        s = record["server"]
        check(s.get("sha256_before") == s.get("sha256_after"), "server ELF changed during run")
        check(get(s, "config_get", "io-threads") == str(c["io_threads"]), "server io_threads mismatch")
        check(get(s, "config_get", "appendonly") == ("yes" if c["durable"] else "no"), "server durability config mismatch")
    return problems


def flatten(record, c, issues):
    m, p = record.get("measurement", {}), record.get("plan_row", {})
    metrics = m.get("metrics", {})
    r = dict(c, run_id=record["run_id"], repeat=p.get("repeat"), status=record.get("status"),
             error=record.get("error"), audit_issues="; ".join(issues),
             valid_for_aggregation=record.get("status") == "ok" and not issues and m.get("semantic_checks_pass") is True,
             binary_sha256=record.get("binary_sha256_before"), semantic_checks_pass=m.get("semantic_checks_pass"),
             source_commit_raw=get(record, "source", "repository_head"), runner_sha256=get(record, "source", "runner_sha256"))
    fields = ("expected_offered expected_warmup_offered warmup_errors warmup_backlog_ns final_payload_errors "
              "completed_ops_per_second_including_drain completed_ops_per_second_including_background_drain "
              "completed_before_deadline_per_second request_drain_ns all_work_drain_ns cpu_snapshot_late_ns "
              "cpu_accounting_qualified process_cpu_ns_per_completed total_cpu_ns_per_completed server_cpu_ns "
              "cohort_worker_cpu_ns cohort_background_cpu_ns cohort_native_cpu_ns cohort_native_cpu_ns_per_completed "
              "cohort_client_cpu_ns cohort_client_cpu_ns_per_completed").split()
    r.update({k: m.get(k) for k in fields})
    r["qualified_total_cpu_ns_per_completed"] = m.get("total_cpu_ns_per_completed") if m.get("cpu_accounting_qualified") else None
    for key in ("offered", "completed", "errors", "reads", "writes", "late_starts", "completed_within_measurement_deadline"):
        r[key] = metrics.get(key)
    for label, bucket in (("all", metrics), ("read", metrics.get("read_latency", {})), ("write", metrics.get("write_latency", {}))):
        for kind, key in KINDS.items():
            r.update({f"{label}_{kind}_{field}": get(bucket, key, field) for field in QUANTILES})
    for key in ("cpu_ns", "voluntary_context_switches", "involuntary_context_switches", "minor_faults", "major_faults"):
        r["process_"+key] = get(m, "process", key)
    completed = metrics.get("completed", 0)
    for kind, usage_key in (("worker", "worker_usage"), ("background", "background_usage")):
        for field in ("voluntary_context_switches", "involuntary_context_switches"):
            r[f"cohort_{kind}_{field}"] = sum(u.get(field, 0) for u in m.get(usage_key, []))
    for field in ("cohort_worker_cpu_ns", "cohort_background_cpu_ns", "process_voluntary_context_switches", "process_involuntary_context_switches",
                  "cohort_worker_voluntary_context_switches", "cohort_worker_involuntary_context_switches",
                  "cohort_background_voluntary_context_switches", "cohort_background_involuntary_context_switches"):
        r[field+"_per_completed"] = r[field]/completed if completed and r.get(field) is not None else None
    for name in ("process_before", "process_after", "server_before", "server_after"):
        for field in ("start_ns", "end_ns", "duration_ns"):
            r[f"cpu_{name}_{field}"] = get(m, "cpu_sample_brackets", name, field)
    starts = [n for n in m.get("worker_first_measured_start_ns", []) if n is not None]
    r["worker_first_measured_start_min_ns"] = min(starts) if starts else None
    r["worker_first_measured_start_max_ns"] = max(starts) if starts else None
    for name in ("memory_before", "memory_after", "server_memory_before", "server_memory_after"):
        for field in ("rss_kib", "pss_kib", "lifetime_rss_peak_kib"):
            r[f"{name}_{field}"] = get(m, name, field)
    events = m.get("background_events", [])
    for label, selected in (("checkpoint_all", [e for e in events if e.get("kind") == "checkpoint"]), ("checkpoint_measured", [e for e in events if e.get("kind") == "checkpoint" and e.get("scheduled_ns", -1) >= 0])):
        durations = [e["duration_ns"] for e in selected]
        r.update({label+"_count": len(selected), label+"_median_ns": median(durations) if durations else None,
                  label+"_max_ns": max(durations) if durations else None,
                  label+"_max_lag_ns": max((e["start_ns"]-e["scheduled_ns"] for e in selected), default=None)})
    r["background_error_count"] = sum(e.get("error") is not None for e in events)
    s = record.get("server", {})
    r.update(server_sha256=s.get("sha256_before"), server_version=s.get("version"),
             server_config_json=json.dumps(s.get("config_get"), sort_keys=True) if s else None)
    r["timing_lock_queued_seconds"] = get(record, "coordination", "queued_seconds")
    return r


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--results-dir", type=Path, default=Path(__file__).resolve().parent / "results")
    parser.add_argument("--output-dir", type=Path)
    parser.add_argument("--campaigns", nargs="+", choices=["checkpoint", "comparators", "durability"], default=["checkpoint", "comparators", "durability"])
    args = parser.parse_args()
    root, output = args.results_dir, args.output_dir or args.results_dir
    build = json.loads((root/"build.json").read_text())
    start = json.loads((root/"campaign-start.json").read_text())
    audit, rows, inputs, inventories, grouped = [], [], {}, {}, defaultdict(list)
    receipt_inputs = {}
    accepted_sources = SOURCE_RUNNERS
    correction_file = root/"lock-acquisition-correction.json"
    correction = json.loads(correction_file.read_text())
    retained_ids = correction["retained_complete_runs"]
    if (len(retained_ids) != 5 or correction.get("retained_prefix_sha256") != RETAINED_PREFIX_SHA or
            correction.get("prior_runner_sha256") != RUNNER_SHA or correction.get("resumed_runner_sha256") != RESUMED_RUNNER_SHA):
        audit.append("lock-acquisition correction identity mismatch")
    if start.get("formal_source_local", start.get("formal_source")) not in {LOCAL_SOURCE, PUBLISHED_SOURCE}:
        audit.append("campaign start does not identify an accepted measured source")
    if start.get("runner_sha256") != RUNNER_SHA:
        audit.append("campaign-start runner SHA mismatch")
    for variant in ("parent", "candidate"):
        if get(build, "inputs", variant, "research/tail-stability/bench/src/main.rs") != HARNESS_SHA:
            audit.append(variant+": build harness SHA mismatch")
    repo = Path(__file__).resolve().parents[2]
    source_verification = {}
    tree_map = {LOCAL_SOURCE: SOURCE_TREE, PUBLISHED_SOURCE: SOURCE_TREE,
                RESUMED_LOCAL_SOURCE: RESUMED_TREE, RESUMED_SOURCE: RESUMED_TREE}
    for commit, expected_tree in tree_map.items():
        probe = subprocess.run(["git", "-C", str(repo), "rev-parse", commit+"^{tree}"], capture_output=True, text=True)
        source_verification[commit] = dict(available=probe.returncode == 0, tree=probe.stdout.strip() if probe.returncode == 0 else None)
        if probe.returncode == 0 and probe.stdout.strip() != expected_tree:
            audit.append(commit+": source tree mismatch")
        if commit in (PUBLISHED_SOURCE, RESUMED_SOURCE) and probe.returncode != 0:
            audit.append("published measured commit unavailable for tree verification")
    for commit, runner_hash in ((PUBLISHED_SOURCE, RUNNER_SHA), (RESUMED_SOURCE, RESUMED_RUNNER_SHA)):
        for path, expected in (("research/tail-stability/run_campaign.py", runner_hash), ("research/tail-stability/bench/src/main.rs", HARNESS_SHA)):
            probe = subprocess.run(["git", "-C", str(repo), "show", commit+":"+path], capture_output=True)
            if probe.returncode != 0 or hashlib.sha256(probe.stdout).hexdigest() != expected:
                audit.append("published source bytes mismatch: "+commit+":"+path)
    compiled_paths = sorted(set(build["inputs"]["parent"]) | set(build["inputs"]["candidate"]))
    changed = subprocess.run(["git", "-C", str(repo), "diff", "--name-only", PUBLISHED_SOURCE, RESUMED_SOURCE, "--", *compiled_paths], capture_output=True, text=True)
    if changed.returncode != 0 or changed.stdout.strip():
        audit.append("compiled inputs changed across lock-acquisition correction")
    frozen = subprocess.run(["git", "-C", str(repo), "show", RESUMED_SOURCE+":research/tail-stability/results/lock-acquisition-correction.json"], capture_output=True)
    if frozen.returncode != 0 or hashlib.sha256(frozen.stdout).hexdigest() != sha(correction_file):
        audit.append("lock-acquisition receipt differs from published source")
    for campaign in args.campaigns:
        plan_file, receipt_file = root/f"{campaign}-plan.json", root/f"{campaign}.jsonl"
        plan, fingerprint = json.loads(plan_file.read_text()), sha(plan_file)
        inputs[str(plan_file)] = fingerprint
        if start["plans"][campaign] != fingerprint:
            audit.append(campaign+": frozen plan SHA mismatch")
        planned = {p.get("run_id", f"run-{i:04d}"): p for i, p in enumerate(plan)}
        if len(planned) != len(plan):
            audit.append(campaign+": duplicate planned run_id")
        receipts = []
        receipt_bytes, receipt_identity = read_receipt(receipt_file)
        receipt_inputs[campaign] = receipt_identity
        if receipt_bytes is not None:
            inputs[receipt_identity["path"]] = receipt_identity["stored_sha256"]
            if campaign == "checkpoint":
                retained_bytes = b"".join(receipt_bytes.splitlines(keepends=True)[:5])
                if hashlib.sha256(retained_bytes).hexdigest() != RETAINED_PREFIX_SHA:
                    audit.append("retained five-run prefix was changed or is incomplete")
            for line_no, line in enumerate(receipt_bytes.decode().splitlines(), 1):
                try:
                    receipts.append(json.loads(line))
                except json.JSONDecodeError:
                    audit.append(f"{campaign}:{line_no}: invalid JSON retained in input file")
                    receipts.append(dict(run_id=f"invalid-line-{line_no}", status="unparsed", error=line[:1000]))
        seen = defaultdict(int)
        for record in receipts:
            rid = record["run_id"]
            seen[rid] += 1
            p = planned.get(rid, record.get("plan_row", {}))
            issues = validate(record, p, fingerprint, build, accepted_sources)
            expected_runner = RUNNER_SHA if campaign == "checkpoint" and rid in retained_ids else RESUMED_RUNNER_SHA
            if get(record, "source", "runner_sha256") != expected_runner:
                issues.append("run belongs to the wrong lock-acquisition epoch")
            if rid not in planned:
                issues.append("unplanned run_id")
            c = condition(campaign, p)
            row = flatten(record, c, issues)
            rows.append(row)
            grouped[json.dumps(c, sort_keys=True)].append(row)
            audit.extend(f"{campaign}/{rid}: {issue}" for issue in issues)
        missing, duplicates = sorted(set(planned)-set(seen)), sorted(k for k, n in seen.items() if n != 1)
        audit.extend(f"{campaign}/{rid}: duplicate receipt" for rid in duplicates)
        for row in rows:
            if row["campaign"] == campaign and row["run_id"] in duplicates:
                row["valid_for_aggregation"] = False
                row["audit_issues"] += "; duplicate receipt"
        for rid in missing:
            p, c = planned[rid], condition(campaign, planned[rid])
            row = flatten(dict(run_id=rid, status="missing", plan_row=p), c, ["planned run has no receipt"])
            rows.append(row)
            grouped[json.dumps(c, sort_keys=True)].append(row)
        inventories[campaign] = dict(planned=len(plan), receipts=len(receipts), missing=missing, duplicate_ids=duplicates)
        audit.extend(f"{campaign}/{rid}: missing receipt" for rid in missing)
    for engine in ("redis", "valkey"):
        identities = {r["server_sha256"] for r in rows if r["engine"] == engine and r["server_sha256"]}
        if len(identities) > 1:
            audit.append(engine+": multiple server ELFs in formal receipts")
            for row in rows:
                if row["engine"] == engine:
                    row["valid_for_aggregation"] = False
                    row["audit_issues"] += "; inconsistent server ELF"
    aggregates, pairs = [], defaultdict(dict)
    identity = set(DEFAULTS)|{"campaign", "variant", "durable", "io_threads", "repeat"}
    for key, members in sorted(grouped.items()):
        c, repetitions = json.loads(key), [r["repeat"] for r in members]
        repeat_ok = len(members) == 3 and sorted(x for x in repetitions if x is not None) == [0, 1, 2]
        if not repeat_ok:
            audit.append("condition repeat inventory is not 0,1,2: "+key)
        numeric = sorted(k for k in members[0] if k not in identity and (k.endswith(("_ns", "_kib", "_ns_per_completed")) or any(isinstance(r.get(k), (int, float)) and not isinstance(r.get(k), bool) for r in members)))
        aggregates.append(dict(condition=c, run_ids=[r["run_id"] for r in members], repeat_inventory_ok=repeat_ok,
                               valid_runs=sum(r["valid_for_aggregation"] for r in members),
                               failures=[r["run_id"] for r in members if not r["valid_for_aggregation"]],
                               metrics={k: spread([r.get(k) if r["valid_for_aggregation"] else None for r in members]) for k in numeric}))
        pairs[json.dumps({k: v for k, v in c.items() if k != "variant"}, sort_keys=True)][c["variant"]] = members
    paired = []
    pair_fields = [f"{kind}_arrival_{q}" for kind in ("all", "read", "write") for q in ("p95_ns", "p99_ns", "p999_ns", "p999_observed_ns")]
    pair_fields += ["total_cpu_ns_per_completed", "qualified_total_cpu_ns_per_completed", "cohort_native_cpu_ns_per_completed", "completed_ops_per_second_including_drain", "completed_ops_per_second_including_background_drain", "checkpoint_measured_median_ns", "checkpoint_measured_max_ns"]
    for key, variants in sorted(pairs.items()):
        if not {"parent", "candidate"} <= variants.keys():
            continue
        reps = []
        for repeat in (0, 1, 2):
            match = {v: [r for r in variants[v] if r["repeat"] == repeat] for v in ("parent", "candidate")}
            usable = all(len(v) == 1 and v[0]["valid_for_aggregation"] for v in match.values())
            ratios = {}
            for field in pair_fields:
                a, b = (match[v][0].get(field) if len(match[v]) == 1 else None for v in ("parent", "candidate"))
                ratios[field] = b/a if usable and a is not None and a > 0 and b is not None else None
            reps.append(dict(repeat=repeat, usable=usable, run_ids={v: [r["run_id"] for r in match[v]] for v in match}, candidate_over_parent=ratios))
        paired.append(dict(condition=json.loads(key), repeats=reps,
                           ratios={k: spread([r["candidate_over_parent"][k] for r in reps]) for k in pair_fields}))
    for name in ("build.json", "campaign-start.json", "lock-acquisition-correction.json"):
        inputs[str(root/name)] = sha(root/name)
    inputs[str(Path(__file__).resolve())] = sha(__file__)
    summary = dict(schema="nazo-tail-summary-v1", formal_source=RESUMED_SOURCE, accepted_source_runner_pairs=accepted_sources,
                   source_trees=tree_map, source_git_verification=source_verification, inputs_sha256=inputs,
                   receipt_inputs=receipt_inputs,
                   retained_prefix_sha256=RETAINED_PREFIX_SHA, retained_prefix_run_ids=retained_ids,
                   inventory=inventories, integrity_passed=not audit, audit_issues=audit,
                   actual_run_records=sum(i["receipts"] for i in inventories.values()),
                   successful_run_records=sum(r["status"] == "ok" for r in rows),
                   eligible_run_records=sum(r["valid_for_aggregation"] for r in rows),
                   failed_run_records=sum(r["status"] not in ("ok", "missing") for r in rows),
                   missing_run_records=sum(r["status"] == "missing" for r in rows),
                   run_rows=rows, aggregates=aggregates, paired_parent_candidate=paired,
                   rules=["Aggregate = median[min,max] of run values; never pooled or averaged quantiles.",
                          "Repeat inventory must be 0,1,2; failures and missing runs remain visible.",
                          "Only complete_three=true aggregates contain three eligible observations; partial medians are descriptive and keep their exact n.",
                          "Qualified P99.9 stays null below 100000 samples; observed P99.9 is descriptive.",
                          "I/O thread count, variant, durability and complete workload conditions stay separate.",
                          "Ratios are candidate/parent within repeat, then median[min,max]; no ratio of medians.",
                          "Raw CPU, gated total CPU and cohort native/client CPU are distinct scopes.",
                          "Measured checkpoint events have 0 <= scheduled_ns < measurement duration; the exact end boundary is excluded.",
                          "Only named formal campaign files are read; smoke and uncoordinated-prefix are excluded."])
    output.mkdir(parents=True, exist_ok=True)
    (output/"summary.json").write_text(json.dumps(summary, indent=2, allow_nan=False)+"\n")
    first = ["campaign", "run_id", "status", "error", "audit_issues", "valid_for_aggregation", "engine", "variant", "work", "repeat", "io_threads"]
    columns = first+sorted(set().union(*(r.keys() for r in rows))-set(first))
    with (output/"summary.csv").open("w", newline="") as stream:
        writer = csv.DictWriter(stream, fieldnames=columns)
        writer.writeheader()
        writer.writerows(rows)
    print(json.dumps(dict(records=summary["actual_run_records"], successful=summary["successful_run_records"], audit_issues=len(audit))))
    return int(bool(audit))


if __name__ == "__main__":
    raise SystemExit(main())
