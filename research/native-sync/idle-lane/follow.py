"""Derive the second registered screen from the saved idle-lane observer."""
from pathlib import Path
import sys
source,dest=map(Path,sys.argv[1:])
dest.mkdir()
s=(source/"run.py").read_text()
a='    for rep in range(4):\n        for phase in phases:\n            for spill in ((0,1) if rep%2==0 else (1,0)):jobs.append((kind,rep,phase,spill))'
b='    for rep,order in enumerate(((0,1,"sticky"),(1,"sticky",0),("sticky",0,1))):\n        for phase in phases:\n            for spill in order:jobs.append((kind,rep,phase,spill))'
assert s.count(a)==1
# Keep summaries instead of the full per-process HDR.
s=s.replace(a,b).replace('write=row["roles"]["write"]["api"]','write={k:v for k,v in row["roles"]["write"]["api"].items() if k!="buckets"}')
(dest/"run.py").write_text(s)
s=(source/"prepare.py").read_text()
a='std::env::var("NAZO_STUDY_IDLE_LANE").as_deref()!=Ok("1")'
assert s.count(a)==1
(dest/"prepare.py").write_text(s.replace(a,'std::env::var("NAZO_STUDY_IDLE_LANE").as_deref()==Ok("0")'))
s=(source/"remote.sh").read_text()
(dest/"remote.sh").write_text(s.replace("NAZO_STUDY_IDLE_LANE=1","NAZO_STUDY_IDLE_LANE=sticky"))
