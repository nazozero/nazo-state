#!/usr/bin/env python3
"""Verify raw records and exact distributions; retain every signed comparison."""
import gzip
import hashlib
import json
import math
from pathlib import Path
import statistics

HERE = Path(__file__).resolve().parents[1]
plan = json.loads((HERE/"PLAN.json").read_text())
rawdir = HERE/"results/formal"
outdir = HERE/"results/processed"
outdir.mkdir(parents=True, exist_ok=True)

def quantile(histogram, numerator, denominator):
    target = (sum(n for _, n in histogram)*numerator+denominator-1)//denominator
    acc = 0
    for value, n in histogram:
        acc += n
        if acc >= target:
            return value
    raise AssertionError("empty histogram")

def check_distribution(d, count):
    if not count:
        assert d is None or d["samples"] == 0
        return {}
    assert d["samples"] == count
    hist = d.get("histogram", d.get("exact_histogram_ns"))
    assert hist and sum(n for _, n in hist) == count
    assert all(n > 0 and value >= 0 for value, n in hist)
    assert all(a[0] < b[0] for a, b in zip(hist,hist[1:]))
    for key, num, den in [("p50_ns",1,2),("p95_ns",95,100),("p99_ns",99,100),("max_ns",1,1)]:
        if key in d:
            assert d[key] == quantile(hist,num,den), key
    assert d["p999_ns"] == (quantile(hist,999,1000) if count >= 100000 else None)
    return {k:v for k,v in d.items() if k not in ["histogram","exact_histogram_ns"]}

rows, missing, failures, incomplete_attempts, cpu_rejected = [], [], [], [], []
for job in plan["jobs"]:
    rp = rawdir/(job["id"]+".receipt.json")
    if not rp.exists():
        missing.append(job["id"])
        continue
    receipt = json.loads(rp.read_text())
    assert receipt["job"] == job
    if receipt["status"] != "complete":
        if receipt["status"] == "attempted":
            incomplete_attempts.append(job["id"])
        else:
            failures.append({"id":job["id"],"status":receipt["status"]})
        continue
    raw = gzip.decompress((rawdir/(job["id"]+".stdout.gz")).read_bytes())
    assert hashlib.sha256(raw).hexdigest() == receipt["stdout_sha256"]
    d = json.loads(raw)
    assert d["correct"] and d["operations"] == job["operations"]
    assert d["pass"] == job["phase"]
    assert d.get("backend",d.get("engine")) == job["backend"]
    normal = job["panel"] == "normal"
    n = d["operations"]
    workers = d["workers"]
    reads = d.get("completed_reads",d.get("reads"))
    writes = d.get("completed_writes",d.get("acknowledged_writes"))
    assert reads+writes == n
    assert sum(w["reads"] for w in workers) == reads
    assert sum(w["writes"] for w in workers) == writes
    if normal:
        assert d["read_percent"] == int(job["argv"][6])
        assert d["operation"] == job["argv"][2]
        assert d["threads"] == int(job["argv"][4])
        assert d["keys"] == int(job["argv"][9])
        wall = d["phase_ns"]
        pcpu = d["phase_cpu_ns"]
        pbefore, pafter = d["phase_cpu_before_ns"], d["phase_cpu_after_ns"]
        cpus = [w["cpu_ns"] for w in workers]
        wall_windows = [w["finish_ns"]-w["start_lag_ns"] for w in workers]
        cpu_windows = [(w["cpu_before_ns"],w["cpu_after_ns"]) for w in workers]
        throughput = d["ops_per_s"]
        memory = d["memory_ready"]
    else:
        assert d["read_percent"] == int(job["argv"][4])
        assert d["workers_count"] == int(job["argv"][1])
        wall = d["wall_ns"]
        pcpu = d["process_cpu_ns"]
        pbefore, pafter = d["process_cpu_before_ns"], d["process_cpu_after_ns"]
        cpus = [w["thread_cpu_ns"] for w in workers]
        wall_windows = [w["elapsed_ns"] for w in workers]
        cpu_windows = [(w["thread_cpu_before_ns"],w["thread_cpu_after_ns"]) for w in workers]
        throughput = d["operations_per_second"]
        memory = {}
    assert math.isclose(throughput,n*1e9/wall,rel_tol=1e-12)
    issues = []
    if any(x is None for x in [pcpu,pbefore,pafter,*cpus]):
        issues.append("CPU missing")
    else:
        if pafter < pbefore or pcpu != pafter-pbefore:
            issues.append("process clock delta")
        if any(a is None or b is None or b < a or b-a != c for (a,b),c in zip(cpu_windows,cpus)):
            issues.append("thread clock delta")
        if any(c > elapsed for c,elapsed in zip(cpus,wall_windows)):
            issues.append("thread CPU exceeds enclosing wall")
        if sum(cpus) > pcpu:
            issues.append("sum thread CPU exceeds process CPU")
        if pcpu > wall*9:
            issues.append("process CPU exceeds nine-CPU wall capacity")
    if issues:
        cpu_rejected.append({"id":job["id"],"issues":issues})
    lat = {}
    for role,count in [("read",reads),("write",writes)]:
        lat[role] = check_distribution(d[role+"_latency"],count if job["phase"] == "latency" else 0)
    metrics = dict(throughput=throughput, cpu_ns_op=None if pcpu is None else pcpu/n,
                   worker_cpu_ns_op=None if any(c is None for c in cpus) else sum(cpus)/n,
                   rss_kib=memory.get("rss_kib"), pss_kib=memory.get("pss_kib"))
    for role in ["read","write"]:
        for q in ["p95","p99","p999"]:
            metrics[role+"_"+q+"_ns"] = lat[role].get(q+"_ns")
    if normal:
        metrics["voluntary_per_op"] = sum(w["voluntary_switches"] for w in workers)/n
        metrics["involuntary_per_op"] = sum(w["involuntary_switches"] for w in workers)/n
        metrics["worker_finish_span_ns"] = max(w["finish_ns"] for w in workers)-min(w["finish_ns"] for w in workers)
        scheduler = []
        for w in workers:
            a,b = w["scheduler_before"].get("raw"),w["scheduler_after"].get("raw")
            if a is not None and b is not None:
                a,b = list(map(int,a.split())),list(map(int,b.split()))
                if len(a)==3 and len(b)==3 and all(y>=x for x,y in zip(a,b)):
                    scheduler.append([y-x for x,y in zip(a,b)])
        if len(scheduler)==len(workers):
            metrics["scheduler_runtime_ns_op"] = sum(x[0] for x in scheduler)/n
            metrics["scheduler_runqueue_ns_op"] = sum(x[1] for x in scheduler)/n
    rows.append(dict(id=job["id"],panel=job["panel"],case=job["case"],repeat=job["repeat"],
                     backend=job["backend"],phase=job["phase"],operations=n,reads=reads,writes=writes,
                     cpu_qualified=not issues,cpu_issues=issues,metrics=metrics,
                     read_latency=lat["read"],write_latency=lat["write"]))

