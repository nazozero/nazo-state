"""Generate the compact per-arm table and within-round paired ratios from panel.csv."""
import csv
import json
from pathlib import Path
import statistics
import sys

src=Path(sys.argv[1])
with (src/"panel.csv").open() as fp:
    rows=list(csv.DictReader(fp))
assert len(rows)==18
quantities={"on_time":1,"drain_ns":1e6,"open_window_cpu_ns":1e6,"process_cpu_ns":1e6,"peak_rss_kib":1024,
            "checkpoint_wall_ns":1e6,"maintenance_cpu_ns":1e6,"reopen_wall_ns":1e6,"reopen_cpu_ns":1e6,
            "response_p950_ns":1e6,"response_p990_ns":1e6,"response_p999_ns":1e6,
            "api_p999_ns":1e6,"sender_p999_ns":1e6,"queue_p999_ns":1e6,"writes_api_intersect_checkpoint":1,
            "end_wal_len":1}
summary=[]
pairs=[]
for case in ["no-checkpoint","ttl-mixed"]:
    arms={}
    for arm in ["production","encoder","local"]:
        r=sorted([x for x in rows if x["case"]==case and x["arm"]==arm],key=lambda x:int(x["round"]))
        assert len(r)==3 and sorted(int(x["order_in_cell"]) for x in r)==[1,2,3]
        arms[arm]=r
        summary.append(dict(case=case,arm=arm,**{k:statistics.median(float(x[k])/scale for x in r) for k,scale in quantities.items()}))
    for against in ["production","encoder"]:
        for k in quantities:
            nums=[float(a[k])/float(b[k]) for a,b in zip(arms["local"],arms[against]) if float(b[k])]
            if nums:
                pairs.append(dict(case=case,contrast="local/"+against,metric=k,n=len(nums),median=statistics.median(nums),per_round=nums))
(src/"summary.json").write_text(json.dumps({"medians":summary,"paired_ratios":pairs},indent=2)+"\n")
for row in summary:
    print(row["case"],row["arm"],*[f"{v:.2f}" for k,v in row.items() if k not in ["case","arm"]])
