"""Predeclare the complete hit-consumer panel, record per-process aggregate rows only."""
from pathlib import Path
import hashlib,json,itertools,os,subprocess,sys
exe=Path(sys.argv[1]).resolve()
out=Path(sys.argv[2]);out.mkdir()
jobs=[]
for keys,payload in [(65536,64),(8192,4096)]:
    for r in range(6):
        visits=["presence","length","first","ends"]
        seq=visits[r%4:]+visits[:r%4]
        if r%2:seq=seq[::-1]
        for j,visit in enumerate(seq):
            for engine in (("kevy","nazo") if (r+j)%2 else ("nazo","kevy")):
                jobs.append((keys,payload,r,visit,engine))
def digest(p):
    with open(p,"rb") as f:return hashlib.file_digest(f,"sha256").hexdigest()
(out/"plan.json").write_text(json.dumps(dict(elf=digest(exe),runner=digest(__file__),jobs=jobs,cpu=list(sorted(os.sched_getaffinity(0)))),separators=(",",":"))+"\n")
with (out/"rounds.jsonl").open("x") as log:
    for keys,payload,r,visit,engine in jobs:
        env=os.environ|dict(VISIT=visit,ACCEPTANCE_BLOCK=str(r),ACCEPTANCE_CPUS="0,1,2,3",READ_DOMAIN=str(keys))
        cmd=[str(exe),"--keys",str(keys),"--shards","256","--payload",str(payload),"--workload","read","--engine",engine]
        raw=subprocess.check_output(cmd,env=env)
        rows=[json.loads(s) for s in raw.splitlines()]
        assert sorted(x["mode"] for x in rows)==["none","sampled"] and all(x["ops"]==2097152 and x["engine"]==engine and x["visit"]==visit for x in rows)
        for x in rows:print(json.dumps(x,separators=(",",":")),file=log,flush=True)
