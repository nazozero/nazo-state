"""Cross-check a complete hosted study against the retained per-epoch files."""
import csv
import json
import statistics
import sys
from pathlib import Path

root = Path(sys.argv[1])

def read_csv(path):
    with path.open() as source:
        return list(csv.DictReader(source))

def span(samples, field):
    values = [int(row[field]) for row in samples]
    return [min(values), max(values)]

def quarter_medians(samples, field):
    values = [int(row[field]) for row in samples]
    n = max(1, len(values) // 4)
    return [statistics.median(values[:n]), statistics.median(values[-n:])]

result = {}
for mode in ("memory", "write", "sync"):
    panel = root / mode
    data = json.loads((panel / (mode + ".json")).read_text())
    rows = read_csv(panel / (mode + ".csv"))
    assert data["seconds"] >= 1800
    assert data["epochs"] == len(rows)
    assert list(range(len(rows))) == [int(row["epoch"]) for row in rows]
    assert {data["process"]} == {int(row["pid"]) for row in rows}
    assert data["natural_expiry_verified"] == len(rows) - 1
    assert data["data_commands"] == sum(int(row["commands"]) for row in rows)
    assert data["final_reopen"] == (mode != "memory")
    checkpoints = sum(int(row["epoch"]) % 8 == 0 for row in rows) if mode != "memory" else 0
    result[mode] = dict(seconds=data["seconds"], epochs=len(rows), checked_data_commands=data["data_commands"],
                        natural_expiries=data["natural_expiry_verified"], checkpoints=checkpoints,
                        final_reopen=data["final_reopen"], fd_range=span(rows, "fds"),
                        thread_range=span(rows, "threads"), pss_kib_range=span(rows,"pss_kib"),
                        first_and_last_quarter_median_pss_kib=quarter_medians(rows,"pss_kib"))
embedded = read_csv(root / "embedded-soak/samples.csv")
row = embedded[-1]
assert row["event"] == "verified" and float(row["elapsed_s"]) >= 1800
assert int(row["checked_ops"]) == sum(int(row[k]) for k in ["reads","updates","takes","refills"])
assert int(row["ttl_written"]) == int(row["ttl_expired_checked"])
result["embedded_soak"] = {k:int(row[k]) for k in ["checked_ops","checkpoints","barriers","reopens",
    "full_checks","ttl_expired_checked","cycled_keys","take_hits","refills_after_take"]}
result["embedded_soak"].update(seconds=float(row["elapsed_s"]), fd_range=span(embedded[1:],"fd_including_proc_dir"),
                               thread_range=span(embedded[1:],"threads"), pss_kib_range=span(embedded[1:],"pss_kib"))
print(json.dumps(result,indent=2))
