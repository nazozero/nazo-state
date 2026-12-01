"""Summarize the untouched per-process receipts. Run with Python 3.11+."""
import json
from pathlib import Path
from statistics import median

root = Path(__file__).with_name("fixed-r2")
plan = json.loads((root / "plan.json").read_text())
phases = ["empty", "prefill", "after_warmup", "half", "empty_after_del",
          "after_full_nil_oracle", "idle", "post_control", "refilled", "peers_closed"]
cells = {}
for rep, order in enumerate(plan["plan"], 1):
    assert sorted(order) == ["off", "passive", "trim"]
    for arm in order:
        row = json.loads((root / f"{rep}-{arm}.json").read_text())
        assert (row["rep"], row["arm"]) == (rep, arm)
        assert row["confirmed_double_del"] == 104096 and row["exited"]
        assert row["verified_nil"] == row["refill_set_replies"] == 208192
        assert [r["phase"] for r in row["phases"]] == phases
        cells.setdefault(arm, []).append({r["phase"]: r for r in row["phases"]})

for arm in ("off", "passive", "trim"):
    group = cells[arm]
    print(arm, "PSS MiB", [round(median(r[p]["Pss_kib"] for r in group)/1024, 3) for p in phases])
    print("paired release MiB", [(r["idle"]["Pss_kib"] - r["post_control"]["Pss_kib"])/1024 for r in group])
    print("refill CPU ms", [round((r["refilled"]["sched_cpu_ns"] - r["post_control"]["sched_cpu_ns"])/1e6, 2) for r in group])
    if arm != "off":
        for r in group:
            assert r["post_control"]["trim_return"] == (1 if arm == "trim" else -1)
        for p in ["prefill", "half", "empty_after_del", "idle", "post_control"]:
            print(p, "arena/used/free/mmap MiB", [round(median(r[p][f] for r in group)/2**20, 3)
                  for f in ["arena", "uordblks", "fordblks", "hblkhd"]], "probe CPU us",
                  round(median(r[p]["observer_cpu_ns"] for r in group)/1000, 2))
