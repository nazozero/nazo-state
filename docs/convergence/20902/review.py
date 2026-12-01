#!/usr/bin/env python3
"""Recompute the combined comparison from per-process observations. Standard library only."""
import argparse
import csv
import hashlib
import json
import statistics
from collections import defaultdict
from pathlib import Path


def read(path):
    return json.loads(path.read_bytes())


def jsonl(path):
    return [json.loads(line) for line in path.read_bytes().splitlines()]


def add(rows, cell, mode, rep, arm, values):
    for metric, value in values.items():
        if value is None:
            continue
        arms = rows[cell, mode, metric][rep]
        if arm in arms or value <= 0:
            raise ValueError(f"duplicate arm or nonpositive value: {cell}/{mode}/{rep}/{arm}/{metric}")
        arms[arm] = value


def load_native(rows, path):
    data = jsonl(path)
    assert len(data) == 36
    counts = {"get": (25000000, 523776), "update": (25000000, 25523776), "tx2": (5000000, 10523776)}
    for r in data:
        n = r["n"]
        assert (n, r["checksum"]) == counts[r["operation"]]
        add(rows, "native_" + r["operation"], "loop", r["round"], r["arm"],
            {"ops_s": n * 1e9 / r["wall_ns"], "cpu_ns_op": r["cpu_ns"] / n})


def load_wire(rows, path):
    obs = jsonl(path / "rounds.jsonl")
    plan = read(path / "plan.json")
    assert len(plan["jobs"]) == len(obs) == 48
    verify_digest = hashlib.sha256((path / "plan.json").read_bytes()).hexdigest()
    for job, r in zip(plan["jobs"], obs, strict=True):
        assert all(r[k] == v for k, v in job.items())
        assert r["plan_sha256"] == verify_digest and r["correct"] and r["errors"] == r["returncode"] == 0
        assert r["server_elf_sha256"] == plan["servers"][r["arm"]]["elf_sha256"]
        data = (path / "raw" / (r["id"] + ".json")).read_bytes()
        assert hashlib.sha256(data).hexdigest() == r["raw_sha256"]
        m = json.loads(data)["result"]["measurement"]
        n = m["operations"]
        assert n == 114688 and r["verified_keys"] == 8192 and r["warmup_operations"] == 4096
        assert len(m["workers"]) == 1 and m["workers"][0]["operations"] == n and m["maintenance_calls"] == 0
        values = {"ops_s": n / m["workers"][0]["elapsed_seconds"],
                  "cpu_ns_op": (m["client_cpu_ns"] + m["server_cpu_ns"]) / n,
                  "server_cpu_ns_op": m["server_cpu_ns"] / n,
                  "client_cpu_ns_op": m["client_cpu_ns"] / n}
        for scope in ("total", "client", "server"):
            for metric in ("rss_kib", "pss_kib"):
                values[scope + "_" + metric] = r["memory_peaks"][scope][metric]
        role = "read" if r["cell"] == "get64" else "write"
        population = m[role + "_latency"]
        if r["pass_name"] == "latency":
            assert population == m["latency"] and population["samples"] == n >= 100000
            values.update({k: population[k] for k in ("p95_ns", "p99_ns", "p999_ns")})
        else:
            assert population["samples"] == 0
        add(rows, "memory_" + r["cell"], r["pass_name"], r["rep"], r["arm"], values)


def load_sync(rows, path):
    plan = read(path / "formal-plan.json")
    identity = set()
    for i, order in enumerate(plan["pairs"], 1):
        assert order == (["baseline", "candidate"] if i % 2 else ["candidate", "baseline"])
        for arm in order:
            r = read(path / f"formal-{i:02}-{arm}.json")
            n = r["operations"]
            assert r["arm"] == arm and r["pair"] == i and r["server_elf_sha256"] == plan["elf_sha256"][arm]
            assert r["acknowledged"] == n == plan["per_arm_n"]
            assert all(r[k] for k in ("seed_roundtrip", "live_readback", "reopened_readback"))
            wal = r["seed_and_sequence_crc_wal"]
            assert wal["frames"] == n + 1
            identity.add(wal["sha256"])
            values = {"ops_s": n * 1e9 / r["wall_ns"], "cpu_ns_op": (r["server_cpu_ns"] + r["client_cpu_ns"]) / n,
                      "server_cpu_ns_op": r["server_cpu_ns"] / n, "client_cpu_ns_op": r["client_cpu_ns"] / n}
            for k in ("rss_kib", "pss_kib"):
                values["total_" + k] = r["server_end"][k] + r["client_end"][k]
                for who in ("server", "client"):
                    values[who + "_" + k] = r[who + "_end"][k]
            for k in ("p95_ns", "p99_ns", "p999_ns"):
                values[k] = r[k]
            assert (values["p999_ns"] is not None) == (n >= 100000)
            add(rows, "sync_set64", "timed", i, arm, values)
    assert len(identity) == 1


def write_records(rows, stream):
    out = csv.writer(stream, lineterminator="\n")
    out.writerow(["cell", "observer", "metric", "median", "min", "max", "adverse_rounds",
                  "rounds_outside_review_bound", "median_outside_bound", "baseline_arm_median",
                  "candidate_arm_median", *(f"r{i}" for i in range(1, 7))])
    for (cell, mode, metric), by_rep in rows.items():
        assert set(by_rep) == set(range(1, 7))
        pairs = [by_rep[i] for i in range(1, 7)]
        ratios = [p["candidate"] / p["baseline"] for p in pairs]
        med = statistics.median(ratios)
        if metric == "ops_s":
            worse = lambda x: x < 1
            crosses = lambda x: x < .95
        else:
            limit = 1.10 if metric in {"p95_ns", "p99_ns", "p999_ns"} else 1.05
            worse = lambda x: x > 1
            crosses = lambda x: x > limit
        def rounds(predicate):
            return " ".join(str(i) for i, x in enumerate(ratios, 1) if predicate(x))
        out.writerow([cell, mode, metric, med, min(ratios), max(ratios), rounds(worse), rounds(crosses),
                      str(crosses(med)).lower(), *(statistics.median(p[a] for p in pairs)
                      for a in ("baseline", "candidate")), *ratios])


if __name__ == "__main__":
    import sys
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--native", required=True, type=Path, help="native-raw.jsonl")
    p.add_argument("--wire", required=True, type=Path, help="extracted wire plan, rounds and raw/ directory")
    p.add_argument("--sync", required=True, type=Path, help="extracted Sync plan and per-arm JSON directory")
    args = p.parse_args()
    records = defaultdict(lambda: defaultdict(dict))
    load_native(records, args.native)
    load_wire(records, args.wire)
    load_sync(records, args.sync)
    write_records(records, sys.stdout)
