#!/usr/bin/env python3
"""Recompute the public panel from the archived observations. Run: python3 independent-panel.py RESULTS OUTPUT"""
from collections import Counter, defaultdict
import csv
from fractions import Fraction
import hashlib
import json
import math
from pathlib import Path
from statistics import median
import sys

out = Path(sys.argv[1])
dest = Path(sys.argv[2])
read = lambda p: list(csv.DictReader(p.open(newline="")))
rows = read(out / "rows.csv")
plan = json.loads((out / "plan.json").read_text())
report = json.loads((out / "summary.json").read_text())
key = lambda r: (int(r["round"]), r["cell"], r["arm"], int(r["slot"]))
assert len(rows) == 76
assert list(map(key, rows)) == list(map(key, plan["plan"]))
groups = defaultdict(dict)
qualified = Counter()
memory = defaultdict(lambda: defaultdict(list))
samples = defaultdict(list)
positions = defaultdict(lambda: defaultdict(list))
for row, job in zip(rows, plan["plan"], strict=True):
    rnd, cell, arm, slot = key(row)
    d = groups[cell, rnd]
    assert arm not in d
    d[arm] = row
    argv = job["argv"]
    field = lambda f: argv[argv.index("--"+f)+1]
    assert field("seed") == str(42 + 17 * rnd)
    assert field("shards") == "256" and field("keys") == "65536" and argv[:3] == ["taskset", "-c", plan["used"]]
    is_open = cell == "tx20-open"
    prefix = "B" if arm == "B2" else arm
    elf_name = prefix + ("-open" if is_open else "-closed")
    assert row["elf_sha256"] == plan["elf_sha256"][elf_name]
    assert Path(argv[3]).name == elf_name and int(row["errors"]) == 0
    n = int(row["ops"])
    if is_open:
        assert field("workers") == "4" and field("worker-cpus") == plan["used"]
        assert field("rate") == "250000" and field("duration-ms") == "3000"
        assert n == 750000 == int(row["reads"]) + int(row["transactions"])
        assert math.isclose(float(row["ops_s"]), n/(3+int(row["drain_ns"])/10**9))
        passed = int(row["backlog_ns"]) == 0 and int(row["cpu_snapshot_late_ns"]) <= 1_000_000
        assert passed == (row["cpu_qualified"] == "True")
        qualified[arm] += int(passed)
        for name, count in (("all", n), ("read", int(row["reads"])), ("tx", int(row["transactions"]))):
            for bound in ("api","wait","e2e"):
                assert int(row[f"{name}_{bound}_samples"]) == count
            for q in ("p95","p99","p999"):
                assert int(row[f"{name}_e2e_{q}_ns"]) >= max(int(row[f"{name}_api_{q}_ns"]), int(row[f"{name}_wait_{q}_ns"]))
        for bound in ("before", "after"):
            rss,pss=map(int,[row["rss_"+bound+"_kib"],row["pss_"+bound+"_kib"]])
            assert rss >= pss > 0
            memory[(cell, arm)]["rss_"+bound+"_kib"].append(rss)
            memory[(cell, arm)]["pss_"+bound+"_kib"].append(pss)
    else:
        assert field("threads") == "4" and int(row["verified_keys"]) == 65536
        assert row["cpu_qualified"] == "True" and int(row["process_cpu_ns"]) >= 50_000_000
        assert math.isclose(float(row["ops_s"]),n/float(row["elapsed_s"]))
        assert math.isclose(float(row["cpu_ns_op"]),int(row["process_cpu_ns"])/n)
        if cell.endswith("sampled"):
            assert abs(int(row["api_samples"])-n/16) <= 4
        else:
            assert row["api_samples"] == ""
        rss, pss = int(row["rss_kib"]),int(row["pss_kib"])
        assert rss >= pss > 0
        memory[cell,arm]["rss_peak_kib"].append(rss)
        memory[cell,arm]["pss_peak_kib"].append(pss)
    for col,val in row.items():
        if col.endswith("samples") and val:
            prefix = col.removesuffix("samples")
            quantiles = [int(row[prefix + suffix]) for suffix in ("p95_ns","p99_ns","p999_ns")]
            assert sorted(quantiles) == quantiles and int(val) >= 100000
            samples[cell,prefix].append(int(val))
for (cell,rnd), group in groups.items():
    arms = ["A","B","B2","DL"] if cell == "changing-write" else ["A","B","D","DL","L"]
    assert sorted(group) == arms
    ordered = sorted(group, key=lambda arm: int(group[arm]["slot"]))
    assert [int(group[a]["slot"]) for a in ordered] == list(range(len(ordered)))
    if cell != "changing-write":
        assert ordered.index("A") == (0 if rnd % 2 == 0 else 4)
        ordered.remove("A")
    for pos, arm in enumerate(ordered):
        positions[cell][arm].append(pos)
