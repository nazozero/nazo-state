"""Audit all frozen windows and report paired changes without filtering or pooling."""
from collections import defaultdict
from pathlib import Path
from statistics import median
import csv
import hashlib
import json
import random
import subprocess
import sys

ROOT = Path(sys.argv[1]).resolve()
OUT = ROOT / "out"
REPORT = ROOT / "report"
REPORT.mkdir(exist_ok=True)
METRICS = ("qps", "cpu", "cores", "pss", "anon", "rss", "p50", "p95", "p99", "p999")
FIELDS = ("surface", "op", "n", "size", "batches")


def digest(data):
    return hashlib.sha256(data).hexdigest()


def write_csv(name, rows):
    with (REPORT / name).open("w", newline="") as file:
        writer = csv.DictWriter(file, fieldnames=list(rows[0]), lineterminator="\n")
        writer.writeheader()
        writer.writerows(rows)


def schedule(panel):
    if panel == "native":
        return [json.loads(line) for line in (OUT / "plan.txt").read_text().splitlines()]
    if panel == "short":
        cases = [(s, o, n, 64, 32768) for s in ("request", "commands") for o in ("get", "set", "mixed20") for n in (1, 4)]
    elif panel == "large":
        cases = [("commands", "set", n, size, count) for size, count in ((4096, 12288), (16384, 4096)) for n in (1, 4)]
        cases += [("request", "get", n, 4096, 12288) for n in (1, 4)]
    else:
        assert panel == "long"
        cases = [("commands", op, n, 0, 1024 if op != "retain" else 512) for n in (1, 4) for op in ("open", "ping", "retain")]
    rng = random.Random(158164655)
    result = []
    arms = ["pr", "self", "local"]
    for round_id in range(6):
        if round_id % 2 == 0:
            orders = {case: rng.sample(arms, len(arms)) for case in cases}
        for case in rng.sample(cases, len(cases)):
            for arm in orders[case][::-1] if round_id % 2 else orders[case]:
                result.append({"r": round_id, "arm": arm, "cell": dict(zip(FIELDS, case))})
    return result


frozen = json.loads((OUT / "frozen.json").read_text())
receipt = json.loads((ROOT / "build-receipt.json").read_text())
isolated = "isolation_confirmation" in frozen
resume = None if isolated else json.loads((OUT / "resume-receipt.json").read_text())
isolation = json.loads((OUT / "isolation.json").read_text()) if isolated else None
assert receipt["sha"] == frozen["source"] == "6b432b0065d52438a7c7817c4109a61039243807"
assert receipt["status"] == "passed" and (ROOT / "measure.rc").read_text().strip() == "0"
assert receipt["source"]["src"] == "62b78a87102668922caa8931913a56c25dae72ac"
assert receipt["source"]["crates"] == "fcc7210a99e7365674f78c4cbd0e719308cdb1e6"
for name, expected in frozen["hashes"].items():
    if not name.startswith("bin/"):
        assert digest((ROOT / name).read_bytes()) == expected, name
assert digest(subprocess.check_output([sys.executable, "-B", str(ROOT / "plan.py")])) == digest((OUT / "plan.txt").read_bytes())
if isolated:
    confirmation = frozen["isolation_confirmation"]
    assert digest((ROOT / "confirm.py").read_bytes()) == confirmation["controller_sha256"]
    assert digest((OUT / "plan.txt").read_bytes()) == confirmation["plan_sha256"]
    assert isolation["observations"] > 0 and not isolation["foreign"]
    assert isolation["ended"] > isolation["started"]
else:
    assert digest((OUT / "plan.txt").read_bytes()) == resume["original_plan_sha256"]
    assert digest((OUT / "native.jsonl").read_bytes().splitlines(keepends=True)[0]) == resume["preserved_prefix_sha256"]
    assert digest((ROOT / "resume.py").read_bytes()) == resume["resume_driver_sha256"]
    assert resume["parent_elf_sha256"] == frozen["hashes"]["bin/base/embedded-native"]
assert frozen["hashes"]["bin/base/embedded-native"] == frozen["hashes"]["bin/self/embedded-native"]
assert frozen["hashes"]["bin/sessions-pr-builtin"] == frozen["hashes"]["bin/sessions-self-builtin"] == frozen["hashes"]["bin/sessions-anchor-builtin"]
assert frozen["hashes"]["bin/life-pr-builtin"] == frozen["hashes"]["bin/life-self-builtin"] == frozen["hashes"]["bin/life-anchor-builtin"]

