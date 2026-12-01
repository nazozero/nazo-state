"""Audit U51 wire W1 receipts from saved files only. Accept incomplete snapshots without awarding missing cells."""
import argparse
import array
import csv
import hashlib
import json
from collections import Counter, defaultdict
from pathlib import Path
from statistics import median
import sys
import zlib

p = argparse.ArgumentParser()
p.add_argument("receipts", type=Path)
p.add_argument("output", type=Path)
args = p.parse_args()
root = args.receipts
out = args.output
out.mkdir(parents=True, exist_ok=True)
cases = ("get1", "exists1", "two", "eight")
modes = ("memory", "sync")
arms = ("baseline", "dynamic")
elf = {"baseline": "bde85466bac3e14e9865801c20334cf1f10995bb6bb246d8d546db33b6913812",
       "dynamic": "0fbfb64d49ff960214e28e863bb10d13472a161302a5a0a44e726d2b0b53f675"}
raw = defaultdict(dict)
manifests = {}
provenance = {"capacity_process_binary": "input paths hashed before panel; individual proc exe not sampled",
              "rtt_process_binary": "/proc/PID/exe hashed at each started event"}
counts = Counter()
partial = []
life = {}
def sha(data):
    return hashlib.sha256(data).hexdigest()

def load(path):
    data = path.read_bytes()
    manifests[str(path.relative_to(root))] = sha(data)
    return data

def nodes(path):
    lines = load(path).splitlines()
    return [json.loads(line) for line in lines]

def sequence(r):
    shift = (r-1)%4
    return cases[shift:]+cases[:shift]

def order(r,mode):
    return arms[::-1] if (r-1+modes.index(mode))%2 else arms

def basemetrics(row,n):
    return {"rate_per_s": 1e9*n/row["elapsed_ns"], "server_cpu_ns_op": row["server_cpu_ns"]/n,
            "client_cpu_ns_op":row["client_cpu_ns"]/n,
            "total_cpu_ns_op":(row["server_cpu_ns"]+row["client_cpu_ns"])/n}

rows = nodes(root/"capacity.raw.jsonl")
assert rows[0]["binary_sha256"] == elf
expected = [(r,m,a,c) for r in range(1,7) for m in modes for a in order(r,m) for c in sequence(r)]
assert len(rows)==1+len(expected)
for row, key in zip(rows[1:],expected):
    assert (row["round"],row["mode"],row["arm"],row["case"]) == key
    assert row["record"]=="timed" and row["ops"]==262144 and row["depth"]==32
    r,m,a,c = key
    raw[("capacity",m,c,r)][a] = basemetrics(row,row["ops"])
    counts["capacity_commands"]+=row["ops"]
    counts["capacity_windows"]+=1
counts["capacity_fresh_server_starts_from_driver_and_sequence"]=24

