"""Recompute medians from matched full-workload rounds."""
from pathlib import Path
import csv,statistics as st,json
p=Path(__file__).resolve().parent
def paired(file,arm,fields,case=None):
    rows=list(csv.DictReader((p/file).open()))
    rows=[r for r in rows if case is None or r['case']==case]
    grouped={name:{int(r['round']):r for r in rows if r['arm']==name} for name in ('base',arm)}
    a,b=grouped.values()
    assert set(a)==set(b) and len(a)==5 and len(rows)==10
    for i in sorted(a):
        assert a[i]['position']!=b[i]['position']
        if 'reads' in a[i]:
            assert all(tuple(map(int,(r['reads'],r['writes'],r['checked'])))==(16000,4000,256) for r in (a[i],b[i]))
    out={}
    for field,unit in fields.items():
        x,y=([int(rows[i][field])/unit for i in sorted(rows)] for rows in (a,b))
        z=[k/j for k,j in zip(y,x)]
        out[field]={'base':st.median(x),'other':st.median(y),'absolute_median_ratio':st.median(y)/st.median(x),'paired':st.median(z),'ratios':z}
    return out
print(json.dumps({'U_write':paired('original/hot.csv','candidate',{'cpu_ns':20000,'write_p99':1},'write'),'interim_write':paired('interim/write.csv','fixed',{'cpu_ns':20000}), 'interim_checkpoint':paired('interim/large.csv','fixed',{'ns':1e6,'peak_kib':1024,'lifecycle_ns':1e6})},indent=2))
