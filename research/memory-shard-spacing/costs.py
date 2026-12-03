from pathlib import Path
from statistics import median
from collections import defaultdict
import json, re
root=Path(__file__).resolve().parent
hosts=("0js","78t","bad")
for suite,count in (("persist",32),("remove",16)):
    cells=defaultdict(dict)
    for host in hosts:
        rows=[json.loads(l) for l in (root/f"{host}-{suite}.jsonl").read_text().splitlines()]
        assert len(rows)==count
        for r in rows:
            assert not r["status"]
            group=(r["mode"],r["size"]) if suite=="persist" else ("remove",r["jem"])
            cells[group,r["arm"]][host,r["r"]]=r["m"]
    aa,bb=("base","split") if suite=="persist" else ("split.elf","direct-remove")
    for (group,arm),c in cells.items():
        if arm!=bb:continue
        base=cells[group,aa]
        for col in (("wall_ns","cpu_ns","life_ns") if suite=="persist" else ("ops_s","cpu_ns_op")):
            def calc(v):
                if col=="wall_ns":return v["operations"]*1e9/v[col]
                if col=="cpu_ns":return v[col]/v["operations"]
                if col=="life_ns":return v[col]/1e6
                return v[col]
            ds=[calc(v)/calc(base[p]) for p,v in c.items()]
            print(group,col,*(round(median(calc(v) for v in c.values()),3) for c in (base,c)),round(median(ds),4),sum(d>1 for d in ds))
tests=re.findall(r"test result: ok\. ([0-9]+) passed; ([0-9]+) failed; ([0-9]+) ignored",(root/"tests.log").read_text())
print("Tests passed/failed/ignored",tuple(sum(int(v[i]) for v in tests) for i in range(3)))
