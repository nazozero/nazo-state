"""Reduce matched repetitions; all latencies include only the operation, never the final fence."""
import csv
import json
import statistics
import sys
from pathlib import Path

def paired(directory):
    rows=[json.loads(line) for line in (directory/"rounds.jsonl").read_text().splitlines()]
    idx={(r["w"],r["size"],r["read"],r["rep"],r["arm"]):r for r in rows}
    cells=sorted({(r["w"],r["size"],r["read"]) for r in rows})
    pairs=[("whole","drain"),("written","drain"),("direct","drain"),("stage","direct"),("stage","kevy"),("whole","kevy")]
    with (directory/"pairs.csv").open("w",newline="") as f:
        out=csv.writer(f)
        out.writerow(["writers","bytes","read_percent","candidate","reference","rep","fenced_speedup","prefence_speedup","p999_ratio"])
        for c in cells:
            for a,b in pairs:
                ratios=[]
                for r in sorted({v["rep"] for v in rows}):
                    x,y=idx[c+(r,a)],idx[c+(r,b)]
                    values=[y["fenced_ns"]/x["fenced_ns"],y["ops_ns"]/x["ops_ns"],x["p999_ns"]/y["p999_ns"]]
                    out.writerow([*c,a,b,r,*[round(n,4) for n in values]])
                    ratios.append(values)
                out.writerow([*c,a,b,"median",*[round(statistics.median(col),4) for col in zip(*ratios)]])
if __name__=="__main__":paired(Path(sys.argv[1]))