for r in range(1,7):
    for m in modes:
        prefix = f"r{r}-{m}"
        path = root/"latency"/(prefix+".jsonl")
        if not path.exists():
            partial.append([prefix,"missing"])
            continue
        rows = nodes(path)
        assert rows[0]["elf"]==elf and tuple(rows[0]["plan"])==sequence(r) and tuple(rows[0]["order"])==order(r,m)
        expect = [(a,t,c) for a in order(r,m) for t,c in [("started",None),*(("latency",x) for x in sequence(r)),("lifecycle",None)]]
        wanted = expect[:len(rows)-1]
        assert len(wanted) == len(rows)-1
        for line,(a,t,c) in zip(rows[1:],wanted):
            assert (line["arm"],line["record"],line.get("case"))==(a,t,c)
            assert line["round"]==r and line["mode"]==m and line["ordinal"]==order(r,m).index(a)
            if t=="started":
                assert line["actual_elf_sha256"]==elf[a]
                assert line["server_argv"][:3]==["taskset","-c","7"]
                pid = line["server_pid"]
                client = line["client_pid"]
                counts["rtt_server_starts"]+=1
            if t=="lifecycle":
                assert line["server_child_cpu_seconds"]>0 and line["client_lifecycle_cpu_ns"]>0
                life[r,m,a] = (line["server_child_cpu_seconds"]*1e9,line["client_lifecycle_cpu_ns"])
                counts["rtt_server_lifecycles_completed"]+=1
            if t!="latency":
                continue
            n=line["completed"]
            assert n==line["offered"]==100000 and line["depth"]==1 and line["oracle_errors"]==0
            assert line["raw_file"]==f"{prefix}-{a}-{c}.u64le.zlib"
            packed = load(path.parent/line["raw_file"])
            assert sha(packed)==line["stored_sha256"]
            buf = zlib.decompress(packed)
            assert len(buf)==n*8 and sha(buf)==line["raw_sha256"]
            ns=array.array("Q"); ns.frombytes(buf)
            if sys.byteorder != "little": ns.byteswap()
            sorted_ns=sorted(ns)
            assert 0 < ns[0] <= sorted_ns[-1] == line["max_ns"]
            assert min(ns)>0 and sum(ns)<=line["elapsed_ns"]
            # Integer nearest-rank on each exact 100k operation population; no rounded p*100 interpolation.
            met=basemetrics(line,n)
            for q,idx in (("p95",94999),("p99",98999),("p99.9",99899)):
                assert sorted_ns[idx]==line[f"rtt_{q}_ns"]
                met[q+"_ns"]=sorted_ns[idx]
            for at in ("before","after"):
                server=line["rss_pss_server_"+at]; user=line["rss_pss_client_"+at]
                assert server["pid"]==pid and user["pid"]==client and server["allowed_cpus"]==[7] and user["allowed_cpus"]==[8]
                for key in ("rss_kib","pss_kib","vmhwm_kib"):
                    for label,snapshot in (("server",server),("client",user)):
                        met[f"{label}_{at}_{key}"]=snapshot[key]
                    if key != "vmhwm_kib":
                        met["combined_"+at+"_"+key]=server[key]+user[key]
            raw["rtt",m,c,r][a]=met
            counts["rtt_verified_raw_files"]+=1
            counts["rtt_commands_from_lossless_samples"]+=n
        if len(expect)!=len(wanted):
            partial.append([prefix,f"{len(wanted)} of {len(expect)} arm events"])
        else:
            counts["rtt_paired_blocks_complete"]+=1

def breach(metric,x):
    if metric=="rate_per_s": return x < .95
    if metric in ("p95_ns","p99_ns","p99.9_ns"): return x>1.10
    return x>1.05

def fmt(num):
    return f"{num:.8g}"

pairrows=defaultdict(list)
for (panel,mode,case,r),group in sorted(raw.items()):
    if set(group)!=set(arms):
        continue
    # A completed pair may be visible inside an incomplete orchestration block; final certification requires the registered block set.
    for metric,B in group["baseline"].items():
        C=group["dynamic"][metric]
        pairrows[panel,mode,case,metric].append((r,B,C,C/B))
for (r,m,a),row in life.items():
    if a!="baseline" or (r,m,"dynamic") not in life: continue
    x,y=life[r,m,"dynamic"]
    for metric,B,C in (("server_lifecycle_cpu_ns",row[0],x),("client_lifecycle_cpu_ns",row[1],y),
                       ("total_lifecycle_cpu_ns",sum(row),x+y)):
        pairrows["rtt",m,"four-cases",metric].append((r,B,C,C/B))

