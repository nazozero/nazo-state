from pathlib import Path
import json,statistics as s,csv
p=Path(__file__).parent
q=p/'receipts' if (p/'receipts').is_dir() else p
out=[]
for panel in ['block','placebo']:
 d=[json.loads(l) for h in ['gb1','bfk'] for l in (q/(h+'-'+panel+'.jsonl')).read_text().splitlines() if json.loads(l)['case']=='scheduled']
 m={(x['host'],x['r'],x['arm']):x['m'] for x in d}; assert len(m)==24
 for k in ['ops_s','p99_us','p999_us','lag_p99_us','lag_p999_us','scheduled_p99_us','scheduled_p999_us']:
  ratios=[m[h,r,'new'][k]/m[h,r,'base'][k] for h in ['gb1','bfk'] for r in range(6)]
  x=dict(panel=panel,metric=k,baseline=s.median(v[k] for (_,_,a),v in m.items() if a=='base'),candidate=s.median(v[k] for (_,_,a),v in m.items() if a=='new'),paired=s.median(ratios),min=min(ratios),max=max(ratios));out.append(x)
  if k in ['scheduled_p99_us','scheduled_p999_us','lag_p99_us','p99_us']: print(panel,k,*[round(x[a],3) for a in ['baseline','candidate','paired','min','max']])
with (p/'offered-attribution.csv').open('w',newline='')as f:w=csv.DictWriter(f,list(out[0]));w.writeheader();w.writerows(out)
