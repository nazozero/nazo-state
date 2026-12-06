import itertools,json,math
from pathlib import Path
from statistics import median
roots=[Path(str(n)) for n in (15962844881,15963865391,15963511050,15963950049)]
def calc(name,key,filters,k):
    global_rank=[0,0,0]
    for root in roots:
        lines=[json.loads(s) for s in (root/(name+".jsonl")).read_text().splitlines()]
        by={(r["round"],r["arm"],r[key]):r for r in lines}
        assert len(lines)==len(by)==36
        assert set(by)==set(itertools.product(range(6),("main-a","main-b","recovery-trim"),filters))
        if name=="mixed":
            assert all(r["small"]==100000 and r["cycles"]==(125 if r["period"] else 0) for r in lines)
        else:
            assert all(r["ops"]==1024 and r["reopened_keys"]==4 for r in lines)
        ids={path:sha for sha,path in (s.split() for s in (root/"executable-sha256.txt").read_text().splitlines())}
        assert ids["main-a"]==ids["main-b"]
        assert ids["main-a"]!=ids["recovery-trim"]
        seq=[tuple(by[i,a,filters[k]] for a in ("main-a","main-b","recovery-trim")) for i in range(6)]
        metric="schedule_p999_ns" if name=="mixed" else "p99_ns"
        vals=[tuple(r[metric] for r in v) for v in seq]
        ranks=[0,0,0]
        for a,b,c in vals:
            ranks[(c>a)+(c>b)]+=1
        global_rank=[a+b for a,b in zip(global_rank,ranks)]
        ratios=[c/math.sqrt(a*b) for a,b,c in vals]
        print(root,name,filters[k],f"main-a/main-b/candidate med ms: {tuple(round(median(v[i] for v in vals)/1e6,3) for i in range(3))}",
            f"candidate best/middle/worst: {ranks}",
            f"candidate median ratio: {median(ratios):.3f}",
            f"main A/A: {min(b/a for a,b,c in vals):.3f}–{max(b/a for a,b,c in vals):.3f}")
    print("pooled ranks",global_rank)
for i in range(2): calc("mixed","period",(0,20000000),i)
for i in range(2): calc("sync","width",(64,16384),i)
