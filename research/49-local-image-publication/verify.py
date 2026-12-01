"""Verify byte manifests, ACK monotonicity and every scheduling percentile from the lossless trace."""
import csv, gzip, hashlib, json, math, statistics, struct, subprocess
from pathlib import Path
base=Path(__file__).resolve().parent
subprocess.run(["sha256sum","--quiet","-c","SHA256SUMS"],cwd=base,check=True)
def read(path):
    with (base/path).open() as f: return list(csv.DictReader(f))
def ratio(rows,col,arm="local",control="production"):
    a={r["rep"]:float(r[col]) for r in rows if r["arm"]==arm}
    b={r["rep"]:float(r[col]) for r in rows if r["arm"]==control}
    return [a[k]/b[k] for k in sorted(a)]
def q(v,n):
    return sorted(v)[math.ceil(len(v)*n/1000)-1]
rows=read("evidence/performance.csv")
n=4096
spans=read("evidence/checkpoint-windows.csv")
# Reconstruct the exact timestamp triples in the original process order.
import io, sys
sys.path.insert(0,str(base/"perf"))
from pack import raw_blocks
with io.BytesIO(b"".join(raw_blocks(base/"evidence"))) as trace:
    for row in rows:
        events=list(struct.iter_unpack("<QQQ",trace.read(24*n)))
        assert len(events)==n
        step=10**9//int(row["rate"])
        identity=lambda r:tuple(r[k] for k in ("case","rate","rep","arm"))
        cuts=[(int(r["start_ns"]),int(r["end_ns"])) for r in spans if identity(r)==identity(row)]
        assert len(cuts)==6 and all(a<=b for a,b in cuts)
        seqs={k:[] for k in ["response","api","sender","queue","read_api","write_api"]}
        during=on_time=0
        for i,(s,b,e) in enumerate(events):
            assert (due:=i*step)<=s<=b<=e
            during+=any(x<=s<y for x,y in cuts);on_time+=e<=n*step
            seqs["response"].append(e-due);seqs["api"].append(e-b)
            seqs["sender"].append(s-due);seqs["queue"].append(b-s)
            seqs["write_api" if row["case"]=="mixed" and not i%13 else "read_api"].append(e-b)
        assert during==int(row["sent_in_checkpoint"]) and on_time==int(row["on_time"])
        for name,vs in seqs.items():
            for p in (950,990,999):
                assert row[f"{name}_p{p}_ns"]==(str(q(vs,p)) if vs else "")
    assert not trace.read(1)
faults=read("evidence/cuts.csv")
assert len(faults)==56
for r in faults:
    previous=list(map(int,r["previous"].split("/")));states=list(map(int,r["reopened"].split("/")))
    got=list(map(int,r["acks"].split("/")));g=int(r["generation"])
    assert len(previous)==len(states)==12 and len(got)>=4
    assert all(states[i]==g for i in got)
    assert all(x in (previous[i],g) for i,x in enumerate(states))
for case,rate in sorted({(r["case"],r["rate"]) for r in rows}):
    group=[r for r in rows if r["case"]==case and r["rate"]==rate]
    metrics=["response_p950_ns","response_p990_ns","response_p999_ns","worker_cpu_ns","maintenance_cpu_ns","process_cpu_ns","reopen_wall_ns"]
    print(case,rate)
    for col in metrics:
        values=ratio(group,col)
        print(" ",col,[round(a,3) for a in values],"median",round(statistics.median(values),3))
print(f"verified {len(rows)*n} requests and {len(faults)} interrupted publications")
for extra_arm in [base/"extra",base/"extra/uncalibrated"]:
    with (extra_arm/"panel.csv").open() as f:
        by_id={(r["case"],int(r["round"]),r["arm"]):r for r in csv.DictReader(f)}
    for data in json.loads((extra_arm/"trace-manifest.json").read_text()):
        row=by_id[(data["case"],data["round"],data["arm"])]
        compressed=b"".join((extra_arm/"traces"/name).read_bytes() for name in data["parts"])
        assert hashlib.sha256(compressed).hexdigest()==data["gzip_sha256"]
        raw=gzip.decompress(compressed)
        assert hashlib.sha256(raw).hexdigest()==data["raw_sha256"]
        events=list(struct.iter_unpack("<QQQ",raw))
        assert len(events)==int(row["n"])==4096
        values=[end-i*125000 for i,(_,_,end) in enumerate(events)]
        assert all(int(row[f"response_p{p}_ns"])==q(values,p) for p in [950,990,999])
    assert len(by_id)==18
print("verified 73,728 additional matched-affinity requests and 73,728 separately archived pilot requests")
model=json.loads(subprocess.check_output([sys.executable,str(base/"proof/model.py")]))
assert model==json.loads((base/"proof/model.json").read_text())
range_receipt=json.loads((base/"range/receipt.json").read_text())
for arm in ["negative","fixed"]:
    for name in ["old","new"]:
        payload=(base/f"range/images/{arm}-{name}.wal").read_bytes()
        assert hashlib.sha256(payload).hexdigest()==range_receipt[arm][name]["sha256"]
witnesses=read("evidence/reopen.csv")
assert sum(r["returncode"]=="-9" for r in witnesses)==14
assert sum(r["tail"]=="full-crc" and r["returncode"]=="1" for r in witnesses)==13
print("verified model, repeated open interruptions, CRC refusals and range images")

import itertools
trace_lines=gzip.open(base/"evidence/account.log.gz","rt").read().splitlines()
amount=0
for i,header in enumerate(trace_lines):
    if header.startswith("=== small "):
        lines=itertools.takewhile(lambda s:not s.startswith("==="), trace_lines[i+1:])
        events=[s.split()[1:4] for s in lines if s.startswith("io ")]
        pattern=[["write","wal","20"],["write","wal","37"],["fdatasync","wal","0"]]
        assert sum(events[j:j+3]==pattern for j in range(len(events)-2))==12
        amount+=1
assert amount==3
print("verified 57-byte single-key frames and sync in all three arms")
