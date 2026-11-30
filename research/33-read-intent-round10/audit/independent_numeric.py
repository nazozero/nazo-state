#!/usr/bin/env python3
"""Review frozen P10 raw evidence without importing the author analyzer or running engines.

Run after panel completion and author analysis. Acquire the shared lock and pin
to CPU8 before decoding evidence; failed checks never trigger benchmark retries.
"""
import bisect
import copy
import csv
import fcntl
import gzip
import hashlib
import json
import math
import os
from pathlib import Path
import statistics
import subprocess

HERE = Path(__file__).resolve().parent.parent
REPO = HERE.parent.parent
ROLES = ("read", "write", "read_pair", "write_pair")
MODES = ("baseline_keep", "candidate_shared")
PASSES = ("throughput", "latency")
MASK = (1 << 64) - 1


def sha(data):
    return hashlib.sha256(data).hexdigest()


def file_sha(path):
    return sha(Path(path).read_bytes())


def check(condition, message):
    if not condition:
        raise AssertionError(message)


def number(actual, expected, label):
    check(isinstance(actual, (int, float)) and math.isfinite(actual)
          and math.isclose(actual, expected, rel_tol=1e-12, abs_tol=1e-12), label)


def clocks(w, label):
    marks = [w[k] for k in ("outer_wall_before_ns", "inner_wall_before_ns",
                            "inner_wall_after_ns", "outer_wall_after_ns")]
    check(all(isinstance(x, int) and x >= 0 for x in marks)
          and marks == sorted(marks), label + ": wall order")
    check(w["cpu_after_ns"] >= w["cpu_before_ns"] >= 0, label + ": CPU order")
    values = (w["cpu_after_ns"] - w["cpu_before_ns"], marks[2] - marks[1],
              marks[3] - marks[0])
    check(values == (w["cpu_ns"], w["inner_wall_ns"], w["outer_wall_ns"])
          and values[1] > 0, label + ": raw clock deltas")
    return values


