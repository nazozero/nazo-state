#!/usr/bin/env python3
"""Recompute every completed P10 count, clock and exact histogram from raw bytes."""
import csv
import gzip
import hashlib
import io
import json
import math
from pathlib import Path
import statistics

ROOT = Path(__file__).resolve().parent
ROLES = ["read", "write", "read_pair", "write_pair"]
CHECKS = 0


def require(value, message):
    global CHECKS
    CHECKS += 1
    if not value:
        raise AssertionError(message)


def check_window(window, label):
    times = [window[k] for k in ["outer_wall_before_ns", "inner_wall_before_ns",
                                "inner_wall_after_ns", "outer_wall_after_ns"]]
    require(times == sorted(times), f"{label}: nonmonotonic wall")
    require(window["cpu_after_ns"] >= window["cpu_before_ns"], f"{label}: CPU reversed")
    for field, start, end in [
        ("cpu_ns", "cpu_before_ns", "cpu_after_ns"),
        ("inner_wall_ns", "inner_wall_before_ns", "inner_wall_after_ns"),
        ("outer_wall_ns", "outer_wall_before_ns", "outer_wall_after_ns"),
    ]:
        require(window[field] == window[end] - window[start], f"{label}: incorrect {field}")


def percentile(hist, count, n, d):
    rank = (count * n + d - 1) // d
    total = 0
    for value, frequency in hist:
        total += frequency
        if total >= rank:
            return value
    raise AssertionError("histogram shorter than rank")


