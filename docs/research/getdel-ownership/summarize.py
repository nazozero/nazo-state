"""Validate raw rows, then summarize round-wise comparisons. Run after run.py finishes."""
import csv
import itertools
from pathlib import Path
from statistics import median

here=Path(__file__).parent
def read(file):
    with (here/file).open() as f: return list(csv.DictReader(f))
def export(file,rows):
    with (here/file).open('w') as f:
        w=csv.DictWriter(f,list(rows[0])); w.writeheader(); w.writerows(rows)
rows=read('primary.csv')+read('panel.csv')+read('native.csv')
assert len(rows)==156+360+12
metrics={'Mops':lambda r:int(r['n'])/(int(r['wall_ns'])*0.001),
         'CPU_ns':lambda r:int(r['process_ns'])/int(r['n']),
         'worker_ns':lambda r:int(r['worker_ns'])/int(r['n']),
         'RSS_MiB':lambda r:int(r['rss_kib'])/1024,
         'PSS_MiB':lambda r:int(r['pss_kib'])/1024,
         **{p:lambda r,p=p:int(r[p]) for p in ('p95','p99','p999')}}
def trim(x):return round(x,6)
out=[]; pair=[]
for (op,t),group in itertools.groupby(sorted(rows,key=lambda r:(r['op'],r['t'])),lambda r:(r['op'],r['t'])):
    table={(r['arm'],bool(int(r['stride'])),int(r['rep'])):r for r in group}
    nround=6 if op in ('delete','getdel') else 3
    for arm in sorted(set(k[0] for k in table)):
        row=dict(op=op,threads=t,arm=arm,rounds=nround)
        for k,f in metrics.items():
            row[k]=trim(median(f(table[arm,k.startswith('p'),i]) for i in range(nround)))
        out.append(row)
    for a,b in (('B','K'),('D','B'),('D','K'),('KD','K')):
        if (a,False,0) not in table or (b,False,0) not in table: continue
        row=dict(op=op,threads=t,numerator=a,denominator=b,rounds=nround)
        for k,f in metrics.items():
            q=k.startswith('p')
            values=[f(table[a,q,i])/f(table[b,q,i]) for i in range(nround)]
            row[k]=trim(median(values)); row[k+'_range']=f'{min(values):.4f}..{max(values):.4f}'
            row[k+'_wins']=sum((v>1 if k=='Mops' else v<1) for v in values)
        pair.append(row)
export('interfaces-absolute.csv',out); export('interfaces-paired.csv',pair)
