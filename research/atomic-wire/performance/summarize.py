#!/usr/bin/env python3
"""Audit paired original receipts and export a bounded publication bundle."""
import argparse,csv,gzip,json,statistics
from collections import defaultdict
from pathlib import Path
from run import BASE, OUT, evaluate, sha

ap=argparse.ArgumentParser()
ap.add_argument("--complete",action="store_true")
cli=ap.parse_args()
plan_file=OUT/"plan.json"
plan=json.loads(plan_file.read_text())
digest=sha(plan_file)
rows=[json.loads(s) for s in (OUT/"rounds.jsonl").read_text().splitlines()]
if cli.complete:
    assert len(rows)==len(plan["jobs"])==228
if not rows:
    raise SystemExit("rounds empty")

def write(name,items):
    keys=list(dict.fromkeys(k for r in items for k in r))
    with (OUT/name).open("w",newline="") as f:
        w=csv.DictWriter(f,keys)
        w.writeheader()
        w.writerows(items)

flat=[]
deployed={}
for row,job in zip(rows,plan["jobs"],strict=cli.complete):
    assert all(row[k]==v for k,v in job.items())
    assert row["plan_sha256"]==digest and row["returncode"]==0 and row["correct"] and row["errors"]==0
    assert row["client_elf_sha256"]==plan["client_elfs"][job["tool"]]
    assert row["server_elf_sha256"]==plan["server_elfs"][row["arm"]]
    stdout=OUT/"raw"/(row["id"]+".json")
    assert row["raw_sha256"]==sha(stdout) and row["stderr_sha256"]==sha(stdout.with_suffix(".log"))
    raw=json.loads(stdout.read_text())
    assert all(row[k]==v for k,v in evaluate(raw,job).items())
    setups=row["effective_config"]
    keep={k:v for k,v in setups.items() if k not in ["child_pid","server_info"]}
    if row["arm"] in ("redis","valkey"):
        assert keep["appendonly"]=="no" and keep["io-threads"]=="1"
        expected="8.12.0" if row["arm"]=="redis" else "9.2.1"
        assert expected in setups["server_info"]
    ident=job["surface"],row["arm"]
    assert deployed.setdefault(ident,keep)==keep
    x={k:row[k] for k in ["id","surface","cell","rep","pass_name","arm","workers","pipeline","extension","key_arity","configured_groups","value_bytes",
        "operations","warmup_operations","verified_keys","wall_seconds","ops_per_s","total_ns_op","server_ns_op","client_ns_op",
        "total_cpu_cores","lifecycle_ns_op","correct","errors","plan_sha256","server_elf_sha256","client_elf_sha256","raw_sha256","stderr_sha256"]}
    x["latency_scope"]=row["scope"]
    if row["extension"]:
        x["verified_command_replies"]=row["verified_command_replies"]
    if row["extension"]=="mget":
        n=row["key_arity"]
        assert raw["config"]["wire_mget"]==n and row["operations"]==100_000
        assert row["directly_verified_positions"]==(row["operations"]+row["warmup_operations"]+8)*n
        x["verified_positions_measured"]=row["operations"]*n
        x["verified_positions_setup_warmup_measurement"]=row["directly_verified_positions"]
    if row["extension"]=="del":
        x["deleted_keys_measured"]=row["operations"]*row["key_arity"]
        x["deletion_targets_final_nil"]=row["verified_keys"]
    if row["extension"]=="mset":
        x["overwritten_keys_measured"]=row["operations"]*row["key_arity"]
    for name,vals in row["memory_peaks"].items():
        x.update({name+"_"+m:v for m,v in vals.items()})
    for role,tr in row["latency"].items():
        prefix="" if role=="aggregate" else role+"_"
        x.update({prefix+k:tr[k] for k in ["samples","p95_ns","p99_ns","p999_ns"]})
    if row["pass_name"]=="latency":
        assert x["samples"]>=100_000
        role="write" if row["extension"] in ("mset","del") or row["cell"]=="set64" else "read"
        assert x[role+"_samples"]==x["samples"]
    flat.append(x)
write("rounds.csv",flat)
(OUT/"effective-configs.json").write_text(json.dumps({"/".join(k):v for k,v in deployed.items()},indent=2)+"\n")
attrs=["ops_per_s","total_ns_op","server_ns_op","client_ns_op","lifecycle_ns_op","total_cpu_cores",
       "total_rss_kib","total_pss_kib","server_rss_kib","server_pss_kib","client_rss_kib","client_pss_kib",
       "p95_ns","p99_ns","p999_ns","read_p95_ns","read_p99_ns","read_p999_ns","write_p95_ns","write_p99_ns","write_p999_ns"]
