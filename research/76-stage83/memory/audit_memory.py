
#!/usr/bin/env python3
"""Read-only independent audit of the v2 plan prefix and original HDR records."""
import argparse,json,math
from pathlib import Path
import memory_panel as panel

p=argparse.ArgumentParser()
p.add_argument("campaign",type=Path)
a=p.parse_args().campaign
where=a/"plan.json"
plan=json.loads(where.read_text())
plan_hash=panel.sha(where)
snapshot={k:panel.sha(Path(k)) for k in plan["locked"]}
assert snapshot==plan["locked"]
rows=[json.loads(line) for line in (a/"rounds.jsonl").read_text().splitlines()]
completed=[]
for actual,expected in zip(rows,plan["jobs"],strict=len(rows)==len(plan["jobs"])):
    for k,v in expected.items(): assert actual[k]==v,(expected["id"],k)
    assert actual["plan_sha256"]==plan_hash
    out=a/"raw"/(expected["id"]+".json")
    err=a/"raw"/(expected["id"]+".log")
    assert panel.sha(out)==actual["raw_sha256"] and panel.sha(err)==actual["stderr_sha256"]
    if actual["returncode"] or not actual["correct"]:
        continue
    parsed=json.loads(out.read_text())
    cfg=parsed["config"]
    args=expected["command"]
    from_arg=lambda name: args[args.index("--"+name)+1]
    for name,flag,cast in [("keys","keys",int),("threads","threads",int),("payload","payload",int),("pipeline","pipeline",int),("seed","seed",int),("wire_arity","wire-arity",int),("wire_extra","wire-extra",str),("mode","mode",str),("engine","engine",str),("server","server",str),("workload","workload",str),("warmup","warmup",float),("seconds","seconds",float)]:
        assert cfg[name]==cast(from_arg(flag)),(expected["id"],name)
    metrics=panel.evaluate(parsed,expected)
    assert all(v==actual[k] for k,v in metrics.items()),expected["id"]
    m=parsed["result"]["measurement"]
    assert m["process_cpu_after_ns"]-m["process_cpu_before_ns"]==m["client_cpu_ns"]
    assert actual["lifecycle_total_ns_op"]>=actual["total_ns_op"]-2e7/actual["operations"],expected["id"]
    assert actual["lifecycle_wall_ns"]>=int(actual["wall_seconds"]*1e9)
    assert math.isclose(actual["ops_per_s"],actual["operations"]/actual["wall_seconds"],rel_tol=1e-9)
    completed.append(expected["id"])
assert len(rows)<=len(plan["jobs"])
by_case={}
for jid in completed:
    case=jid.split("-r",1)[0]
    by_case[case]=by_case.get(case,0)+1
print(json.dumps(dict(plan_sha256=plan_hash,accepted=len(completed),attempted=len(rows),planned=len(plan["jobs"]),per_cell=by_case,complete=len(completed)==len(plan["jobs"]),source_and_raw_hashed=True),indent=2))

