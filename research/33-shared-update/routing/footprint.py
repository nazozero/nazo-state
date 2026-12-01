#!/usr/bin/env python3
"""Observed 64-byte line grouping for resident i64 value addresses and shard locks."""
import collections
import csv
import json
import sys
from pathlib import Path

raw = Path(sys.argv[1])
rows = []
for f in sorted(raw.glob("plain-*-nazo-0.jsonl")):
    results = [json.loads(s) for s in f.read_text().splitlines()]
    first = results[0]
    receipt = first["placement_receipt"]
    locations = {key: addr for keys, addrs in zip(first["resident_keys_u64"], receipt["resident_value_addresses"])
                 for key, addr in zip(keys, addrs)}
    cases = {r["case"]:r for r in results}
    private = cases["four-private"]
    lines = collections.Counter(locations[k] // 64 for k in private["active_keys_u64"])
    rows.append(dict(seed=private["seed"], distinct_locks_64B=len({a//64 for a in receipt["actual_lock_addresses"]}),
                     distinct_i64_lines=len(lines), max_i64s_per_line=max(lines.values()),
                     private_over_owned_ops=private["ops_s"]/cases["four-owned"]["ops_s"]))
with Path(sys.argv[2]).open("w",newline="") as f:
    w=csv.DictWriter(f,list(rows[0]))
    w.writeheader()
    w.writerows(rows)
