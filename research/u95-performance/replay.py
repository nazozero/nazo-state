"""Independent replay of #95 frozen git inputs. No engine, compiler or benchmark is invoked."""
import argparse
import csv
import hashlib
import itertools
import json
import math
from pathlib import Path
import re
from statistics import median
import subprocess

BASE="1be418ac11b1df90e8291968b74f0a56ea16e70f"
RUNTIME="e7a4721668e67b3221c5723d8b06272d0d1c7a23"
EVIDENCE="4ecec344c44268fb784ae46f7347eb86eba9dea7"
ELF={"baseline":"9522c2464da9f98d55bbbabbedfb67168946abcd4483fce6a958ae3efa0fee95",
     "candidate":"2a62dd0cc1b82ffa7627451dc29c5c4f30f0260a9abcfb3221ef1411d0372c0a"}
PANELS={"write":"B","sync":"A","controls":"C","replicate":"B"}
CPUS={"A":[246,247,248,249],"B":[206,207,208,209],"C":[48,49,50,379]}
DIR="research/gather-write-22001"
P = argparse.ArgumentParser(description=__doc__)
P.add_argument("git_checkout",type=Path)
P.add_argument("output",type=Path)
args=P.parse_args()
assert __debug__, "Do not use Python -O"
def git(*a):
    return subprocess.check_output(["git","-C",args.git_checkout,*a])
def bl(path,ref=EVIDENCE):
    return git("show",ref+":"+path)
def sha(b):
    return hashlib.sha256(b).hexdigest()
def research(path):
    return bl(DIR+"/"+path)
def obj(name):
    return json.loads(research(name))
def eq(a,b):
    return math.isclose(a,b,rel_tol=1e-12,abs_tol=1e-12)
def workloads(panel):
    if panel in ("sync","write"):
        return [(panel,"write",size,c,obs,1,131072 if panel=="write" else 4096)
                for size,c,obs in itertools.product([64,4096],[1,4],["throughput","latency"])]
    if panel=="controls":
        return ([("memory","mixed20",s,c,"throughput",1,1048576) for s,c in itertools.product([64,4096],[1,4])]
               +[(m,"write",s,c,"alloc",1,4096) for m,s,c in itertools.product(["write","sync"],[64,4096],[1,4])]
               +[(m,"mixed20",4096,4,"throughput",4,4096) for m in ("write","sync")])
    return [("memory","mixed20",s,4,"throughput",1,1048576) for s in [64,4096]]+[
            ("write","mixed20",4096,4,"throughput",4,n) for n in [4096,65536]]
def metrics(r):
    m={k:r[k] for k in ("rss_kib","pss_kib","barrier_ns","checkpoint_ns","checkpoint_max_ns","drop_ns","reopen_ns","wal_bytes","wal_peak_bytes","allocated_disk_bytes","elapsed_process_seconds")}
    m.update(throughput_ops_s=r["ops"]*1e9/r["elapsed_ns"],cpu_ns_op=r["cpu_ns"]/r["ops"])
    if r['samples']:
        m.update({k:r[k] for k in ("p95_ns","p99_ns","p999_ns")})
    if r['pass']=='alloc':
        m.update(allocations_op=r['allocations']/r['ops'],allocated_bytes_op=r['allocated_bytes']/r['ops'])
    return m

out={"source":{},"host_receipts":{},"inputs":{},"processes":{},"cells":{},"syscalls":[],"recomputed":{"csv_values":0,"published_pair_values":0}}
for ref in (BASE,RUNTIME,EVIDENCE):
    manifest=json.loads(bl("docs/convergence/source-manifest.json",ref))['files']
    tree=set(git("ls-tree","--name-only","-r",ref).decode().splitlines())
    assert tree==set(manifest)|{"docs/convergence/source-manifest.json"}
    for name,info in manifest.items():
        b=bl(name,ref);assert sha(b)==info["sha256"] and len(b)==info["bytes"]
    out["source"][ref]={"manifest_entries":len(manifest),"lock":sha(bl("Cargo.lock",ref)),"acceptance_lock":sha(bl("acceptance/Cargo.lock",ref)),
                        "journal":sha(bl("src/journal.rs",ref)),"probe":sha(bl("examples/reliability_probe.rs",ref))}