groups = defaultdict(dict)
counts = {}
for panel, count in frozen["windows"].items():
    data = [json.loads(line) for line in (OUT / (panel + ".jsonl")).read_text().splitlines()]
    expected = schedule(panel)
    assert len(data) == count == len(expected), panel
    counts[panel] = len(data)
    orders = defaultdict(list)
    for index, (row, planned) in enumerate(zip(data, expected, strict=True)):
        assert row["r"] == planned["r"] and row["arm"] == planned["arm"], (panel, index)
        assert all(row[key] == value for key, value in planned["cell"].items()), (panel, index)
        assert row["work"] == row["n"] * row["batches"] * 16
        assert row["cpu_ns"] > 0 and row["ns"] > 0
        assert abs(row["qps"] - row["work"] * 1e9 / row["ns"]) <= 1
        assert abs(row["cpu"] - row["cpu_ns"] / row["work"]) <= 0.000501
        assert 0 < row["p50"] <= row["p95"] <= row["p99"] <= row["p999"]
        if panel == "native":
            assert row["index"] == index and row["complete"]
            assert row["role"] == ("parent" if row["arm"] == "self" else row["arm"])
            assert row["steal_cpus"] == [144, 146, 148, 150]
            row.update(pss=row["Pss"], rss=row["Rss"], cores=row["cpu_ns"] / row["ns"])
        assert 0 < row["pss"] <= row["rss"] and 0 < row["anon"] <= row["pss"]
        key = (panel, *[row[field] for field in FIELDS])
        identity = (row["arm"], row["r"])
        assert identity not in groups[key]
        groups[key][identity] = row
        orders[(key, row["r"])].append(row["arm"])
    for (key, round_id), order in orders.items():
        assert order == orders[(key, round_id ^ 1)][::-1]
    assert set(row["r"] for row in data) == set(range(6))

absolute = []
pairs = []
for key, data in sorted(groups.items()):
    panel, surface, op, n, size, batches = key
    meta = dict(panel=panel, surface=surface, op=op, n=n, size=size, batches=batches)
    arms = ["base", "self", "pr", "local"] if panel == "native" else ["pr", "self", "local"]
    reference = "base" if panel == "native" else "pr"
    assert len(data) == len(arms) * 6
    for arm in arms:
        rows = [data[(arm, r)] for r in range(6)]
        absolute.append(dict(**meta, arm=arm, work=rows[0]["work"],
                             **{name: median(row[name] for row in rows) for name in METRICS},
                             runqueue_ns=median(row["runqueue_ns"] for row in rows),
                             timeslices=median(row["timeslices"] for row in rows)))
    comparisons = [("self", reference), ("local", reference)]
    if panel == "native":
        comparisons += [("pr", "base"), ("local", "pr")]
    for candidate, baseline in comparisons:
        for metric in METRICS:
            changes = [100 * (data[(candidate, r)][metric] / data[(baseline, r)][metric] - 1) for r in range(6)]
            aa = [100 * (data[("self", r)][metric] / data[(reference, r)][metric] - 1) for r in range(6)]
            change = median(changes)
            adverse = sum(value < 0 if metric == "qps" else value > 0 for value in changes)
            loss = -change if metric == "qps" else change
            interrupted = not isolated and panel == "native" and op == "get" and n == 4 and size == 64 and candidate == "local"
            pairs.append(dict(**meta, candidate=candidate, reference=baseline, metric=metric,
                              reference_median=median(data[(baseline, r)][metric] for r in range(6)),
                              candidate_median=median(data[(candidate, r)][metric] for r in range(6)),
                              paired_pct=change, adverse_rounds=adverse,
                              aa_reference=reference, aa_abs_median_pct=median(map(abs, aa)),
                              adverse_flag=int(loss > max(5, median(map(abs, aa))) and adverse >= 5),
                              interrupted_round_0=int(interrupted),
                              without_interrupted_pair_pct=median(changes[1:]) if interrupted else "",
                              **{f"round_{r}_pct": value for r, value in enumerate(changes)}))

write_csv("absolute.csv", absolute)
write_csv("pairs.csv", pairs)
selected = [row for row in pairs if row["candidate"] == "local" and row["reference"] == ("base" if row["panel"] == "native" else "pr")]
summary = {"source": frozen["source"], "windows": counts, "cells": len(groups),
           "evidence_status": "isolation-confirmed" if isolated else "control only; foreign rustc at panel end",
           "units": {"native": "complete Native API calls; MGET returns four values; latency is one sampled call",
                     "short_large": "complete command/request API calls; latency is a batch of 16 calls",
                     "long": "connections created and dropped; latency is a batch of 16 connections"},
           "interruption": resume, "isolation": isolation,
           "selection": "Retain all six rounds and adverse cells. No A/A subtraction. Use the isolation confirmation for acceptance; retain the interrupted/contaminated first panel separately.",
           "qps": [row for row in selected if row["metric"] == "qps"],
           "flagged": [row for row in selected if row["adverse_flag"]],
           "raw_sha256": {name: digest((OUT / (name + ".jsonl")).read_bytes()) for name in counts}}
(REPORT / "summary.json").write_text(json.dumps(summary, indent=2) + "\n")
print(json.dumps({"windows": counts, "cells": len(groups), "absolute_rows": len(absolute),
                  "paired_rows": len(pairs), "adverse_flags": len(summary["flagged"])}))
for row in summary["qps"]:
    print(row["panel"], row["surface"], row["op"], row["n"], row["size"],
          f'{row["paired_pct"]:+.2f}%', f'adverse {row["adverse_rounds"]}/6',
          f'AA {row["aa_abs_median_pct"]:.2f}%', f'flag={row["adverse_flag"]}')
