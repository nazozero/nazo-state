#!/usr/bin/env python3
"""Finite API/oracle qualification; these short timings are not performance data."""
import argparse
import hashlib
import json
import math
from pathlib import Path
import subprocess
import time

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]

def sha(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()

def source_map():
    paths = [ROOT / "Cargo.toml", ROOT / "Cargo.lock", HERE / "Cargo.toml", HERE / "Cargo.lock"]
    paths += sorted((ROOT / "src").glob("*.rs")) + sorted((HERE / "src").glob("*.rs"))
    paths += [ROOT / "benchmarks/src/kevy_reference.rs", ROOT / "benchmarks/src/resources.rs",
              HERE.parent / "audit/control_store.rs", ROOT / "research/42-baseline-round7/baseline_store.rs"]
    return {str(p.relative_to(ROOT)): sha(p) for p in paths}

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--binary", type=Path, required=True)
    ap.add_argument("--redis", type=Path, required=True)
    ap.add_argument("--valkey", type=Path, required=True)
    ap.add_argument("--data-root", type=Path, required=True)
    ap.add_argument("--output", type=Path, required=True)
    a = ap.parse_args()
    if a.output.exists():
        raise SystemExit("use a fresh qualification output")
    servers = {k: getattr(a, k).resolve() for k in ("redis", "valkey")}
    inputs = source_map()
    binaries = {"benchmark": sha(a.binary), **{k: sha(p) for k, p in servers.items()}}
    cases = []
    for engine in ("baseline", "f7", "nazo", "kevy", "redis", "valkey"):
        for workload in ("read", "miss", "write", "changing_write", "mixed50", "ttl_read", "churn", "tx2"):
            cases.append(dict(engine=engine, workload=workload, mode="memory", pipeline=1))
    for engine in ("nazo", "kevy", "redis", "valkey"):
        for workload in ("write", "changing_write"):
            cases.append(dict(engine=engine, workload=workload, mode="durable", pipeline=1))
    for engine in ("redis", "valkey"):
        for workload in ("read", "write"):
            cases.append(dict(engine=engine, workload=workload, mode="memory", pipeline=32))
    for engine in ("nazo", "kevy", "redis", "valkey"):
        cases.append(dict(engine=engine, workload="read", mode="memory", pipeline=1, pass_kind="latency"))
    result = {"scope": "bounded correctness qualification; no performance inference", "input_sources": inputs,
              "binary_sha256": binaries, "script_sha256": sha(__file__), "expected_cases": len(cases), "cases": []}
    a.output.parent.mkdir(parents=True, exist_ok=True)
    for case in cases:
        assert source_map() == inputs, "source changed during qualification"
        assert sha(a.binary) == binaries["benchmark"], "executable changed during qualification"
        args = [str(a.binary.resolve()), "--engine", case["engine"], "--workload", case["workload"],
                "--mode", case["mode"], "--pipeline", str(case["pipeline"]), "--pass", case.get("pass_kind", "verify"),
                "--threads", "4", "--shards", "16", "--keys", "128", "--payload", "64",
                "--seconds", "0.02", "--warmup", "0.01", "--maintenance-ms", "1",
                "--directory", str(a.data_root.resolve())]
        if case["engine"] in servers:
            args += ["--server", str(servers[case["engine"]])]
        started = time.monotonic()
        child = subprocess.run(args, cwd=ROOT, text=True, capture_output=True, timeout=45)
        row = {"case": case, "argv": args, "exit": child.returncode,
               "elapsed_check_seconds": time.monotonic() - started, "stderr": child.stderr}
        if child.returncode == 0:
            report = json.loads(child.stdout)
            r, m = report["result"], report["result"]["measurement"]
            assert r["oracle"]["passed"] is True and r["oracle"]["verified_keys"] == 128
            assert m["errors"] == 0 and m["operations"] > 0
            buckets = m["latency_hdr"]["recorded_buckets"]
            samples = m["latency"]["samples"]
            assert sum(count for upper, count in buckets) == samples
            for q, field in ((0.95, "p95_ns"), (0.99, "p99_ns"), (0.999, "p999_raw_ns")):
                target = max(1, math.ceil(samples*q))
                cumulative, quantile = 0, 0
                for upper, count in buckets:
                    cumulative += count
                    if cumulative >= target:
                        quantile = upper
                        break
                assert quantile == m["latency"][field], (field, quantile, m["latency"][field])
            assert sum(m[k] for k in ("read_operations", "write_operations", "churn_pairs", "transactions")) == m["operations"]
            assert sorted(w["worker_id"] for w in m["workers"]) == [0, 1, 2, 3]
            assert sum(w["operations"] for w in m["workers"]) == m["operations"]
            if case["mode"] == "durable":
                assert r["clean_reopen_oracle"]["passed"] is True
            if case["workload"] in ("ttl_read", "churn") and case["engine"] not in servers:
                assert m["maintenance_calls"] > 0
                assert m["maintenance_completion_seconds"] <= m["elapsed_seconds"]
            row.update(oracle=r["oracle"], clean_reopen_oracle=r.get("clean_reopen_oracle"),
                       effective_configuration=r["effective_configuration"], operations=m["operations"],
                       actual_mix={k: m[k] for k in ("read_operations", "write_operations", "churn_pairs", "transactions")},
                       maintenance_calls=m["maintenance_calls"], hdr_bucket_quantiles_recomputed=True, latency_samples=samples)
        else:
            row["stdout"] = child.stdout
        result["cases"].append(row)
        result["all_passed"] = len(result["cases"]) == len(cases) and all(r["exit"] == 0 for r in result["cases"])
        a.output.write_text(json.dumps(result, indent=2) + "\n")
        print(case["engine"], case["workload"], case["mode"], case["pipeline"], "OK" if child.returncode == 0 else "FAILED", flush=True)
        if child.returncode:
            raise SystemExit(child.returncode)
    assert source_map() == inputs
    print(json.dumps({"all_passed": result["all_passed"], "cases": len(cases)}))

if __name__ == "__main__":
    main()