assert len({v["probe"] for v in out["source"].values()})==len({v["lock"] for v in out["source"].values()})==len({v["acceptance_lock"] for v in out["source"].values()})==1
paths=git("diff","--name-only",BASE,RUNTIME,"--","src","crates","Cargo.toml","Cargo.lock","examples").decode().splitlines()
assert paths==["src/journal.rs"]
assert not git("diff","--name-only",RUNTIME,EVIDENCE,"--","src","crates","Cargo.toml","Cargo.lock","examples")
for host,pins in CPUS.items():
    r=obj("evidence/environment-"+host+".json")
    assert r["elf"]==ELF and r["source_main"]==BASE and r["cargo_lock_sha256"]==out["source"][BASE]["lock"]
    assert set(pins)<=set(r["affinity"])
    out["host_receipts"][host]=dict(uname=r["uname"],elf=r["elf"],cpus=pins,quota=r["cpu.cfs_quota_us"],period=r["cpu.cfs_period_us"],rustc=r["rustc"])
    if host=="C":
        assert r['candidate_source_sha256']==out["source"][RUNTIME]["journal"]
correct=obj("evidence/correctness-identity.json")
assert correct["target/release/examples/reliability_probe"]==ELF["candidate"] and correct["src/journal.rs"]==out["source"][RUNTIME]["journal"]
for variant in ELF:
    body=research("evidence/"+variant+"-frame.asm").decode()
    dis=re.findall(r"^\s*[0-9a-f]+:\s*((?:[0-9a-f]{2}(?: |\t|$))+)",body,re.M)
    count=sum(len(bytes.fromhex(line)) for line in dis)
    assert count in (539,564)
    out.setdefault("disassembly_bytes",{})[variant]=count
assert out['disassembly_bytes']=={'baseline':539,'candidate':564}
csv_rows=list(csv.DictReader(research('TABLES.csv').decode().splitlines()))
pub={(r["source"],r["case"],r["variant"]):r for r in csv_rows}
published=obj("PAIRS.json")
pair_ref={(r["source"],r["case"]):r for r in published}
used=set(); seen_paths=set()
for panel,host in PANELS.items():
    filename=panel+"-pairs.jsonl"
    data=research("evidence/"+filename)
    rows=[json.loads(l) for l in data.splitlines()]
    out["inputs"][filename]=sha(data)
    out["processes"][panel]=len(rows)
    if panel!="replicate":
        ident=obj("evidence/"+panel+".identity.json")
        assert ident["elf"]==ELF and ident["runner"]==sha(research("run.py")) and ident["cpus"]==CPUS[host]
        assert ident["uname"]==out["host_receipts"][host]["uname"]
    position=0
    for case,(mode,work,size,callers,obs,cycles,op) in enumerate(workloads(panel)):
        pairs=2 if obs=="alloc" else 6;arms={v:[] for v in ELF}
        name=f"{mode}/{work}/{size}B/t{callers}/{obs}/n{op*cycles}/cp{cycles>1}"
        for r in range(pairs):
            order=("candidate","baseline") if (r+case)%2 else ("baseline","candidate")
            for v in order:
                row=rows[position]; position+=1
                expected=[mode,work,obs,str(callers),str(size),str(op),str(37001+r),str(cycles),"yes" if cycles>1 else "no"]
                argv=row["argv"]
                assert argv[:-1]==["taskset","-c",",".join(map(str,CPUS[host][:callers])),"/root/gather-measure/"+v]+expected
                assert (host,argv[-1]) not in seen_paths; seen_paths.add((host,argv[-1]))
                for k,want in dict(mode=mode,work=work,bytes=size,callers=callers,ops=op*cycles,seed=37001+r,cycles=cycles,
                        maintenance=cycles>1,variant=v,round=r,case=case,elf_sha256=ELF[v],samples=op*cycles if obs=="latency" else 0).items():
                    assert row[k]==want,(panel,case,r,k)
                assert row["pass"]==obs and row["cpu_ns"]>0 and row["elapsed_ns"]>0
                if row['samples']:assert 0<row['p95_ns']<=row['p99_ns']<=row['p999_ns']
                else:assert not any(row[k] for k in ('p95_ns','p99_ns','p999_ns'))
                if mode!='memory':assert row['wal_bytes']>0 and row['reopen_ns']>0
                if cycles>1:assert 0<row['checkpoint_max_ns']<=row['checkpoint_ns']
                if panel=="replicate":assert row['driver_sha256']==sha(research("replicate.py"))
                arms[v].append(row)
        key=panel+":"+name
        author=pair_ref[(filename,name)];used.add((filename,name));assert author["pairs"]==pairs
        absolute={};cell={"host":host,"rounds":pairs,"samples_per_process":op*cycles if obs=="latency" else 0,"metrics":{}}
        for v,group in arms.items():
            author_abs=pub[(filename,name,v)]
            assert int(author_abs["rounds"])==pairs
            absolute[v]={k:median([metrics(row)[k] for row in group]) for k in metrics(group[0])}
            for k in list(author_abs)[4:]:
                if k=='p999_ns' and group[0]['samples']<100000:assert not author_abs[k];continue
                val=absolute[v].get(k)
                if k in ('ops','samples'):val=group[0][k]
                if val is None:assert not author_abs[k]
                else:assert eq(float(author_abs[k]),val),(key,k)
                out['recomputed']['csv_values']+=1
        for k in absolute['baseline']:
            av=absolute['baseline'][k];bv=absolute['candidate'][k]
            xs=[metrics(row)[k] for row in arms['baseline']];ys=[metrics(row)[k] for row in arms['candidate']]
            ratios=[(b/a if a else None) for a,b in zip(xs,ys)]
            valid=[x for x in ratios if x is not None]
            direction=lambda a,b:a>b if k=="throughput_ops_s" else a<b
            rec=dict(base_median=av,candidate_median=bv,ratio_of_absolute_medians=bv/av if av else None,
                     paired_median=median(valid) if len(valid)==pairs else None,paired_ratios=ratios,
                     candidate_lower_rounds=[i for i,(a,b) in enumerate(zip(xs,ys)) if b<a],
                     candidate_higher_rounds=[i for i,(a,b) in enumerate(zip(xs,ys)) if b>a])
            if len(valid)==pairs and pairs==6:
                # Even case IDs start with baseline first in round zero.
                ab=case%2
                rec['paired_median_baseline_first']=median(ratios[ab::2])
                rec['paired_median_candidate_first']=median(ratios[1-ab::2])
            if k in ('throughput_ops_s','cpu_ns_op','p95_ns','p99_ns','p999_ns'):
                rec['wins']=sum(direction(b,a) for a,b in zip(xs,ys))
                token={'throughput_ops_s':'throughput','cpu_ns_op':'cpu'}.get(k)
                if token:
                    want=[author[token],*author[token+'_range'],author[token+'_wins']]
                elif k in author:
                    want=[author[k]['median'],*author[k]['range'],author[k]['wins']]
                else:
                    assert k=='p999_ns' and group[0]['samples']<100000
                    rec['tail_population_qualified']=False
                    want=None
                if want:
                    assert all(eq(x,y) for x,y in zip(want,[median(valid),min(valid),max(valid),rec['wins']]))
                    out['recomputed']['published_pair_values']+=4
            cell["metrics"][k]=rec
        out["cells"][key]=cell
    assert position==len(rows)
