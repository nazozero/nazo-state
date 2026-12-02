"""Fixed-work paired screen of public native APIs; run on Linux."""
import argparse
import csv
import json
import os
import random
import secrets
import subprocess
from pathlib import Path


ARMS = (
    ("Nazo WAL", "nazo"),
    ("Nazo four WAL V3", "nazo_parallel"),
    ("Nazo command AOF", "nazo_aof"),
    ("Nazo four command AOF", "nazo_parallel_aof"),
    ("Nazo COW redb", "nazo_cow"),
    ("Nazo COW redb batched", "nazo_cow_batched"),
    ("Kevy AOF 7.0.0", "kevy"),
)
CASES = (
    ("write-4x4096", 4, 4096, "changing_write"),
    ("write-4x64", 4, 64, "changing_write"),
    ("write-1x4096", 1, 4096, "changing_write"),
    ("mixed-4x4096", 4, 4096, "mixed20"),
    ("transaction-4x4096", 4, 4096, "mixed_tx"),
    ("ttl-4x4096", 4, 4096, "ttl"),
    ("ttl-4x64", 4, 64, "ttl"),
)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--rounds", type=int, default=5)
    parser.add_argument("--operations", type=int, default=256)
    parser.add_argument("--keys", type=int, default=512)
    parser.add_argument("--seed", type=int)
    parser.add_argument("--cases", nargs="+", choices=[case[0] for case in CASES], required=True)
    parser.add_argument("--arms", nargs="+", choices=[arm[1] for arm in ARMS])
    args = parser.parse_args()
    root = args.root.resolve()
    cpus = sorted(os.sched_getaffinity(0))
    seed = secrets.randbits(64) if args.seed is None else args.seed
    rng = random.Random(seed)
    base = [arm for arm in ARMS if args.arms is None or arm[1] in args.arms]
    rng.shuffle(base)
    args.output.parent.mkdir(parents=True, exist_ok=True)
    with args.output.open("x", newline="") as out:
        writer = None
        for case, threads, size, work in CASES:
            if case not in args.cases:
                continue
            eligible = [arm for arm in base if work != "mixed_tx" or arm[1] != "kevy"]
            for r in range(args.rounds):
                fixture = rng.getrandbits(64)
                rotation = r % len(eligible)
                arms = eligible[rotation:] + eligible[:rotation]
                passes = ("latency", "throughput") if r % 2 else ("throughput", "latency")
                for run_pass in passes:
                    for order, (arm, engine) in enumerate(arms):
                        db = root / f"db-{args.output.stem}-{case}-{r}-{run_pass}-{order}"
                        options = [
                            str(root / "backends-driver"), "--engine", engine, "--threads", str(threads),
                            "--payload", str(size), "--work", work, "--pass", run_pass,
                            "--keys", str(args.keys), "--operations", str(args.operations),
                            "--seed", str(fixture), "--stop-mode", "fixed",
                            "--directory", str(db), "--cpus", ",".join(map(str, cpus[:threads])),
                        ]
                        result = subprocess.run(options, capture_output=True, text=True, timeout=120)
                        row = dict(case=case, arm=arm, seed=seed, fixture=fixture, round=r + 1,
                                   order=order + 1, run_pass=run_pass, cpus=",".join(map(str, cpus[:threads])),
                                   operations=0, checked=0, ops_s="", cpu_ns_op="", rss_kib="", pss_kib="",
                                   read_n="", read_p95_ns="", read_p99_ns="", read_p999_ns="",
                                   write_n="", write_p95_ns="", write_p99_ns="", write_p999_ns="",
                                   transaction_n="", transaction_p95_ns="", transaction_p99_ns="",
                                   transaction_p999_ns="", recovery_ns="", wal_bytes="", allocated_bytes="", drain_fraction="",
                                   error="")
                        if result.returncode:
                            row["error"] = (result.stderr or result.stdout)[:350]
                        else:
                            d = json.loads(result.stdout)
                            m = d["sampled_peak"]
                            row.update(operations=d["operations"], checked=d["oracle"]["recovered_full_payload_keys"],
                                       ops_s=d["ops_s"], cpu_ns_op=d["cpu_ns_op"], rss_kib=m["rss_kib"],
                                       pss_kib=m["pss_kib"], recovery_ns=d["recovery_ns"], wal_bytes=d["wal_bytes"],
                                       allocated_bytes=d.get("allocated_bytes", ""),
                                       drain_fraction=d["drain_tail_fraction"])
                            for role, quantiles in d["roles"].items():
                                latency = quantiles["api"]
                                row.update({f"{role}_n": latency["samples"],
                                            f"{role}_p95_ns": latency["p95_ns"],
                                            f"{role}_p99_ns": latency["p99_ns"],
                                            f"{role}_p999_ns": latency["p999_ns"]})
                        if writer is None:
                            writer = csv.DictWriter(out, fieldnames=list(row))
                            writer.writeheader()
                        writer.writerow(row)
                        out.flush()


if __name__ == "__main__":
    main()
