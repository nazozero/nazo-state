"""Print per-implementation medians over independent rounds; P99s are not pooled."""
import csv
import statistics
import sys
from collections import defaultdict
rows=defaultdict(list)
with open(sys.argv[1]) as source:
    for row in csv.DictReader(source):
        rows[row["case"],row["engine"]].append(row)
def med(records,key):
    values=[int(row[key]) for row in records if row[key]]
    return statistics.median(values) if values else ""
out=csv.writer(sys.stdout)
out.writerow("case engine rounds ops_s cpu_ns_op p50_ns p99_ns median_max_ns pss_mib disk_bytes allocated_bytes inside_checkpoint".split())
for (case,engine),records in rows.items():
    throughput=statistics.median(int(x["operations"])*1e9/int(x["wall_ns"]) for x in records)
    cpu=[int(x["cpu_ns"])/int(x["operations"]) for x in records if x["cpu_ns"]]
    out.writerow([case,engine,len(records),round(throughput,2),round(statistics.median(cpu),2) if cpu else "",
        med(records,"p50_ns"),med(records,"p99_ns"),med(records,"max_ns"),round(med(records,"pss_kib")/1024,2),
        med(records,"disk_bytes"),med(records,"allocated_bytes"),med(records,"inside_checkpoint")])
