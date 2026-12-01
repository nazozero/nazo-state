"""Verify work, both binary bindings, pair order, WAL and exact raw sample quantiles."""
import hashlib
import json
import math
from pathlib import Path
import statistics
import sys

root = Path(sys.argv[1])
plan = json.loads((root / "formal-plan.json").read_text())
summary = json.loads((root / "summary.json").read_text())
assert len(plan["pairs"]) == 6 and plan["per_arm_n"] == 8192
assert plan["source"] == ["ce9613752e4dcde5eaca050302e612e53300a7e2",
                          "89df60b57653f0ac139e5770e752e524cf85a49d"]
rows = []
for pair, order in enumerate(plan["pairs"], 1):
    assert order == (["baseline", "candidate"] if pair % 2 else ["candidate", "baseline"])
    group = {}
    for arm in order:
        row = json.loads((root / f"formal-{pair:02d}-{arm}.json").read_text())
        assert row["sha"] == plan["source"][0 if arm == "baseline" else 1]
        assert row["server_elf_sha256"] == plan["elf_sha256"][arm]
        assert (row["mode"], row["pair"], row["arm"]) == ("formal", pair, arm)
        assert row["seed_roundtrip"] and row["live_readback"] and row["reopened_readback"]
        assert row["acknowledged"] == row["operations"] == plan["per_arm_n"]
        assert row["server_cpu_ns"] > 0 and row["client_cpu_ns"] > 0
        assert row["seed_and_sequence_crc_wal"]["frames"] == row["operations"] + 1
        assert row["seed_and_sequence_crc_wal"]["bytes"] == (row["operations"] + 1) * 96 + 8
        ledger = (root / row["ledger"]).read_bytes()
        assert hashlib.sha256(ledger).hexdigest() == row["ledger_sha256"]
        times = sorted(map(int, ledger.splitlines()))
        assert len(times) == row["operations"] and times[0] > 0
        assert sum(times) <= row["wall_ns"] and row["max_ns"] == times[-1]
        for p in (50, 95, 99):
            assert times[math.ceil(p / 100 * len(times)) - 1] == row[f"p{p}_ns"]
        assert row["p999_ns"] is None
        group[arm] = row
    assert group[order[0]]["completed_utc"] < group[order[1]]["completed_utc"]
    rows.append(group)
assert len({arm["seed_and_sequence_crc_wal"]["sha256"] for group in rows for arm in group.values()}) == 1
for metric, record in summary.items():
    def extract(row):
        if metric == "ops_per_sec":
            return row["operations"] * 1e9 / row["wall_ns"]
        if metric.endswith("cpu_ns_per_op"):
            cpu = (row["server_cpu_ns"] + row["client_cpu_ns"]
                   if metric.startswith("total_") else row[metric.replace("_per_op", "")])
            return cpu / row["operations"]
        obj = row
        for part in metric.split("."):
            obj = obj[part]
        return obj
    values = [extract(group["candidate"]) / extract(group["baseline"]) for group in rows]
    assert values == record["paired"]
    assert (min(values), statistics.median(values), max(values)) == (record["min"], record["median"], record["max"])
print("12 formal arms, 98,304 timed writes, full ordered latency ledgers, WAL bindings and all ratio medians match")
