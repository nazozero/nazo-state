"""Report per-round paired ratios against each old embedded access API."""
import csv, statistics, sys
from collections import defaultdict
by=defaultdict(dict)
for row in csv.DictReader(open(sys.argv[1])):
    row['ops_s']=int(row['count'])*1e9/int(row['elapsed_ns'])
    by[(row['operation'],row['mode'],row['key'],row['pattern'])][int(row['round']),row['variant'],row['api']]=row
w=csv.writer(sys.stdout)
w.writerow(['operation','mode','key','pattern','main_api','metric','rounds','main_median','candidate_median','paired_ratio_median','paired_min','paired_max','candidate_gt_main'])
for case,data in by.items():
    for api in ['generic','explicit']:
        runs=sorted({r for r,v,a in data})
        for metric in ['ops_s','elapsed_ns','cpu_ns','p50_ns','p99_ns','p999_ns','pss_kib','rss_high_kib']:
            a=[float(data[r,'main',api][metric]) for r in runs]
            b=[float(data[r,'candidate','explicit'][metric]) for r in runs]
            if min(a)==0:continue
            ratios=[y/x for x,y in zip(a,b)]
            w.writerow([*case,api,metric,len(runs),statistics.median(a),statistics.median(b),statistics.median(ratios),min(ratios),max(ratios),sum(y>x for x,y in zip(a,b))])
