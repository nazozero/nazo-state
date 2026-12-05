from pathlib import Path
from statistics import median
import csv,json,sys
p=Path(__file__).parent
def emit(f,rows):
 with (p/f).open('w',newline='',encoding='utf-8-sig') as o:
  wr=csv.DictWriter(o,list(dict.fromkeys(k for r in rows for k in r)));wr.writeheader();wr.writerows(rows)
q=p/'receipts' if (p/'receipts').is_dir() else p
def hload(tag):
 return [json.loads(l) for h in ('gb1','bfk') for l in (q/(h+'-'+tag+'.jsonl')).read_text().splitlines()]
def dualpanel(tag,selector,fields):
 rows=hload(tag);out=[];summ=[]
 for case,arms in selector.items():
  rr=[row for row in rows if row.get('case',row.get('width'))==case]
  if not rr:continue
  select={(r['host'],r['r'],r['arm']):r['m'] for r in rr}
  assert len(select)==24
  for metric,scale in fields[case].items():
   vals=[]
   for host in ('gb1','bfk'):
    for r in range(6):
     a,b=(select[host,r,arm][metric]/scale for arm in arms)
     vals.append(dict(case=case,metric=("reopen_ms" if metric=="reopen_ns" else metric),host=host,round=r+1,baseline=a,candidate=b,ratio=b/a))
   out+=vals;summ.append(dict(case=case,metric=("reopen_ms" if metric=="reopen_ns" else metric),baseline=median(v['baseline'] for v in vals),candidate=median(v['candidate'] for v in vals),paired=median(v['ratio'] for v in vals),low=min(v['ratio'] for v in vals),high=max(v['ratio'] for v in vals)))
 emit(tag+'-pairs.csv',out);emit(tag+'-absolute.csv',summ)
suffix=sys.argv[1] if len(sys.argv)>1 else ''
dualpanel('block'+suffix,{'scheduled':['base','new'],'verify':['base','new']},{'scheduled':{k:1 for k in ('ops_s','p99_us','p999_us','scheduled_p99_us','scheduled_p999_us')},'verify':{k:1 for k in ('qps','server_us','client_us','server_mib','client_mib')}})
