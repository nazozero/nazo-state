"""Summarize each arm across independent processes and pair by round, preserving all raw rows."""
import csv,statistics,sys
from pathlib import Path
root=Path(sys.argv[1])
rows=list(csv.DictReader((root/"performance.csv").open()))
for row in rows:
    row["achieved_ops_s"]=int(row["completed"])*1e9/int(row["drain_ns"])
    row["completed_at_cut_pct"]=int(row["on_time"])*100/int(row["completed"])
    row["window_cpu_ns_per_op"]=int(row["open_window_cpu_ns"])/int(row["completed"])
metrics="response_p950_ns response_p990_ns response_p999_ns api_p999_ns read_api_p999_ns write_api_p999_ns process_cpu_ns worker_cpu_ns maintenance_cpu_ns window_cpu_ns_per_op checkpoint_wall_ns reopen_wall_ns reopen_cpu_ns peak_rss_kib achieved_ops_s completed_at_cut_pct sent_in_checkpoint final_wal_bytes".split()
with (root/"summary.csv").open("w",newline="") as f:
    out=csv.writer(f);out.writerow("case rate metric prod_median encoder_median local_median local_prod_pair_median local_encoder_pair_median lower_than_prod_of_six local_prod_ratios".split())
    for case,rate in sorted({(r["case"],r["rate"]) for r in rows}):
        for metric in metrics:
            arms=[[float(r[metric]) for r in rows if r["case"]==case and r["rate"]==rate and r["arm"]==arm and r[metric]!=""] for arm in ("production","encoder","local")]
            if not arms[0]:continue
            ratios=[x/y for x,y in zip(arms[2],arms[0]) if y]
            other=[x/y for x,y in zip(arms[2],arms[1]) if y]
            out.writerow([case,rate,metric,*[statistics.median(a) for a in arms],statistics.median(ratios),
                          statistics.median(other),sum(r<1 for r in ratios),"/".join(f"{r:.6f}" for r in ratios)])
