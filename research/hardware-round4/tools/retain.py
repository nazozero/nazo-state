#!/usr/bin/env python3
"""Keep compact per-run evidence; deduplicate repeated absent PMU descriptions."""
import argparse
import collections
import csv
import hashlib
import json
from pathlib import Path

def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("directory",type=Path)
    p.add_argument("--name",required=True)
    p.add_argument("--output",type=Path,default=Path(__file__).resolve().parents[1]/"results")
    args=p.parse_args()
    if not json.loads((args.directory/"integrity.json").read_text())["source_and_binary_unchanged_during_matrix"]:
        raise SystemExit("cannot retain an invalid source binding as accepted evidence")
    rows=list(csv.DictReader((args.directory/"rows.csv").open()))
    pmu_states={}
    semantics=json.loads((args.directory/"semantics.json").read_text())
    for row in rows:
        state=row.pop("pmu")
        row["pmu_status_id"]=pmu_states.setdefault(state,len(pmu_states))
    args.output.mkdir(parents=True,exist_ok=True)
    csv_path=args.output/(args.name+".csv")
    with csv_path.open("w",newline="")as f:
        writer=csv.DictWriter(f,fieldnames=rows[0].keys());writer.writeheader();writer.writerows(rows)
    provenance={"schema_version":1,"data_file":csv_path.name,
                "data_sha256":hashlib.sha256(csv_path.read_bytes()).hexdigest(),
                "row_counts":dict(collections.Counter(row["pass"]for row in rows)),
                "source":json.loads((args.directory/"source.json").read_text()),
                "matrix":json.loads((args.directory/"matrix.json").read_text()),
                "environment":json.loads((args.directory/"environment.json").read_text()),
                "integrity":json.loads((args.directory/"integrity.json").read_text()),
                "pmu_states":{str(v):json.loads(k)for k,v in pmu_states.items()},
                "semantics":semantics,
                "retention":"all per-run scalar aggregates retained; no individual latency samples, binaries or profiler dumps committed"}
    (args.output/(args.name+"-provenance.json")).write_text(json.dumps(provenance,indent=2)+"\n")
    print(json.dumps({"data":str(csv_path),"bytes":csv_path.stat().st_size,"rows":len(rows)}))

if __name__=="__main__":main()