lookup = {(r["case"],r["phase"],r["repeat"],r["backend"]):r for r in rows}
comparisons=[]
for case in plan["normal_cases"] + [{**c,"backends":["f8","candidate"]} for c in plan["durable_cases"]]:
    for other,base in [("candidate","f8"),("reverse","f8"),("candidate","reverse"),("kevy","f8")]:
        if not all(b in case["backends"] for b in [other,base]):
            continue
        for phase in ["throughput","latency"]:
            pairs=[(lookup.get((case["name"],phase,i,other)),lookup.get((case["name"],phase,i,base))) for i in range(3)]
            for metric in sorted(set(k for a,b in pairs if a and b for k in a["metrics"])):
                if ("p9" in metric and phase != "latency") or ("p9" not in metric and phase != "throughput"):
                    continue
                values=[]
                for a,b in pairs:
                    if a and b and (v:=a["metrics"].get(metric)) is not None and (u:=b["metrics"].get(metric)) not in [None,0]:
                        values.append(dict(repeat=a["repeat"],numerator=v,denominator=u,ratio=v/u,
                                           cpu_qualified=a["cpu_qualified"] and b["cpu_qualified"]))
                ratios=[v["ratio"] for v in values]
                if ratios:
                    comparisons.append(dict(case=case["name"],phase=phase,numerator=other,denominator=base,
                        metric=metric,pairs=values,count=len(values),median=statistics.median(ratios),
                        minimum=min(ratios),maximum=max(ratios),all_gt_one=all(x>1 for x in ratios),
                        all_lt_one=all(x<1 for x in ratios),all_cpu_qualified=all(v["cpu_qualified"] for v in values)))

summary=dict(expected_jobs=len(plan["jobs"]),complete=len(rows),missing=missing,failures=failures,
    incomplete_attempts=incomplete_attempts,
    completed_operations=sum(r["operations"] for r in rows),cpu_qualified=sum(r["cpu_qualified"] for r in rows),
    cpu_rejected=cpu_rejected,rows=rows,comparisons=comparisons)
(outdir/"summary.json").write_text(json.dumps(summary,indent=2)+"\n")
lines=["# All P9 normal and durable observations", "",f"Complete: {len(rows)}/{len(plan['jobs'])}; operations: {summary['completed_operations']:,}; CPU qualified: {summary['cpu_qualified']}/{len(rows)}.","",
       "Ratios are direct matched-repeat candidate/F8 ratios. Lower CPU/tails are better; higher throughput is better. All ranges and negative directions are retained in summary.json. These are descriptive repeats, not confidence intervals.","",
       "| Case | Throughput median [min,max] | Raw CPU/op median [min,max] | Read P99 / P99.9 | Write P99 / P99.9 |", "|---|---:|---:|---:|---:|"]
def cell(name,metric):
    c=next((c for c in comparisons if c['case']==name and c['metric']==metric and c['numerator']=='candidate' and c['denominator']=='f8'),None)
    if c is None:return "—"
    suffix=" †" if metric=='cpu_ns_op' and not c['all_cpu_qualified'] else ""
    if c['count'] < 3:
        suffix += f" (n={c['count']}/3)"
    return f"{c['median']:.4g} [{c['minimum']:.4g}, {c['maximum']:.4g}]"+suffix
for case in plan['normal_cases']+plan['durable_cases']:
    name=case['name'];lines.append(f"| {name} | {cell(name,'throughput')} | {cell(name,'cpu_ns_op')} | {cell(name,'read_p99_ns')} / {cell(name,'read_p999_ns')} | {cell(name,'write_p99_ns')} / {cell(name,'write_p999_ns')} |")
lines += ["", "† At least one corresponding raw CPU metric failed the predeclared qualification. Its numeric observation remains visible but cannot support a CPU improvement/adoption claim.", "", f"Missing IDs: {missing}", f"Attempts without completion receipts (running or unknown): {incomplete_attempts}", f"Failures: {failures}", ""]
(outdir/"SUMMARY.md").write_text("\n".join(lines))
print(json.dumps({k:summary[k] for k in ['expected_jobs','complete','missing','incomplete_attempts','failures','completed_operations','cpu_qualified']}))
