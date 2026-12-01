"""Run matched #73 open-load controls. Takes an ELF, a new CSV, and five allowed CPU IDs."""
import argparse
import csv
import fcntl
import hashlib
import json
import math
import os
from pathlib import Path
import subprocess


def quantiles(hist, n):
    assert hist["samples"] == n and hist["p999_enough_samples"]
    bins = hist["recorded_buckets"]
    assert sum(count for _, count in bins) == n
    result = {}
    for name, percent in (("p95", 95), ("p99", 99), ("p999", 99.9)):
        threshold = math.ceil(n * percent / 100)
        count = 0
        for value, increment in bins:
            count += increment
            if count >= threshold:
                assert hist[f"{name}_ns"] == value
                break
        result[name] = value
    return result


def measure(binary, cpus, engine, rate, rep, fence):
    workers, aux = cpus[:4], cpus[4]
    env = os.environ.copy()
    env.pop("CAUSAL_WARM_FENCE", None)
    if fence:
        env["CAUSAL_WARM_FENCE"] = "1"
    env["CAUSAL_AUX"] = str(aux)
    cmd = ["taskset", "-c", ",".join(map(str, cpus)), str(binary), "--engine", engine,
           "--work", "mixed20", "--keys", "8192", "--value-bytes", "64", "--shards", "256",
           "--workers", "4", "--worker-cpus", ",".join(map(str, workers)), "--hot-percent", "0",
           "--spin-ns", "0", "--seed", str(0x7130 + rep), "--rate", str(rate),
           "--warmup-ms", "1000", "--duration-ms", "1800"]
    output = subprocess.check_output(cmd, env=env, timeout=55)
    r = json.loads(output)
    m = r["metrics"]
    n = r["expected_offered"]
    assert r["semantic_checks_pass"] and r["fenced"] == fence
    assert m["offered"] == m["completed"] == n == rate * 18 // 10
    assert r["warmup_errors"] == r["final_payload_errors"] == m["errors"] == 0
    assert m["reads"] + m["writes"] == n
    b = r["cpu_sample_brackets"]
    warm = r["warmup_backlog_ns"]
    if fence:
        assert warm == 0 and r["arrival_shift_ns"] > 0
        assert b["process_before"]["end_ns"] <= 0 and b["server_before"]["end_ns"] <= 0
        qualified = b["process_before"]["start_ns"] >= -1_000_000
    else:
        qualified = warm == 0 and r["cpu_snapshot_late_ns"] <= 1_000_000
    assert r["cpu_accounting_qualified"] == qualified
    row = dict(rep=rep, seed=0x7130 + rep, rate=rate, fence=int(fence), engine=engine, reads=m["reads"],
               writes=m["writes"], offered=n, in_deadline=m["completed_within_measurement_deadline"],
               qualified=int(qualified), cpu_ns_raw=r["process"]["cpu_ns"], worker_cpu_ns=r["cohort_worker_cpu_ns"],
               nominal_backlog_ns=r["nominal_warmup_backlog_ns"], warm_backlog_ns=warm,
               shift_ns=r["arrival_shift_ns"], snapshot_late_ns=r["cpu_snapshot_late_ns"],
               process_before_start_ns=b["process_before"]["start_ns"],
               process_before_end_ns=b["process_before"]["end_ns"], server_before_end_ns=b["server_before"]["end_ns"],
               request_drain_ns=r["request_drain_ns"], completed_s=r["completed_ops_per_second_including_drain"],
               errors=m["errors"], raw_sha256=hashlib.sha256(output).hexdigest())
    for endpoint in ("before", "after"):
        for key in ("rss_kib", "pss_kib"):
            val = r[f"memory_{endpoint}"][key]
            assert val > 0
            row[f"{endpoint}_{key}"] = val
    for prefix, name in (("api", "start_to_finish"), ("queue", "arrival_to_start"), ("e2e", "arrival_to_finish")):
        for quantile, ns in quantiles(m[name], n).items():
            row[f"{prefix}_{quantile}_ns"] = ns
    return row


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("binary", type=Path)
    p.add_argument("output", type=Path)
    p.add_argument("--cpus", required=True)
    p.add_argument("--lock", default="/tmp/nazo-state-round5-timing.lock")
    args = p.parse_args()
    cpus = list(map(int, args.cpus.split(",")))
    assert len(set(cpus)) == len(cpus) == 5 and set(cpus) <= os.sched_getaffinity(0)
    orders = [("nazo", "kevy", "noop"), ("noop", "kevy", "nazo"), ("kevy", "nazo", "noop")]
    with args.output.open("x", newline="") as csv_out, open(args.lock, "a") as lock:
        writer = None
        for rep, engines in enumerate(orders):
            for rate in ((200000, 60000) if rep % 2 == 0 else (60000, 200000)):
                for fence in ((True, False) if rep % 2 == 0 else (False, True)):
                    fcntl.flock(lock, fcntl.LOCK_EX)
                    try:
                        for engine in engines:
                            row = measure(args.binary.resolve(), cpus, engine, rate, rep, fence)
                            if writer is None:
                                writer = csv.DictWriter(csv_out, fieldnames=list(row), lineterminator="\n")
                                writer.writeheader()
                            writer.writerow(row)
                            csv_out.flush()
                            print(rep, rate, fence, engine, row["qualified"], flush=True)
                    finally:
                        fcntl.flock(lock, fcntl.LOCK_UN)


if __name__ == "__main__":
    main()