assert len(used)==len(pair_ref)==34 and len(pub)==len(csv_rows)==68
assert sum(out["processes"].values())==344
traces=obj("evidence/syscalls.json");assert len(traces)==8
for row in traces:
    mode,c,v=row['mode'],row['callers'],row['variant'];r=row['probe'];argv=row['argv']
    assert row["elf_sha256"]==ELF[v] and argv[argv.index("taskset"):-1]==["taskset","-c",",".join(map(str,CPUS["C"][:c])),"/root/gather-measure/"+v,mode,"write","throughput",str(c),"4096","4096","47001","1","no"]
    assert (r['ops'],r['bytes'],r['callers'],r['mode'],r['seed'],r['samples'])==(4096,4096,c,mode,47001,0)
    counts={k:0 for k in ["write","writev","fsync","fdatasync"]}
    for line in row['strace'].splitlines():
        cols=line.split()
        if cols and cols[-1] in counts:
            assert len(cols)==5 or (len(cols)==6 and int(cols[4])==0)
            counts[cols[-1]]=int(cols[3])
    assert counts['write']==(10242 if v=='baseline' else 2) and counts['writev']==(0 if v=='baseline' else 5120)
    assert counts['fsync']==10 and counts['fdatasync']==(2 if mode=="write" else 5120 if c==1 else 2804 if v=='baseline' else 2926)
    out["syscalls"].append(dict(mode=mode,callers=c,variant=v,**counts))
assert len({(r["mode"],r["callers"],r["variant"]) for r in out['syscalls']})==8
args.output.write_text(json.dumps(out,ensure_ascii=False,indent=2)+"\n")
print(json.dumps({**out['recomputed'],'processes':out['processes'],'pair_cells':len(used),'all_pairs':sum(c['rounds'] for c in out['cells'].values()),'trace_controls':len(traces)}))