def verify_result(plan, receipt, raw, result):
    ident = plan["id"]
    require(receipt["state"] == "succeeded" and receipt["exit_code"] == 0, f"{ident}: unsuccessful")
    require(receipt["plan"] == plan, f"{ident}: wrong plan")
    require(hashlib.sha256(raw).hexdigest() == receipt["stdout_sha256"], f"{ident}: stdout changed")
    c = result["config"]
    for key, target in [("mode", "mode"), ("hash", "hash"), ("pass", "bench_pass"),
                        ("threads", "threads"), ("ops_per_thread", "ops"),
                        ("warmup_ops_per_thread", "warmup_ops"), ("percent", "percent"),
                        ("payload_bytes", "bytes"), ("shards", "shards"), ("seed", "seed")]:
        require(c[key] == plan[target], f"{ident}: mismatched {key}")
    require(result["oracle"]["passed"] is True, f"{ident}: failed oracle")
    require(result["oracle"]["verified_keys"] == plan["singles"] + 2 * plan["pairs"], f"{ident}: incomplete oracle")
    require(result["census"] is None, f"{ident}: instrumented timing")
    qualifications = []
    for phase, n in [("warmup", plan["warmup_ops"]), ("measurement", plan["ops"])]:
        data = result[phase]
        expected_calls = n * plan["threads"]
        expected_roles = [expected_calls // 100 * weight for weight in plan["percent"]]
        require(data["calls"] == expected_calls and data["role_counts"] == expected_roles, f"{ident}: incomplete {phase}")
        require(data["write_key_updates"] == expected_roles[1] + 2 * expected_roles[3], f"{ident}: wrong writes")
        process = data["process_window"]
        check_window(process, ident + phase)
        require(len(data["workers"]) == plan["threads"], f"{ident}: missing worker")
        worker_cpu = 0
        worker_ok = True
        for worker in data["workers"]:
            check_window(worker["window"], ident + phase + str(worker["id"]))
            require(worker["window"]["outer_wall_before_ns"] >= process["inner_wall_before_ns"], f"{ident}: uncovered worker start")
            require(worker["window"]["outer_wall_after_ns"] <= process["inner_wall_after_ns"], f"{ident}: uncovered worker end")
            require(worker["calls"] == n, f"{ident}: incomplete worker")
            require(worker["role_counts"] == [n // 100 * weight for weight in plan["percent"]], f"{ident}: worker role counts")
            valid = worker["window"]["cpu_ns"] <= worker["window"]["outer_wall_ns"]
            require(valid == worker["cpu_qualified"], f"{ident}: worker CPU flag")
            worker_ok &= valid
            worker_cpu += worker["window"]["cpu_ns"]
        process_ok = worker_cpu <= process["cpu_ns"] <= (plan["threads"] + 1) * process["outer_wall_ns"]
        require(worker_cpu == data["worker_cpu_sum_ns"], f"{ident}: CPU sum")
        require(data["process_cpu_qualified"] == process_ok, f"{ident}: process CPU flag")
        require(data["cpu_qualified"] == (worker_ok and process_ok), f"{ident}: combined CPU flag")
        for field, expected in [
            ("process_cpu_ns_per_call", process["cpu_ns"] / expected_calls),
            ("worker_cpu_ns_per_call", worker_cpu / expected_calls),
            ("ops_per_second", expected_calls * 1e9 / process["inner_wall_ns"]),
        ]:
            require(math.isclose(data[field], expected, rel_tol=1e-12), f"{ident}: wrong {field}")
        qualifications.append(data["cpu_qualified"])
        for role, count in zip(ROLES, expected_roles):
            distribution = data["latency"][role]
            expected_samples = count if phase == "measurement" and plan["bench_pass"] == "latency" else 0
            require(distribution["samples"] == expected_samples, f"{ident}: role samples")
            hist = distribution["histogram"]
            require(sum(frequency for _, frequency in hist) == expected_samples, f"{ident}: histogram mass")
            require(all(frequency > 0 for _, frequency in hist), f"{ident}: invalid frequency")
            require(all(hist[i][0] < hist[i + 1][0] for i in range(len(hist) - 1)), f"{ident}: histogram ordering")
            if count and expected_samples:
                for field, numerator, denominator in [("p50_ns", 1, 2), ("p95_ns", 95, 100),
                                                      ("p99_ns", 99, 100), ("empirical_p999_ns", 999, 1000)]:
                    require(distribution[field] == percentile(hist, count, numerator, denominator), f"{ident}: incorrect {role} {field}")
                expected_p999 = percentile(hist, count, 999, 1000) if count >= 100_000 else None
                require(distribution["p999_ns"] == expected_p999, f"{ident}: P99.9 qualification")
                require(distribution["max_ns"] == hist[-1][0], f"{ident}: max")
            else:
                require(all(distribution[field] is None for field in ["p50_ns", "p95_ns", "p99_ns", "p999_ns"]), f"{ident}: empty quantiles")
    return qualifications


def describe(values):
    return {"median": statistics.median(values), "min": min(values), "max": max(values), "values": values}


def main():
    plan = json.loads((ROOT / "plan.json").read_text())
    rows = {}
    unqualified = []
    samples = calls = warmups = 0
    for row in plan:
        receipt = json.loads((ROOT / "results/attempts" / (row["id"] + ".json")).read_text())
        raw = gzip.decompress((ROOT / "results/raw" / (row["id"] + ".stdout.gz")).read_bytes())
        stderr = gzip.decompress((ROOT / "results/raw" / (row["id"] + ".stderr.gz")).read_bytes())
        require(hashlib.sha256(stderr).hexdigest() == receipt["stderr_sha256"], "stderr hash")
        result = json.loads(raw)
        qualifications = verify_result(row, receipt, raw, result)
        if not all(qualifications):
            unqualified.append({"id": row["id"], "warmup": qualifications[0], "measurement": qualifications[1]})
        for phase in ["warmup", "measurement"]:
            for distribution in result[phase]["latency"].values():
                distribution.pop("histogram", None)
        rows[row["id"]] = result
        calls += result["measurement"]["calls"]
        warmups += result["warmup"]["calls"]
        samples += sum(distribution["samples"] for distribution in result["measurement"]["latency"].values())
    conditions = sorted({row["name"] for row in plan})
    paired = []
    summaries = []
    for condition in conditions:
        metrics = {"throughput": [], "cpu_per_call": []}
        for role in ROLES:
            for quantile in ["p95_ns", "p99_ns", "p999_ns"]:
                metrics[role + "." + quantile] = []
        absolute = {metric: {"baseline": [], "candidate": []} for metric in metrics}
        qualified = {metric: [] for metric in metrics}
        for repeat in range(3):
            pair_rows = {}
            for bench_pass in ["throughput", "latency"]:
                for mode in ["baseline_keep", "candidate_shared"]:
                    identity = f"r{repeat}-{condition}-{bench_pass}-{mode}"
                    pair_rows[bench_pass, mode] = rows[identity]
                baseline, candidate = (pair_rows[bench_pass, mode] for mode in ["baseline_keep", "candidate_shared"])
                for phase in ["warmup", "measurement"]:
                    a = [worker["trace_digest_u64"] for worker in baseline[phase]["workers"]]
                    b = [worker["trace_digest_u64"] for worker in candidate[phase]["workers"]]
                    require(a == b, f"{condition}: different trace")
                for metric in metrics:
                    if bench_pass == "throughput":
                        field = {"throughput": "ops_per_second", "cpu_per_call": "process_cpu_ns_per_call"}.get(metric)
                        if field is None:
                            continue
                        av, bv = baseline["measurement"][field], candidate["measurement"][field]
                    else:
                        if "." not in metric:
                            continue
                        role, field = metric.split(".")
                        av, bv = (value["measurement"]["latency"][role][field] for value in [baseline, candidate])
                        if av is None or bv is None:
                            continue
                    ratio = bv / av
                    admissible = metric != "cpu_per_call" or (
                        baseline["measurement"]["cpu_qualified"]
                        and candidate["measurement"]["cpu_qualified"]
                    )
                    metrics[metric].append(ratio)
                    qualified[metric].append((repeat, admissible))
                    absolute[metric]["baseline"].append(av)
                    absolute[metric]["candidate"].append(bv)
                    paired.append({"condition": condition, "repeat": repeat, "metric": metric,
                                   "baseline": av, "candidate": bv, "candidate_over_baseline": ratio,
                                   "qualified": admissible})
        summary = {"condition": condition, "metrics": {}}
        for metric, ratios in metrics.items():
            if not ratios:
                continue
            summary["metrics"][metric] = {
                "ratio": describe(ratios),
                "baseline": describe(absolute[metric]["baseline"]),
                "candidate": describe(absolute[metric]["candidate"]),
                "candidate_better": sum(value > 1 if metric == "throughput" else value < 1 for value in ratios),
                "candidate_worse": sum(value < 1 if metric == "throughput" else value > 1 for value in ratios),
                "qualified_pairs": sum(valid for _, valid in qualified[metric]),
                "unqualified_repeats": [repeat for repeat, valid in qualified[metric] if not valid],
            }
        summaries.append(summary)
    destination = ROOT / "results/processed"
    destination.mkdir(exist_ok=True)
    audit = {"checks": CHECKS, "processes": len(plan), "measured_calls": calls,
             "warmup_calls": warmups, "latency_samples": samples,
             "unqualified_cpu": unqualified, "conditions": summaries}
    (destination / "summary.json").write_text(json.dumps(audit, indent=2) + "\n")
    stream = io.StringIO()
    writer = csv.DictWriter(stream, fieldnames=list(paired[0]))
    writer.writeheader()
    writer.writerows(paired)
    (destination / "paired.csv").write_text(stream.getvalue())
    lines = ["# All P10 paired results", "", f"{len(plan)} processes; {calls:,} measured calls; {samples:,} exact latency samples.",
             "Ratios are candidate / baseline within each repetition. Throughput: higher is better. CPU and tails: lower is better.",
             "All raw ratios are retained, including unqualified CPU observations. A CPU pair is qualified only when both measured clock windows pass; unqualified values cannot support adoption. Warmup qualification is listed separately in summary.json.", ""]
    for summary in summaries:
        lines.extend(["## " + summary["condition"], "", "| Metric | Baseline median [min, max] | Candidate median [min, max] | Ratio median [min, max] | Better / worse | Qualified pairs |", "|---|---:|---:|---:|---:|---:|"])
        for metric, values in summary["metrics"].items():
            cells = []
            for key in ["baseline", "candidate", "ratio"]:
                item = values[key]
                cells.append(f"{item['median']:.6g} [{item['min']:.6g}, {item['max']:.6g}]")
            lines.append(f"| {metric} | {' | '.join(cells)} | {values['candidate_better']} / {values['candidate_worse']} | {values['qualified_pairs']}/{len(values['ratio']['values'])} |")
        lines.append("")
    (destination / "TABLES.md").write_text("\n".join(lines) + "\n")
    print(json.dumps({key: value for key, value in audit.items() if key != "conditions"}, indent=2))


if __name__ == "__main__":
    main()
