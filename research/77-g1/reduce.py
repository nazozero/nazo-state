"""Reconcile archived processes, round membership and ratios, without starting any measured workload."""
import csv, gzip, hashlib, io, json, math, statistics as st, sys, tarfile
from pathlib import Path
f, c = map(Path, sys.argv[1:3])
def rows(path): return list(csv.DictReader(path.open()))
def check(actual, expected):
    if expected is None: assert actual in (None, ""), actual
    else: assert math.isclose(float(actual),expected,rel_tol=1e-8,abs_tol=1e-9),(actual,expected)
def pairs(out, numer, denom):
    diffs=[a-b for a,b in zip(numer,denom,strict=True)]
    ratios=[a/b if b else None for a,b in zip(numer,denom,strict=True)]
    m=out["metric"]
    assert int(out["adverse_pairs"])==sum(x<0 if m=="ops_per_s" else x>0 for x in diffs)
    valid=None not in ratios
    for key,fn in [("median_ratio",st.median),("low",min),("high",max)]:
        check(out[key],fn(ratios) if valid else None)
    return ratios
def perc(bins,n,q):
    target=math.ceil(q*n); seen=0
    for v,count in bins:
        seen+=count
        if seen>=target:return v
    raise AssertionError("truncated histogram")
m=rows(f/"memory/processes.csv"); mr=rows(f/"memory/ratios.csv")
with tarfile.open(f/"memory/memory-raw.tar.xz") as t:
    plan_bytes=t.extractfile("plan.json").read(); plan=json.loads(plan_bytes)
    raw=[json.loads(s) for s in t.extractfile("raw.jsonl")]
