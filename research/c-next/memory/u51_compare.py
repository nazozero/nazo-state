#!/usr/bin/env python3
"""Select existing #51 120k/s receipts after the frozen U verifier has checked original HDRs."""
import argparse,csv,json,statistics
from pathlib import Path

p=argparse.ArgumentParser()
p.add_argument("verified",type=Path)
p.add_argument("out",type=Path)
a=p.parse_args()
doc=json.loads(a.verified.read_text())
sha="b1e7e050cbab732b890120d487c89389d760f57d726966820131d616b900fe01"
assert doc["archive_sha256"]==sha and doc["mode"]=="memory"
rows=[r for r in doc["records"] if r["rate"]==120_000]
assert len(rows)==15 and {(r["rep"],r["engine"]) for r in rows}=={(rep,arm) for rep in range(5) for arm in ["nazo","redis","valkey"]}
methods=("producer_lateness","user_fifo","encode","tcp_request_wall","due_to_reply")
roles=("all","read","write")
cut={r["engine"]:[] for r in rows}
for r in rows:
    assert r["status"]=="recorded" and r["offered"]==r["completed"]==720_000 and r["dropped"]==0
    r["drained"]=r["completed"]-r["cutoff"]
    r["archive_sha256"]=sha
    for role in roles:
        assert all(r[f"{role}_{m}_n"]>=100_000 for m in methods)
    cut[r["engine"]].append(r["cutoff"])
def write(name,ls):
    with (a.out/name).open("w",newline="") as w:
        f=csv.DictWriter(w,list(dict.fromkeys(k for d in ls for k in d)))
        f.writeheader()
        f.writerows(ls)
write("u51-120k-recomputed.csv",rows)
d={(r["rep"],r["engine"]):r for r in rows}
metrics=[f"{role}_{m}_{q}" for role in roles for m in methods for q in ["p95","p99","p999"]]
ratios=[]
for opponent in ["redis","valkey"]:
    for m in ["server_cpu","client_cpu","total_cpu","generator_cpu",*metrics]:
        values=[d[rep,"nazo"][m]/d[rep,opponent][m] for rep in range(5)]
        ratios.append(dict(reference=opponent,metric=m,n=5,median_ratio=statistics.median(values),min_ratio=min(values),max_ratio=max(values),
             per_rep=" ".join(f"{r}:{v:.9f}" for r,v in enumerate(values)),
             nazo_median=statistics.median(d[rep,"nazo"][m] for rep in range(5)),
             reference_median=statistics.median(d[rep,opponent][m] for rep in range(5))))
write("u51-120k-ratios.csv",ratios)
for r in ratios:
    if r["metric"] in [f"read_{m}_{q}" for m in methods for q in ["p99","p999"]]:
        print(r["reference"],r["metric"],
              f"{r['median_ratio']:.3f} [{r['min_ratio']:.3f},{r['max_ratio']:.3f}]",
              f"{r['nazo_median']/1e6:.3f}ms / {r['reference_median']/1e6:.3f}ms")
print("cutoff",cut)