summary=[]
with (out/"paired.csv").open("w") as pairs:
    w=csv.writer(pairs); w.writerow(["panel","mode","case","metric","round","run_order","baseline","candidate","candidate_over_baseline","crosses_threshold"])
    for (panel,mode,case,metric),vals in sorted(pairrows.items()):
        vals.sort()
        for r,B,C,x in vals:
            w.writerow([panel,mode,case,metric,r,"AB" if order(r,mode)==arms else "BA",fmt(B),fmt(C),fmt(x),int(breach(metric,x))])
        m=median(row[3] for row in vals)
        ords={k:[v[3] for v in vals if (order(v[0],mode)==arms)==(k=="AB")] for k in ("AB","BA")}
        summary.append(dict(panel=panel,mode=mode,case=case,metric=metric,n_pairs=len(vals),median=fmt(m),
                            median_baseline=fmt(median(x[1] for x in vals)),median_candidate=fmt(median(x[2] for x in vals)),
                            min=fmt(min(v[3] for v in vals)),max=fmt(max(v[3] for v in vals)),AB=fmt(median(ords["AB"])) if ords["AB"] else "",
                            BA=fmt(median(ords["BA"])) if ords["BA"] else "", median_crosses=int(breach(metric,m)),
                            adverse_rounds=" ".join(str(v[0]) for v in vals if breach(metric,v[3])),complete_planned_pairs=int(len(vals)==6)))
with (out/"summary.csv").open("w") as f:
    w=csv.DictWriter(f,fieldnames=list(summary[0]),lineterminator="\n");w.writeheader();w.writerows(summary)
pins = []
for declaration in ("inputs.sha256","latency-inputs.sha256"):
    for entry in (root/declaration).read_text().splitlines():
        expected_digest, item=entry.split(maxsplit=1)
        ref = Path(item)
        if not ref.is_absolute():
            ref = root/ref.relative_to("wire")
        if ref.exists():
            actual_digest=sha(ref.read_bytes())
            assert actual_digest == expected_digest, (ref,actual_digest,expected_digest)
            pins.append({"file":ref.name,"sha256":actual_digest,"checked":True})
        else:
            pins.append({"file":ref.name,"sha256":expected_digest,"checked":False})
matching_summary_metrics = {}
for panel,filename in (("capacity","CAPACITY-AUDIT.json"),("rtt","LATENCY-AUDIT.json")):
    f=root/filename
    if not f.exists(): continue
    u=json.loads(load(f)); matched=0
    metric_names={"commands_per_s":"rate_per_s", "server_ns_per_op":"server_cpu_ns_op",
                  "client_ns_per_op":"client_cpu_ns_op", "total_ns_per_op":"total_cpu_ns_op"}
    for role in ("server","client"):
        for suffix,key in (("end_rss_kib","rss_kib"),("end_pss_kib","pss_kib"),("lifetime_peak_rss_kib","vmhwm_kib")):
            metric_names[f"{role}_{suffix}"]=f"{role}_after_{key}"
    metric_names.update({f"rtt_{q}_ns":q+"_ns" for q in ("p95","p99","p99.9")})
    assert set(u)=={m+"/"+c for m in modes for c in cases}
    for cell,item in u.items():
        m,c=cell.split("/")
        for k,v in item["metrics"].items():
            pairs=sorted(pairrows[panel,m,c,metric_names[k]])
            assert len(pairs)==6
            for j,name in ((1,"reference"),(2,"candidate"),(3,"ratio")):
                values=[p[j] for p in pairs]
                assert v[name]["rounds"]==values and v[name]["median"]==median(values)
                assert v[name]["min"]==min(values) and v[name]["max"]==max(values)
            assert v["breach"]==breach(metric_names[k],v["ratio"]["median"])
            matched+=1
    matching_summary_metrics[filename]=matched
for source in ("PRE-REG.md","run-capacity.sh","latency.py","run-latency.sh","inputs.sha256","latency-inputs.sha256"):
    load(root/source)
(out/"inputs.json").write_text(json.dumps(dict(sorted(manifests.items())),indent=2)+"\n")
report=dict(counts=dict(counts),rtt_incomplete_blocks=partial,identity=provenance,
            pinned_driver_inputs=pins,all_planned_rtt_blocks_complete=counts["rtt_paired_blocks_complete"]==12,
            matched_user_summary_metrics=matching_summary_metrics,source_file_count=len(manifests),algorithm="paired candidate/reference per r,mode,case; median across pairs; units indicated in field names")
(out/"verification.json").write_text(json.dumps(report,indent=2)+"\n")
print(json.dumps(report))