planhash=hashlib.sha256(plan_bytes).hexdigest()
assert len({r["id"] for r in m})==len(m)==len(raw)==len(plan["jobs"])==324
lookup={}
for r,p,x in zip(m,plan["jobs"],raw,strict=True):
    assert r["id"]==p["id"]==x["id"] and x["plan_sha256"]==planhash
    n=int(r["work"]); ar=int(r["arity"]); obs=r["observer"]
    assert n==x["n"]==p["work"] and int(r["key_positions"])==n*ar and x["arity"]==ar
    assert int(r["verified_keys"])==x["oracle_keys"]==1024
    generations=n//(1024//ar)
    expected={"delete":n*ar,"replace":0,"get":523776*generations,"tx2":523776*generations+1024*generations*(generations+1)//2,"update":523776*generations+1024*generations*(generations+1)//2}[p["op"]]
    assert int(r["checksum"])==x["checksum"]==expected
    ns=sum(v for _,v in x["bins"]); assert ns==int(r["latency_samples"])
    if obs=="latency":
        assert ns==n==131072
        for name,q in [("p95_ns",.95),("p99_ns",.99),("p999_ns",.999)]:check(r[name],perc(x["bins"],ns,q))
    elif obs=="throughput":
        check(r["ops_per_s"],n*1e9/x["wall_ns"]);check(r["cpu_ns_op"],x["cpu_ns"]/n)
    else:
        for k,count in zip(["alloc_op","realloc_op","dealloc_op","requested_bytes_op"],x["allocations"],strict=True):check(r[k],count/n)
    ix=(r["cell"],obs,r["arm"],int(r["round"]));assert ix not in lookup;lookup[ix]=r
for r in mr:
    def series(arm):return [float(lookup[(r["cell"],r["observer"],arm,i)][r["metric"]]) for i in range(1,7)]
    a,b=series("candidate"),series("baseline")
    for i,v in enumerate(pairs(r,a,b),1):check(r["ratio_"+str(i)],v)
sr=[json.loads(line) for line in (f/"sync/rows.jsonl").read_text().splitlines()]
sq={(r["cell"],r["arm"],r["round"]):r for r in sr}
assert len(sr)==len(sq)==24
with tarfile.open(f/"sync/raw.tar.xz") as t:
    for r in sr:
        paths=[n for n in t.getnames() if n.endswith('-%s-%s.txt'%(r["round"],r["arm"])) and r["cell"] in n]
        assert len(paths)==1
        data=t.extractfile(paths[0]).read(); assert hashlib.sha256(data).hexdigest()==r["stdout_sha256"]
        lines=data.splitlines(); times=sorted(map(int,lines[:-1])); assert len(times)==2048
        for key,q in [("p95",.95),("p99",.99)]:check(r[key],times[math.ceil(q*len(times))-1])
        assert r["n"]==2048 and r["p999"] is None and r["live_and_reopen_keys"]==4096
summary=json.loads((f/"sync/summary.json").read_text())
for cell in ["replace","remove"]:
    q=[sq[cell,"dynamic",i]["p99"]/sq[cell,"static",i]["p99"] for i in range(1,7)]
    check(summary[cell+"/p99"]["median"],st.median(q))
cr=rows(c/"rounds.csv");cm=rows(c/"ratios.csv"); ci={}
cb=gzip.decompress((c/"plan.json.gz").read_bytes());cp=json.loads(cb)
cph=hashlib.sha256(cb).hexdigest()
jobs={j["id"]:j for j in cp["jobs"]};assert len(jobs)==len(cr)==228
assert cp["source"]["candidate"]["commit"]=="726dd6b3df635eb7407cbf7cc44fd8f9c6a06f63"
assert cp["source"]["parent"]["commit"]=="c0e4b1f21f1eb214c9b0a956e886fdca0f468d61"
for r in cr:
    j=jobs[r["id"]];assert r["plan_sha256"]==cph
    for k in ["rep","surface","cell","pass_name","arm","workers","pipeline","key_arity","value_bytes"]:assert str(j[k])==r[k]
    assert r["server_elf_sha256"]==cp["server_elfs"][r["arm"]] and r["client_elf_sha256"]==cp["client_elfs"][j["tool"]]
    assert int(r["operations"])==j["workers"]*j["pipeline"]*j["batches_per_worker"]
    k=(r["surface"],r["cell"],r["pass_name"],r["arm"],int(r["rep"]));assert k not in ci;ci[k]=r
    n=int(r["operations"]);check(r["ops_per_s"],n/float(r["wall_seconds"]))
    assert int(r["errors"])==0 and r["correct"]=="True"
    if r["pass_name"]=="latency":
        for prefix in ["","write_","read_"]:
            if r[prefix+"p999_ns"]:assert int(r[prefix+"samples"])>=100000
    else:assert int(r["samples"])==0
    if r["surface"]=="new_memory":
        assert n==100000 and int(r["warmup_operations"])==4096 and int(r["key_arity"])==2
        assert int(r["verified_command_replies"])==104096
        if r["extension"]=="mset":assert int(r["overwritten_keys_measured"])==2*n
        else:assert int(r["deleted_keys_measured"])==2*n and int(r["deletion_targets_final_nil"])==208192
assert len(cr)==228 and len(cm)==330
for r in cm:
    def values(arm):return [float(ci[r["surface"],r["cell"],r["pass_name"],arm,i][r["metric"]]) for i in range(1,int(r["n"])+1)]
    raw=pairs(r,values("candidate"),values(r["reference"]))
    metric=r["metric"];med=st.median(raw)
    crossed=(med<.95 if metric=="ops_per_s" else med>(1.10 if "p95" in metric or "p99" in metric else 1.05))
    if r["surface"]!="new_memory" and metric in ["ops_per_s","total_ns_op","total_pss_kib","total_rss_kib","p95_ns","p99_ns","p999_ns"]:
        assert (r["ordinary_guard_crossed"]=="True")==crossed
    for i, token in enumerate(r["per_rep"].split(),1):
        idx,value=token.split(":");assert int(idx)==i;check(value,raw[i-1])
sync=[json.loads(s) for s in (c/"sync-rounds.jsonl").open()]
assert len({(r["cell"],r["arm"],r["rep"]) for r in sync})==len(sync)==36
for r in sync:
    assert r["affected_keys"]==r["verified_after_reopen"]==32 and r["acks"]==r["fdatasync_calls"]==(32 if "split" in r["cell"] else 16)
    assert r["fsync_calls"]==r["sync_errors"]==0
print(json.dumps(dict(F_memory_processes=len(m),F_memory_metric_rows=len(mr),F_memory_samples_per_latency_process=131072,F_sync_processes=len(sr),F_sync_ops=sum(r["n"] for r in sr),F_sync_delete_p99=summary["remove/p99"]["median"],C_TCP_processes=len(cr),C_metric_rows=len(cm),C_sync_controls=len(sync),C_new_command_count=sum(int(r["operations"]) for r in cr if r["surface"]=="new_memory"),C_timing_unit="request or complete pipeline",C_raw_basis="archived rounds, role sample counts, plan and per-process hashes"),indent=2))
