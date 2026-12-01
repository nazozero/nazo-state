"""One fixed-rate public mixed transaction control; do not extrapolate to peak throughput."""
import argparse
import fcntl
import hashlib
import json
import math
from pathlib import Path
import shutil
import statistics
import subprocess

def sha(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()

p = argparse.ArgumentParser()
for arg in ("base", "scalar", "work", "out"):
    p.add_argument(arg, type=Path)
a = p.parse_args()
a.work = a.work.resolve()
a.out = a.out.resolve()
a.work.mkdir(exist_ok=False)
a.out.mkdir(exist_ok=False)
snap = a.work / "snapshot"
snap.mkdir()
ids = {}
with open("/tmp/nazo-state-round5-timing.lock", "a") as lock:
    fcntl.flock(lock, fcntl.LOCK_EX)
    for name, src in [("base", a.base), ("scalar", a.scalar)]:
        for d in ("src", "acceptance"):
            shutil.copytree(src / d, snap / d, dirs_exist_ok=True, ignore=shutil.ignore_patterns("target"))
        for f in ("Cargo.toml", "Cargo.lock", "rust-toolchain.toml"):
            shutil.copyfile(src / f, snap / f)
        (snap / "src/lib.rs").touch()
        (snap / "acceptance/open/main.rs").touch()
        cmd = ["cargo", "+1.100.0", "build", "--offline", "--locked", "--release",
               "--manifest-path", str(snap / "acceptance/Cargo.toml"), "--bin", "acceptance-open",
               "--target-dir", str(a.work / "target")]
        subprocess.run(cmd, check=True)
        shutil.copy(a.work / "target/release/acceptance-open", a.work / name)
        ids[name] = {"store_sha256":sha(snap / "src/store.rs"), "elf_sha256":sha(a.work / name),
                     "open_driver_sha256":sha(snap / "acceptance/open/main.rs")}
    assert ids["base"]["elf_sha256"] != ids["scalar"]["elf_sha256"]
    assert ids["base"]["open_driver_sha256"] == ids["scalar"]["open_driver_sha256"]
    (a.out / "build.json").write_text(json.dumps(ids, indent=2)+"\n")
    rows = []
    for r in range(5):
        for name in (("base", "scalar") if r % 2 == 0 else ("scalar", "base")):
            cmd = ["taskset","-c","0,1,2,3",str(a.work / name),"--engine","nazo","--work","tx20",
                   "--workers","4","--worker-cpus","0,1,2,3","--shards","256","--keys","65536",
                   "--value-bytes","64","--rate","250000","--duration-ms","3000","--warmup-ms","500",
                   "--spin-ns","0","--seed",str(42 + 17*r)]
            raw = a.work / f"{r}-{name}.json"
            with raw.open("wb") as f:
                subprocess.run(cmd, stdout=f, check=True, timeout=60)
            v = json.loads(raw.read_text())
            m = v["metrics"]
            assert v["semantic_checks_pass"] and not v["final_payload_errors"]
            assert m["completed"] == v["expected_offered"] == 750000 and m["errors"] == 0
            row = dict(round=r, engine=name, raw_sha256=sha(raw), oracle=v["semantic_checks_pass"],
                       completed=m["completed"], reads=m["reads"], tx=m["writes"],
                       ops_s=v["completed_ops_per_second_including_drain"],
                       cpu_ns_op=v["process_cpu_ns_per_completed"], cpu_qualified=v["cpu_accounting_qualified"],
                       before=v["memory_before"], after=v["memory_after"], drain_ns=v["request_drain_ns"])
            for role, source in (("all", m), ("read", m["read_latency"]), ("tx", m["write_latency"])):
                row[role] = {}
                for interval in ("start_to_finish", "arrival_to_start", "arrival_to_finish"):
                    h = source[interval]
                    bins = h["recorded_buckets"]
                    assert sum(n for _, n in bins) == h["samples"] >= 100000
                    for q, k in ((.95,"p95_ns"),(.99,"p99_ns"),(.999,"p999_ns")):
                        rank = math.ceil(q * h["samples"] - 1e-8)
                        total = 0
                        for bound, n in bins:
                            total += n
                            if total >= rank:
                                assert bound == h[k], (role, interval, k, bound, h[k])
                                break
                    row[role][interval] = {k:h[k] for k in ("samples","p95_ns","p99_ns","p999_ns")}
            rows.append(row)
            (a.out / "rows.json").write_text(json.dumps(rows,indent=2)+"\n")
    summary = {}
    for role in ("all","read","tx"):
        summary[role] = {}
        for interval in ("start_to_finish","arrival_to_start","arrival_to_finish"):
            summary[role][interval] = {}
            for k in ("p95_ns","p99_ns","p999_ns"):
                d = {(v["round"],v["engine"]):v[role][interval][k] for v in rows}
                ratios = [d[r,"scalar"] / d[r,"base"] for r in range(5)]
                summary[role][interval][k] = {"ratio":statistics.median(ratios),"min":min(ratios),"max":max(ratios),
                    "lower":sum(x<1 for x in ratios),"base":statistics.median(d[r,"base"] for r in range(5)),
                    "scalar":statistics.median(d[r,"scalar"] for r in range(5))}
    (a.out / "summary.json").write_text(json.dumps(summary,indent=2)+"\n")