assert all(sorted(v)==[0,1,2,3] for members in positions.values() for v in members.values())
assert len(groups)==16 and sum(int(r["ops"]) for r in rows)==report["operations"]
assert sum(qualified.values())==report["open_cpu_qualified"]
qs = ("p95","p99","p999")
def ratios_for(cell, comparison, metric):
    a, b = comparison.split("/")
    result = []
    for rnd in range(4):
        x,y = groups[cell,rnd][a],groups[cell,rnd][b]
        if metric == "cpu_ns_op" and (x["cpu_qualified"]!="True" or y["cpu_qualified"]!="True"):
            continue
        denominator = Fraction(y[metric])
        if denominator > 0:
            result.append(Fraction(x[metric]) / denominator)
    return result

# Check the archived reductions independently with ratios of decimal strings as rationals.
paired = read(out / "paired.csv")
for p in paired:
    vals = ratios_for(p["cell"],p["comparison"],p["metric"])
    assert len(vals)==int(p["pairs"]) and sum(v<1 for v in vals)==int(p["lower"])
    assert sum(v==1 for v in vals)==int(p["equal"])
    for name, func in (("median",median),("minimum",min),("maximum",max)):
        assert math.isclose(float(p[name]),float(func(vals)),rel_tol=1e-12)
interactions = {}
for line in read(out / "interaction.csv"):
    cell, metric = line["cell"], line["metric"]
    vals=[]
    for rnd in range(4):
        rows_by_arm = groups[cell,rnd]
        if metric == "cpu_ns_op" and any(rows_by_arm[k]["cpu_qualified"] != "True" for k in ("B","D","L","DL")):
            continue
        nums={arm:Fraction(rows_by_arm[arm][metric]) for arm in ("B","D","L","DL")}
        vals.append(nums["DL"]*nums["B"]/(nums["D"]*nums["L"]))
    assert int(line["rounds"]) == len(vals)
    assert all(math.isclose(float(line[col]),float(func(vals)),rel_tol=1e-12)
               for col,func in [("minimum",min),("median",median),("maximum",max)])
    interactions[f"{cell}/{metric}"]=[round(float(median(vals)),5),len(vals)]
comparison_counts = {}
def digest_cell(cell, metrics, comparisons):
    comparison_counts[cell]=comparisons
    result={}
    for metric in metrics:
        values=[]
        for comp in comparisons:
            vals=ratios_for(cell,comp,metric)
            if not vals:
                values.append(None)
                continue
            wins=sum(v>1 for v in vals) if metric=="ops_s" else sum(v<1 for v in vals)
            values.append([round(float(median(vals)),5),wins,len(vals)])
        result[metric]=values
    return result

cmp=["B/A","D/B","L/B","DL/B","DL/D","DL/L","DL/A"]
panel={
    "tx2-untimed":digest_cell("tx2-untimed",["ops_s","cpu_ns_op"],cmp),
    "tx2-sampled":digest_cell("tx2-sampled",["ops_s","cpu_ns_op"]+[f"api_{q}_ns" for q in qs],cmp),
    "changing-write":digest_cell("changing-write",["ops_s","cpu_ns_op"],["B/A","DL/B","B2/B","DL/A"]),
    "tx20-open":digest_cell("tx20-open",["ops_s","cpu_ns_op"]+[f"{role}_{bound}_{q}_ns" for role in ("all","read","tx") for bound in ("api","e2e") for q in qs],cmp),
}
limits={f"{cell}/{prefix.rstrip('_')}":[min(nums),max(nums)] for (cell,prefix),nums in samples.items()}
mem={f"{cell}/{a}":{k:median(v) for k,v in vals.items()} for (cell,a),vals in memory.items()}
sentin=[ratios_for("changing-write","B2/B",m) for m in ("ops_s","cpu_ns_op")]
source_digest=lambda p: hashlib.sha256((out/p).read_bytes()).hexdigest()
answer={"rows_sha256":source_digest("rows.csv"),"plan_sha256":source_digest("plan.json"),
        "processes":len(rows),"operations":report["operations"],"base_oracle_errors":0,
        "rounds":4,"schedule":"all four candidate slots balanced after removing first/last alternating A in non-write cells; write B2 uses the very same B ELF in a new process",
        "cpu_qualified_open_by_arm":dict(qualified),"samples_min_max":limits,
        "tail_gate":"every row/role/bound has >=100000 samples and ordered percentiles; underlying HDR ranks are not recoverable from this compact CSV",
        "verified_archived_pair_rows":len(paired),"comparisons":comparison_counts,
        "cell_tuple":"[median of within-round ratios, favorable rounds, eligible paired rounds]. Higher throughput and lower costs are favorable; null has no eligible pair.",
        "paired_panel":panel,"factor_interaction_median_rounds":interactions,"write_same_elf":{"B2/B_ratios_round_0_to_3":{m:[round(float(v),5) for v in vals] for m,vals in zip(("ops_s","cpu_ns_op"),sentin)}},
        "memory_kib_medians":mem,"memory_scope":"closed sampled peaks; open before/after only",
        "limits":"4 rounds, short of defined five-round minimum; independently seeded store hash salt per process, no hardware-cause inference."}
dest.write_text(json.dumps(answer, separators=(",",":"))+"\n")
