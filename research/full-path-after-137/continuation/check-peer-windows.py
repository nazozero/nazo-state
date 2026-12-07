"""Compare two or more host_panel ZIP receipts with one independent reducer.

Usage: python3 check-peer-windows.py OUTPUT.csv INPUT.zip [INPUT.zip ...]
Each input produces its own paired ratios and absolute medians.
"""
import csv
import json
from pathlib import Path
from statistics import median
import sys
from zipfile import ZipFile


def inspect(path):
    with ZipFile(path) as archive:
        assert archive.testzip() is None
        rows = [json.loads(x) for x in archive.read("windows.jsonl").splitlines()]
        identity = json.loads(archive.read("windows.identity.json"))
        reference = archive.read("main.txt").decode().splitlines()[0]
        candidate = archive.read("candidate.txt").decode().splitlines()[0]
    assert reference == "73510f489343fdeea676553da01ef499e09e3566"
    assert identity["sha256"]["main"] != identity["sha256"]["candidate"]
    assert not set(identity["cpus"][0]) & set(identity["cpus"][1])
    counts = {"large": 128, "hot": 8192, "tail": 131072}
    panels = {}
    assert len(rows) == 264 and sum(r["ops"] for r in rows) == 6899712
    for r in rows:
        assert r.get("error") is None and r["samples"] == r["ops"] == counts[r["profile"]]
        assert r["seed"] == 751291 + r["round"]
        cells = panels.setdefault((r["profile"], r["command"]), {}).setdefault(r["engine"], {})
        assert r["round"] not in cells
        cells[r["round"]] = r
    metrics = {"ops_s": lambda r: 1e9 * r["ops"] / r["wall_ns"],
               "server_cpu_us_per_op": lambda r: r["server_cpu_ns"] / 1000 / r["ops"],
               "final_pss_kib": lambda r: r["server_pss_kib"],
               "p99_us": lambda r: r["sample_p99_ns"] / 1000,
               "p999_us": lambda r: r["sample_p999_ns"] / 1000}
    for (profile, command), arms in sorted(panels.items()):
        assert set(arms) == {"main", "candidate", "redis", "valkey"}
        assert all(set(arm) == set(range(1,7)) for arm in arms.values())
        for metric, fn in metrics.items():
            if metric.startswith("p9") and profile == "large": continue
            if metric == "p999_us" and profile == "hot": continue
            result = {"source":candidate,"host":identity["platform"][1],"profile":profile,
                      "command":command,"metric":metric}
            values = {name: [fn(cells[i]) for i in range(1,7)] for name,cells in arms.items()}
            for name, cells in values.items():
                result[name] = round(median(cells), 6)
            for other in ("main", "redis", "valkey"):
                paired = [b/a for a,b in zip(values[other],values["candidate"], strict=True)]
                result["candidate_over_"+other] = round(median(paired), 6)
                result["higher_than_"+other] = sum(v > 1 for v in paired)
            yield result


records = [record for zp in map(Path,sys.argv[2:]) for record in inspect(zp)]
with open(sys.argv[1], "w", newline="") as f:
    out = csv.DictWriter(f,fieldnames=records[0])
    out.writeheader()
    out.writerows(records)
