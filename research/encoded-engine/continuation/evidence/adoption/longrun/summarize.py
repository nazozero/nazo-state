"""Verify all sampling receipts and describe the resource history for each long-lived server."""
import csv
import json
import statistics
import sys
from pathlib import Path

root = Path(sys.argv[1])
summaries = []
for mode in ("memory", "write", "sync"):
    result = json.loads((root / f"{mode}.json").read_text())
    with (root / f"{mode}.csv").open() as f:
        rows = list(csv.DictReader(f))
    n = result["epochs"]
    assert len(rows) == n and [int(row["epoch"]) for row in rows] == list(range(n))
    assert len({row["pid"] for row in rows}) == 1
    assert all(int(row["pid"]) == result["process"] for row in rows)
    assert sum(int(row["commands"]) for row in rows) == result["data_commands"]
    assert result["natural_expiry_verified"] == n - 1
    assert result["final_reopen"] == (mode != "memory")
    times = [float(row["elapsed_s"]) for row in rows]
    assert all(b > a for a,b in zip(times,times[1:]))
    assert abs(times[-1] - result["seconds"]) < .000002 and times[-1] >= 1800
    # Wall-clock quarters, including the final sample even when it falls just over 1800 s.
    span = times[-1]
    quarters = [[], [], [], []]
    for t,row in zip(times,rows):
        quarters[min(3, int(4*t/span))].append(int(row["pss_kib"]))
    def field(name):
        return [int(row[name]) for row in rows]
    summaries.append({
        "mode":mode, "seconds":times[-1], "epochs":n, "data_commands":result["data_commands"],
        "natural_expirations_checked":n-1, "completed_checkpoints":0 if mode=="memory" else (n+7)//8,
        "pss_kib_quarter_medians":[statistics.median(q) for q in quarters],
        "pss_kib_min_max":[min(field("pss_kib")),max(field("pss_kib"))],
        "max_rss_hwm_kib":max(field("rss_high_kib")), "max_wal_snapshot_bytes":max(field("directory_bytes")),
        "fds_at_samples":sorted(set(field("fds"))), "threads_at_samples":sorted(set(field("threads"))),
        "final_live_keys":int(rows[-1]["live_keys"]), "final_live_value_bytes":int(rows[-1]["live_bytes"]),
        "verified_after_sigkill":result["final_reopen"],
    })
print(json.dumps(summaries, indent=2))
