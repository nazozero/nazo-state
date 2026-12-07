"""Report within-round comparisons of each candidate path to each old embedded API."""
import csv
import statistics
import sys
from collections import defaultdict

groups = defaultdict(dict)
with open(sys.argv[1]) as source:
    for row in csv.DictReader(source):
        row['ops_s'] = int(row['count']) * 1e9 / int(row['elapsed_ns'])
        case = tuple(row[f] for f in ('operation','mode','key','pattern'))
        groups[case][int(row['round']),row['variant'],row['api']] = row

out = csv.writer(sys.stdout)
out.writerow(['operation','mode','key','pattern','main_api','candidate_api','metric','rounds',
              'main_median','candidate_median','paired_ratio_median','paired_min','paired_max','candidate_gt_main'])
metrics = ('ops_s','elapsed_ns','cpu_ns','p50_ns','p99_ns','p999_ns','pss_kib','rss_high_kib')
for case,data in groups.items():
    rounds = sorted({r for r,v,a in data})
    candidates = sorted({a for r,v,a in data if v=='candidate'})
    for old in ('generic','explicit'):
        for new in candidates:
            for metric in metrics:
                a = [float(data[r,'main',old][metric]) for r in rounds]
                b = [float(data[r,'candidate',new][metric]) for r in rounds]
                if min(a)==0: continue
                ratios = [y/x for x,y in zip(a,b)]
                out.writerow([*case,old,new,metric,len(a),statistics.median(a),statistics.median(b),
                              statistics.median(ratios),min(ratios),max(ratios),sum(y>x for x,y in zip(a,b))])