guards={"ops_per_s":.95,"total_ns_op":1.05,"server_ns_op":1.05,"total_rss_kib":1.05,"total_pss_kib":1.05}
guards.update({k:1.10 for k in attrs if "p95_ns" in k or "p99_ns" in k or "p999_ns" in k})
groups=defaultdict(list)
mapping={}
for r in flat:
    groups[(r["surface"],r["cell"],r["pass_name"],r["arm"])].append(r)
    k=(r["cell"],r["pass_name"],r["rep"],r["arm"])
    assert k not in mapping
    mapping[k]=r
med=[]
for (scope,cell,mode,arm),ls in groups.items():
    m=dict(surface=scope,cell=cell,pass_name=mode,arm=arm,n=len(ls),
           min_samples=min(r["samples"] for r in ls))
    for v in attrs:
        if all(r[v] is not None for r in ls):
            m[v]=statistics.median(r[v] for r in ls)
    med.append(m)
write("medians.csv",med)
pairs=[]
contexts=dict.fromkeys(k[:-1] for k in groups)
for scope,cell,mode in contexts:
    refs={"ordinary":["parent"],"cumulative":["cumulative_baseline"],"new_memory":["redis","valkey"]}[scope]
    count=5 if scope=="new_memory" else 6
    for ref in refs:
        for attr in attrs:
            vals=[]
            for rep in range(1,count+1):
                a,b=(mapping.get((cell,mode,rep,arm)) for arm in ["candidate",ref])
                if a is not None and b is not None and a[attr] is not None and b[attr] not in (0,None):
                    vals.append((rep,a[attr]/b[attr]))
            if not vals:
                continue
            ts=[ratio for _,ratio in vals]
            center=statistics.median(ts)
            bad=sum(r<1 if attr=="ops_per_s" else r>1 for r in ts)
            flag=False
            if scope!="new_memory" and len(ts)==6 and attr in guards:
                flag=center<guards[attr] if attr=="ops_per_s" else center>guards[attr]
            pairs.append(dict(surface=scope,cell=cell,pass_name=mode,reference=ref,metric=attr,n=len(ts),median_ratio=center,
                low=min(ts),high=max(ts),adverse_pairs=bad,ordinary_guard_crossed=flag,
                per_rep=" ".join(f"{rep}:{r:.9f}" for rep,r in vals)))
write("ratios.csv",pairs)
for r in pairs:
    if (r["n"]==(5 if r["surface"]=="new_memory" else 6) and
        (r["metric"] in ["ops_per_s","total_ns_op","server_ns_op","p999_ns"] or r["ordinary_guard_crossed"])):
        print(r["surface"],r["cell"],r["pass_name"],r["reference"],r["metric"],r["adverse_pairs"],
              f"{r['median_ratio']:.4f} [{r['low']:.4f},{r['high']:.4f}]","guard" if r["ordinary_guard_crossed"] else "")
if cli.complete:
    assert sum(r["surface"]=="ordinary" for r in flat)==144
    assert sum(r["surface"]=="new_memory" for r in flat)==60
    assert sum(r["surface"]=="cumulative" for r in flat)==24
    (OUT/"plan.json.gz").write_bytes(gzip.compress(plan_file.read_bytes(),mtime=0))
    (OUT/"audit.json").write_text(json.dumps({
        "plan_sha256":digest,"ordinary_processes":144,"new_memory_processes":60,"cumulative_processes":24,
        "mget_commands_measured":sum(r["operations"] for r in flat if r["extension"]=="mget"),
        "new_memory_commands_measured":sum(r["operations"] for r in flat if r["surface"]=="new_memory"),
        "deletion_targets_final_nil":sum(r.get("deletion_targets_final_nil",0) for r in flat),
        "verified_positions_measured":sum(r.get("verified_positions_measured",0) for r in flat),
        "verified_positions_setup_warmup_measurement":sum(r.get("verified_positions_setup_warmup_measurement",0) for r in flat),
        "raw_stdout_and_stderr_verified":True,
        "paired_guard_breaches":[r for r in pairs if r["ordinary_guard_crossed"]],
        "server_elfs":plan["server_elfs"],"client_elfs":plan["client_elfs"],
        "reference_build_json_sha256":plan["reference_build_json_sha256"],"references":plan["references"],
        "source":plan["source"]},indent=2)+"\n")