def histogram(d, expected, label):
    check(d["samples"] == expected, label + ": sample count")
    h = d["histogram"]
    if not expected:
        check(not h and all(d[k] is None for k in
                            ("p50_ns", "p95_ns", "p99_ns", "p999_ns")),
              label + ": absent role has nonempty quantiles")
        return
    check(h and all(isinstance(v, int) and v >= 0 and isinstance(n, int) and n > 0
                    for v, n in h), label + ": invalid bucket")
    check(all(h[i][0] < h[i + 1][0] for i in range(len(h) - 1)),
          label + ": unordered/duplicate buckets")
    cumulative, total = [], 0
    for _, n in h:
        total += n
        cumulative.append(total)
    check(total == expected, label + ": histogram mass")
    def rank(num, den):
        return h[bisect.bisect_left(cumulative, 1 + (expected * num - 1) // den)][0]
    for field, num, den in (("p50_ns", 1, 2), ("p95_ns", 95, 100),
                           ("p99_ns", 99, 100), ("empirical_p999_ns", 999, 1000)):
        check(d[field] == rank(num, den), label + ": " + field)
    check(d["p999_ns"] == (rank(999, 1000) if expected >= 100_000 else None)
          and d["p999_minimum_samples"] == 100_000 and d["max_ns"] == h[-1][0],
          label + ": qualified P99.9/max")


def phase(row, p, label, unqualified):
    identity = row["id"] + "/" + label
    n = row["warmup_ops"] if label == "warmup" else row["ops"]
    calls = n * row["threads"]
    roles = [calls * weight // 100 for weight in row["percent"]]
    check(p["calls"] == calls and p["role_counts"] == roles
          and p["write_key_updates"] == roles[1] + 2 * roles[3], identity + ": units")
    check(p["process_cpu_max_active_threads"] == row["threads"] + 1
          and p["timing_admissible"] is True, identity + ": instrumentation/CPU scope")
    process = p["process_window"]
    pcpu, inner, outer = clocks(process, identity)
    workers = p["workers"]
    check([w["id"] for w in workers] == list(range(row["threads"])), identity + ": worker IDs")
    cpu_sum, failures = 0, []
    for w in workers:
        cpu, _, wall = clocks(w["window"], identity + "/" + str(w["id"]))
        check(w["cpu"] == w["id"] + 1 and w["calls"] == n
              and w["role_counts"] == [n * weight // 100 for weight in row["percent"]],
              identity + ": worker config/counts")
        check(process["inner_wall_before_ns"] <= w["window"]["outer_wall_before_ns"]
              <= w["window"]["outer_wall_after_ns"] <= process["inner_wall_after_ns"],
              identity + ": process does not cover worker")
        check(all(after >= before >= 0 for before, after in
                  zip(w["switches_before"], w["switches_after"])), identity + ": counters")
        check(w["cpu_qualified"] == (cpu <= wall), identity + ": worker CPU flag")
        if cpu > wall:
            failures.append({"worker": w["id"], "cpu_ns": cpu, "outer_wall_ns": wall})
        cpu_sum += cpu
    process_ok = cpu_sum <= pcpu <= (row["threads"] + 1) * outer
    check(p["worker_cpu_sum_ns"] == cpu_sum
          and p["worker_cpu_qualified"] == (not failures)
          and p["process_cpu_qualified"] == process_ok
          and p["cpu_qualified"] == (not failures and process_ok), identity + ": CPU flags")
    if not p["cpu_qualified"]:
        unqualified.append({"id": row["id"], "phase": label, "workers": failures,
                            "worker_sum_ns": cpu_sum, "process_ns": pcpu,
                            "outer_wall_ns": outer, "active_threads": row["threads"] + 1,
                            "process_qualified": process_ok})
    for field, value in (("process_cpu_ns_per_call", pcpu / calls),
                         ("worker_cpu_ns_per_call", cpu_sum / calls),
                         ("ops_per_second", calls * 1e9 / inner)):
        number(p[field], value, identity + ": " + field)
    check(set(p["latency"]) == set(ROLES), identity + ": role inventory")
    for role, count in zip(ROLES, roles):
        expected = count if label == "measurement" and row["bench_pass"] == "latency" else 0
        histogram(p["latency"][role], expected, identity + "/" + role)


def mix(x):
    x = ((x ^ (x >> 30)) * 0xbf58476d1ce4e5b9) & MASK
    x = ((x ^ (x >> 27)) * 0x94d049bb133111eb) & MASK
    return x ^ (x >> 31)


def small_trace(c, worker, n, salt):
    state = mix(c["seed"] ^ salt ^ worker)
    def draw():
        nonlocal state
        state = (state + 0x9e3779b97f4a7c15) & MASK
        return mix(state)
    roles = [role for role, weight in enumerate(c["percent"]) for _ in range(weight)]
    widths = (c["singles"] + 2*c["pairs"], c["singles"] // c["threads"],
              c["pairs"], c["pairs"] // c["threads"])
    digest = 0
    for _ in range(n // 100):
        for at in reversed(range(1, 100)):
            other = draw() % (at + 1)
            roles[at], roles[other] = roles[other], roles[at]
        for role in roles:
            index = draw() % widths[role] + (worker * widths[role] if role in (1, 3) else 0)
            digest = mix(digest ^ (((index << 7) | (index >> 57)) & MASK) ^ role)
    return digest


def admissions():
    cache, count, snapshots = {}, 0, 0
    for p in sorted((HERE / "audit/admission").glob("*.stdout.gz")):
        receipt = json.loads(p.with_name(p.name.removesuffix(".stdout.gz") + ".json").read_text())
        raw = gzip.decompress(p.read_bytes())
        check(sha(raw) == receipt["stdout_sha256"] and receipt["exit_code"] == 0,
              p.name + ": admission identity")
        value = json.loads(raw)
        c = value["config"]
        for name, salt in (("warmup", 0x5741524d), ("measurement", 0x4d454153)):
            n = c["warmup_ops_per_thread"] if name == "warmup" else c["ops_per_thread"]
            check(n <= 1000, "independent trace replay scope unexpectedly large")
            for w in value[name]["workers"]:
                key = (c["seed"], c["threads"], c["singles"], c["pairs"],
                       tuple(c["percent"]), w["id"], n, salt)
                if key not in cache:
                    cache[key] = small_trace(c, w["id"], n, salt)
                check(cache[key] == w["trace_digest_u64"], p.name + ": independent short trace")
                snapshots += 1
        count += 1
    check(count == 12, "admission inventory")
    return {"admission_processes": count, "recorded_worker_phase_digests": snapshots,
            "unique_rebuilt_small_traces": len(cache), "engine_calls_reexecuted": 0}


def paired(plan, rows):
    lookup = {(r["name"], r["repeat"], r["bench_pass"], r["mode"]): rows[r["id"]] for r in plan}
    metadata = {r["name"]: r for r in plan}
    output = {}
    for name, config in sorted(metadata.items()):
        metrics, cpu_pairs = {}, []
        for repeat in range(3):
            for bench_pass in PASSES:
                base, candidate = (lookup[name, repeat, bench_pass, mode] for mode in MODES)
                for label in ("warmup", "measurement"):
                    digests = [w["trace_digest_u64"] for w in base[label]["workers"]]
                    for mode in MODES:
                        for other_pass in PASSES:
                            other = lookup[name, repeat, other_pass, mode]
                            check(digests == [w["trace_digest_u64"] for w in other[label]["workers"]],
                                  name + ": mode/pass trace digest differs")
                a, b = base["measurement"], candidate["measurement"]
                if bench_pass == "throughput":
                    values = (("throughput", a["ops_per_second"], b["ops_per_second"]),
                              ("cpu_per_call", a["process_cpu_ns_per_call"], b["process_cpu_ns_per_call"]))
                    cpu_pairs.append(a["cpu_qualified"] and b["cpu_qualified"])
                else:
                    values = [(role + "." + q, a["latency"][role][q], b["latency"][role][q])
                              for role in ROLES for q in ("p95_ns", "p99_ns", "p999_ns")]
                for metric, av, bv in values:
                    check((av is None) == (bv is None), name + ": role qualification differs")
                    if av is None:
                        continue
                    check(av > 0, name + ": ratio denominator")
                    entry = metrics.setdefault(metric, {"baseline": [], "candidate": [], "ratio": []})
                    for key, val in (("baseline", av), ("candidate", bv), ("ratio", bv/av)):
                        entry[key].append(val)
        for metric, values in metrics.items():
            check(len(values["ratio"]) == 3, name + ": repeated metric missing")
            values["better"] = sum(v > 1 if metric == "throughput" else v < 1 for v in values["ratio"])
            values["worse"] = sum(v < 1 if metric == "throughput" else v > 1 for v in values["ratio"])
        output[name] = {"hash": config["hash"], "percent": config["percent"],
                        "cpu_pairs_qualified": cpu_pairs, "metrics": metrics}
    return output


def author_outputs(plan, rows, derived, totals):
    path = HERE / "results/processed/summary.json"
    check(path.is_file(), "author summary missing; run analyzer before final independent review")
    summary = json.loads(path.read_text())
    for key, value in totals.items():
        check(summary[key] == value, "author summary: " + key)
    unqualified = []
    for r in plan:
        w, m = (rows[r["id"]][p]["cpu_qualified"] for p in ("warmup", "measurement"))
        if not (w and m):
            unqualified.append({"id": r["id"], "warmup": w, "measurement": m})
    check(summary["unqualified_cpu"] == unqualified, "author summary changes CPU qualifications")
    actual = {x["condition"]: x["metrics"] for x in summary["conditions"]}
    check(set(actual) == set(derived), "author condition inventory")
    expected_csv = {}
    for name, condition in derived.items():
        check(set(actual[name]) == set(condition["metrics"]), "author metric inventory")
        for metric, vals in condition["metrics"].items():
            obj = actual[name][metric]
            check(obj["candidate_better"] == vals["better"] and obj["candidate_worse"] == vals["worse"],
                  name + ": author directions")
            qualified = condition["cpu_pairs_qualified"] if metric == "cpu_per_call" else [True] * 3
            check(obj["qualified_pairs"] == sum(qualified)
                  and obj["unqualified_repeats"] == [i for i, valid in enumerate(qualified) if not valid],
                  name + ": author metric CPU qualifications")
            for key in ("baseline", "candidate", "ratio"):
                check(len(obj[key]["values"]) == 3, "author repeat count")
                for a, b in zip(obj[key]["values"], vals[key]):
                    number(a, b, name + ": author repeat value")
                for stat, val in (("median", statistics.median(vals[key])),
                                  ("min", min(vals[key])), ("max", max(vals[key]))):
                    number(obj[key][stat], val, name + ": author statistic")
            for i, values in enumerate(zip(vals["baseline"], vals["candidate"], vals["ratio"])):
                expected_csv[name, i, metric] = (*values, qualified[i])
    records = list(csv.DictReader((HERE / "results/processed/paired.csv").open()))
    check(len(records) == len(expected_csv), "author CSV row count")
    seen = set()
    for r in records:
        key = (r["condition"], int(r["repeat"]), r["metric"])
        check(key not in seen and key in expected_csv, "author CSV duplicate/unexpected")
        seen.add(key)
        for field, val in zip(("baseline", "candidate", "candidate_over_baseline"), expected_csv[key]):
            number(float(r[field]), val, "author CSV value")
        check(r["qualified"].lower() == str(expected_csv[key][3]).lower(),
              "author CSV CPU qualification")
    return {"summary_sha256": file_sha(path),
            "paired_csv_sha256": file_sha(HERE / "results/processed/paired.csv"),
            "paired_numeric_rows": len(records)}


def review():
    plan = json.loads((HERE / "plan.json").read_text())
    fp = HERE / "audit/FROZEN.json"
    frozen = json.loads(fp.read_text())
    ids = {r["id"] for r in plan}
    check(len(plan) == len(ids) == 192 and len({r["name"] for r in plan}) == 16, "plan cardinality")
    check({(r["name"], r["repeat"], r["bench_pass"], r["mode"]) for r in plan}
          == {(r["name"], i, p, m) for r in plan for i in range(3) for p in PASSES for m in MODES},
          "incomplete condition/repeat/pass/mode product")
    for name, expected in frozen["inputs"].items():
        check(file_sha(REPO / name) == expected, "working frozen source changed: " + name)
        saved = subprocess.run(["git", "show", frozen["source_commit"] + ":" + name],
                               cwd=REPO, check=True, capture_output=True).stdout
        check(sha(saved) == expected, "source checkpoint mismatch: " + name)
    binary = Path(frozen["binary_path"])
    check(binary.stat().st_size == frozen["binary_bytes"] and file_sha(binary) == frozen["binary_sha256"],
          "frozen normal ELF identity")
    for folder in ("attempts", "compact"):
        check({p.stem for p in (HERE / "results" / folder).glob("*.json")} == ids,
              folder + ": incomplete/extra inventory")
    raw_names = {i + "." + k + ".gz" for i in ids for k in ("stdout", "stderr")}
    check({p.name for p in (HERE / "results/raw").glob("*.gz")} == raw_names, "raw inventory")
    rows, unqualified, inventory, nonempty = {}, [], [], []
    last_end = 0
    totals = {"processes": 0, "measured_calls": 0, "warmup_calls": 0, "latency_samples": 0}
    for r in plan:
        ident = r["id"]
        ap = HERE / "results/attempts" / (ident + ".json")
        receipt = json.loads(ap.read_text())
        check(receipt["id"] == ident and receipt["plan"] == r
              and receipt["state"] == "succeeded" and receipt["exit_code"] == 0
              and receipt["error"] is None, ident + ": attempt status/plan")
        check(receipt["manifest_sha256"] == file_sha(fp)
              and receipt["binary_sha256"] == frozen["binary_sha256"]
              and receipt["lock_inode"] == frozen["lock_inode"], ident + ": frozen identities")
        check(receipt["monotonic_end_ns"] >= receipt["monotonic_start_ns"] >= last_end
              and receipt["lock_wait_ns"] >= 0, ident + ": process order/window")
        last_end = receipt["monotonic_end_ns"]
        arguments = {"mode": r["mode"], "hash": r["hash"], "pass": r["bench_pass"],
                     "threads": r["threads"], "ops": r["ops"], "warmup-ops": r["warmup_ops"],
                     "singles": r["singles"], "pairs": r["pairs"], "shards": r["shards"],
                     "bytes": r["bytes"], "percent": ",".join(map(str, r["percent"])), "seed": r["seed"]}
        command = [str(binary)] + [p for k, v in arguments.items() for p in ("--" + k, str(v))]
        check(receipt["command"] == command, ident + ": executed argv")
        streams = {}
        for kind in ("stdout", "stderr"):
            packed = (HERE / "results/raw" / (ident + "." + kind + ".gz")).read_bytes()
            streams[kind] = gzip.decompress(packed)
            check(sha(streams[kind]) == receipt[kind + "_sha256"], ident + ": raw " + kind)
            inventory.append([ident, kind, sha(packed), sha(streams[kind])])
        if streams["stderr"]:
            nonempty.append(ident)
        value = json.loads(streams["stdout"])
        expected_config = {"mode": r["mode"], "hash": r["hash"], "pass": r["bench_pass"],
                           "threads": r["threads"], "ops_per_thread": r["ops"],
                           "warmup_ops_per_thread": r["warmup_ops"], "singles": r["singles"],
                           "pairs": r["pairs"], "shards": r["shards"], "payload_bytes": r["bytes"],
                           "percent": r["percent"], "seed": r["seed"],
                           "full_payload_read_validation": False}
        check(value["config"] == expected_config, ident + ": printed config")
        check(value["census"] is None and value["oracle"]["passed"] is True
              and value["oracle"]["verified_keys"] == r["singles"] + 2*r["pairs"], ident + ": oracle")
        check(set(range(r["threads"] + 1)).issubset(value["allowed_cpus"]), ident + ": available affinity")
        setup = value["measurement_setup"]
        check(setup["same_worker_cohort_for_warmup_and_measurement"] is True
              and setup["trace_element_bytes"] == 8
              and setup["latency_buffers_prefilled_nonzero_before_warmup"] == (r["bench_pass"] == "latency")
              and setup["latency_buffer_bytes"] == (r["ops"]*r["threads"]*8 if r["bench_pass"] == "latency" else 0),
              ident + ": cohort/trace/prefault setup")
        for label in ("warmup", "measurement"):
            phase(r, value[label], label, unqualified)
        check(value["warmup"]["process_window"]["outer_wall_after_ns"]
              <= value["measurement"]["process_window"]["outer_wall_before_ns"], ident + ": phase order")
        for a, b in zip(value["warmup"]["workers"], value["measurement"]["workers"]):
            check(a["window"]["cpu_after_ns"] <= b["window"]["cpu_before_ns"]
                  and a["window"]["outer_wall_after_ns"] <= b["window"]["outer_wall_before_ns"]
                  and all(x <= y for x, y in zip(a["switches_after"], b["switches_before"])),
                  ident + ": worker cohort clock/counter continuity")
        compact = copy.deepcopy(value)
        for label in ("warmup", "measurement"):
            for d in compact[label]["latency"].values():
                d.pop("histogram")
        cp = HERE / "results/compact" / (ident + ".json")
        check(json.loads(cp.read_text()) == compact, ident + ": compact differs from raw")
        inventory.append([ident, "receipt/compact", file_sha(ap), file_sha(cp)])
        rows[ident] = compact
        totals["processes"] += 1
        totals["measured_calls"] += r["threads"] * r["ops"]
        totals["warmup_calls"] += r["threads"] * r["warmup_ops"]
        totals["latency_samples"] += sum(value["measurement"]["latency"][role]["samples"] for role in ROLES)
    check(json.loads((HERE / "results/runner-status.json").read_text())
          == {"planned": 192, "attempts": 192, "failed_or_uncertain": []}, "runner final status")
    small = admissions()
    derived = paired(plan, rows)
    author = author_outputs(plan, rows, derived, totals)
    adverse, improved = [], []
    for name, condition in derived.items():
        for metric, vals in condition["metrics"].items():
            item = {"condition": name, "metric": metric, "ratios": vals["ratio"]}
            if metric == "cpu_per_call":
                item["raw_cpu_pairs_qualified"] = condition["cpu_pairs_qualified"]
            if vals["worse"] == 3:
                adverse.append(item)
            if vals["better"] == 3:
                improved.append(item)
    result = {"passed": True, "source_commit": frozen["source_commit"],
              "binary_sha256": frozen["binary_sha256"], "frozen_inputs_checked": len(frozen["inputs"]),
              "totals": totals, "raw_streams": len(raw_names),
              "inventory_sha256": sha(json.dumps(inventory, separators=(",", ":")).encode()),
              "manifest_sha256": file_sha(fp), "plan_sha256": file_sha(HERE / "plan.json"),
              "cpu_qualified_measurements": sum(v["measurement"]["cpu_qualified"] for v in rows.values()),
              "cpu_unqualified_phases": unqualified, "nonempty_stderr": nonempty,
              "trace_review": dict(small, formal_scope="Every formal mode/pass worker digest matched; full 4M traces not regenerated."),
              "author_outputs": author, "all_three_adverse": adverse, "all_three_improved": improved,
              "limitations": ["RandomState uses a fresh seed and physical routing per process.",
                              "CPU-unqualified ratios remain raw observations, not qualified adoption evidence.",
                              "Oracle receipts/source checked; arbitrary-history linearizability or final-state dumps not independently replayed.",
                              "Three finite repeats yield ranges, not population confidence or open-arrival SLO."]}
    (HERE / "audit/NUMERIC_REVIEW.json").write_text(json.dumps(result, indent=2) + "\n")
    ratio = lambda values: "/".join(f"{v:.4g}" for v in values)
    lines = ["# Independent P10 numeric review", "", "## Evidence and result", "",
             "Raw evidence and the author's derived numbers match independent reconstruction. This is an arithmetic/integrity finding; performance adoption must retain the positive and adverse observations below.", "",
             "Source: " + frozen["source_commit"] + ". Normal ELF SHA-256: " + frozen["binary_sha256"] + ".", "",
             f"{totals['processes']} completed unique processes; {totals['measured_calls']:,} measured public calls; {totals['warmup_calls']:,} warmup calls; {totals['latency_samples']:,} exact latency samples. All 384 raw gzip streams, attempt argv/plan/source/ELF identities and compact copies were checked. No engine process or observation was rerun.", "",
             f"CPU qualification: {result['cpu_qualified_measurements']}/192 measurement phases. {len(unqualified)} total unqualified warmup/measurement phases are preserved in the JSON with raw causes. No values were clipped, rescaled or replaced.", "",
             "## Every condition: direct paired ratios", "",
             "Cells list r0/r1/r2 candidate divided by baseline. Higher throughput is better; lower CPU/tails are better. A CPU cell with any unqualified pair has *. Absent roles are —.", "",
             "| Condition | TP | CPU/op | Read P99.9 | Write P99.9 | Read pair P99.9 | Write pair P99.9 |",
             "|---|---:|---:|---:|---:|---:|---:|"]
    for name, condition in derived.items():
        cells = []
        for metric in ("throughput", "cpu_per_call", "read.p999_ns", "write.p999_ns", "read_pair.p999_ns", "write_pair.p999_ns"):
            vals = condition["metrics"].get(metric)
            cells.append((ratio(vals["ratio"]) + (" *" if metric == "cpu_per_call" and not all(condition["cpu_pairs_qualified"]) else "")) if vals else "—")
        lines.append("| " + name + " | " + " | ".join(cells) + " |")
    lines += ["", "## Metrics adverse in all three repetitions", "",
              "Zero-read-pair controls execute identical ordinary paths; variation there cannot be assigned to executing read_many. Adverse roles in real read-pair mixtures still constrain adoption.", ""]
    for item in adverse:
        lines.append(f"- {item['condition']} / {item['metric']}: {ratio(item['ratios'])}" +
                     ("; CPU pair qualifications: " + str(item["raw_cpu_pairs_qualified"]) if "raw_cpu_pairs_qualified" in item else ""))
    if not adverse:
        lines.append("None in all three repetitions. Individual adverse repetitions remain in the complete tables.")
    lines += ["", "## Trace and interpretation limits", "",
              f"Every formal mode/pass phase's worker digests were compared. Independent Python reconstruction covered {small['unique_rebuilt_small_traces']} unique 1,000-call admission traces and {small['recorded_worker_phase_digests']} recorded worker-phase digests across {small['admission_processes']} admissions. No four-million-call trace or engine work was replayed.", "",
              "RandomState processes share input traces but not a hash seed or physical routing. Stable DefaultHasher results describe that explicit configuration. Complete histogram arithmetic does not remove shared-guest scheduling variation or establish sustained service latency. Recorded full-payload oracle success is separate from arbitrary-history linearizability.", "",
              "Author summary/CSV repeat values, ranges, directions and CPU flags match the raw recomputation. The author's CPU summary ratios remain raw observations when a pair is unqualified and cannot establish a qualified CPU adoption claim.", ""]
    (HERE / "audit/NUMERIC_REVIEW.md").write_text("\n".join(lines))
    print(json.dumps({"passed": True, "totals": totals,
                      "cpu_qualified_measurements": result["cpu_qualified_measurements"],
                      "all_three_adverse_metrics": len(adverse),
                      "all_three_improved_metrics": len(improved)}, indent=2))


if __name__ == "__main__":
    os.sched_setaffinity(0, {8})
    with open("/tmp/nazo-state-round5-timing.lock", "a+b") as lock:
        fcntl.flock(lock.fileno(), fcntl.LOCK_EX)
        review()
