"""Target only the new format's materialization and envelope costs."""
import csv
import json
import os
from pathlib import Path
import subprocess
import sys

root = Path(sys.argv[1]).resolve()
same_elf = sys.argv[2:] == ["--same-elf-ttl"]
if same_elf:
    arms = (("wal", "final", "nazo"), ("indexed", "final", "nazo_aof"))
    cases, rounds, operations, output = (("ttl", 4096),), 4, 512, "same-elf-ttl.csv"
else:
    assert not sys.argv[2:]
    arms = (("production", "production", "nazo"), ("v1", "v1", "nazo_aof"),
            ("final", "final", "nazo_aof"))
    cases = (("ttl", 4096), ("changing_write", 64), ("changing_write", 4096))
    rounds, operations, output = 3, 256, "pairs.csv"
cpus = ",".join(map(str, sorted(os.sched_getaffinity(0))[:4]))
with (root / output).open("x", newline="") as out:
    writer = None
    for work, size in cases:
        for r in range(rounds):
            rotate = r % len(arms)
            ordered = arms[rotate:] + arms[:rotate]
            for timing in (("throughput", "latency") if r % 2 == 0 else ("latency", "throughput")):
                for arm, driver, engine in ordered:
                    options = [
                        str(root / f"driver-{driver}"), "--engine", engine, "--threads", "4",
                        "--work", work, "--payload", str(size), "--keys", "256",
                        "--operations", str(operations), "--seed", str(913660 + r),
                        "--pass", timing, "--stop-mode", "fixed", "--cpus", cpus,
                        "--directory", str(root / f"{work}-{size}-{r}-{timing}-{arm}"),
                    ]
                    result = subprocess.run(options, check=True, text=True, capture_output=True, timeout=90)
                    f = json.loads(result.stdout)
                    assert f["operations"] == 4 * operations
                    assert f["oracle"]["recovered_full_payload_keys"] == 256
                    m = f["sampled_peak"]
                    w = f["roles"]["write"]["api"]
                    row = dict(work=work, bytes=size, round=r+1, arm=arm, timing=timing,
                               ops_s=f["ops_s"], cpu_ns_op=f["cpu_ns_op"],
                               rss_kib=m["rss_kib"], pss_kib=m["pss_kib"],
                               p95_ns=w["p95_ns"], p99_ns=w["p99_ns"],
                               reopen_ns=f["recovery_ns"], files_bytes=f["wal_bytes"])
                    if writer is None:
                        writer = csv.DictWriter(out, fieldnames=row)
                        writer.writeheader()
                    writer.writerow(row)
                    out.flush()
