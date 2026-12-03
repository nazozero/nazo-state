import csv,statistics as st
from pathlib import Path
root=Path(__file__).parent
for host in ['0js','78t','bad']:
    data=list(csv.DictReader((root/host/'split.csv').open()))
    for case in dict.fromkeys(r['case'] for r in data):
        rows=[r for r in data if r['case']==case]
        a,b=[[r for r in rows if r['arm']==arm] for arm in ('base','candidate')]
        def column(key,scale=1):return [st.median(int(r[key]) for r in arm)/scale for arm in (a,b)]
        x,y=column('ns',1e6)
        print(host,case,'ms',round(x,3),round(y,3),'absRatio',round(y/x,4),'pairedRatio',round(st.median(int(rb['ns'])/int(ra['ns']) for ra,rb in zip(a,b,strict=True)),4),
            'MiB',*[round(v,2) for v in column('peak_kib',1024)],'lifecycleMs',*[round(v,2) for v in column('lifecycle_ns',1e6)],
            'wins',sum(int(rb['ns'])<int(ra['ns']) for ra,rb in zip(a,b)))

