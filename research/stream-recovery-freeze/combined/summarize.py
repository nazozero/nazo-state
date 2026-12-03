import csv, statistics, re
from pathlib import Path
root=Path(__file__).resolve().parent
def read(p):return list(csv.DictReader(p.open()))
for h in ('0js','78t','bad'):
    path=root/h
    rows=read(path/'paired.csv');cli=read(path/'cli.csv')
    print(h)
    for arm in ('old','new','kevy'):
        r=[x for x in rows if x['engine']==arm]
        metrics=[statistics.median(int(x[k]) for x in r)/scale for k,scale in [('open_ns',1e6),('open_hwm_kib',1024),('rss_kib',1024),('total_ns',1e6),('final_hwm_kib',1024)]]
        end=statistics.median(int(x['ns']) for x in cli if x['arm']==arm)/1e6
        print(arm,*(f'{v:.2f}' for v in [*metrics,end]))
    for metric,rs,armcol in [('open_ns',rows,'engine'),('total_ns',rows,'engine'),('ns',cli,'arm')]:
        for other in ['old','kevy']:
            pairs=[(int(next(x[metric] for x in rs if x[armcol]=='new' and x['round']==str(r))),int(next(x[metric] for x in rs if x[armcol]==other and x['round']==str(r)))) for r in range(6)]
            print(metric,other,'wins',sum(a<b for a,b in pairs),'of',len(pairs))
    for stage in ('resize','read','crc','decode','apply','replay'):
        ns=[int(x.split()[1]) for x in (path/'stages').read_text().splitlines() if x.startswith(stage+' ')]
        print(stage,round(statistics.median(ns)/1e6,2),end=' ')
    print()

