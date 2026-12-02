import csv,json,statistics as s
from pathlib import Path
base=Path(__file__).resolve().parent;p=base/'evidence/phase2-network-open/rounds.jsonl'
rows=[json.loads(x) for x in p.read_text().splitlines()];out=[];md=['# Fixed-arrival deployment costs','', 'Six rounds. CPU includes busy-spin producer, client and server. Throughput = completed / fully drained wall; it is not offered-rate success. Pxx are due-to-reply. Saturated/drop rows do not have equal completed work. RSS/PSS are summed sampled deployment peaks.','', '| work / offered/s | engine | completed/s | CPU ns/completed | RSS MiB | PSS MiB | P50 us | P95 us | P99 us | P99.9 us | total dropped |','|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|']
for cell in sorted({tuple(x['cell']) for x in rows}):
 for arm in ['nazo-wire','redis','valkey']:
  a=[x for x in rows if tuple(x['cell'])==cell and x['arm']==arm];v=[x['result'] for x in a]
  row={'work':cell[0],'rate':cell[1],'engine':arm,'rounds':len(a),'completed_s':s.median(x['completed']*1e9/x['wall_ns'] for x in v),
   'cpu_ns_completed':s.median((x['client_cpu_ns']+x['server_ticks']*10000000)/x['completed'] for x in v),
   'rss_kib':s.median(x['peak_rss_kib'] for x in a),'pss_kib':s.median(x['peak_pss_kib'] for x in a),
   **{k+'_ns':s.median(x['latency_ns'][4][k] for x in v) for k in ['p50','p95','p99','p999']},
   'dropped_total':sum(x['dropped'] for x in v),'after_cutoff_total':sum(x['completed']-x['before_cutoff'] for x in v)}
  for i,stage in enumerate(v[0]['ordered_stages']):
   values=[x['latency_ns'][i]['p999'] for x in v];row[stage+'_p999_ns_median']=s.median(values);row[stage+'_p999_ns_min']=min(values);row[stage+'_p999_ns_max']=max(values)
  out.append(row)
  md.append(f"| {cell[0]} / {cell[1]} | {arm} | {row['completed_s']:,.1f} | {row['cpu_ns_completed']:,.1f} | {row['rss_kib']/1024:.2f} | {row['pss_kib']/1024:.2f} | "+' | '.join(f"{row[k+'_ns']/1000:,.2f}" for k in ['p50','p95','p99','p999'])+f" | {row['dropped_total']:,} |")
with (base/'OPEN.csv').open('w',newline='') as f:
 w=csv.DictWriter(f,fieldnames=out[0]);w.writeheader();w.writerows(out)
(base/'OPEN.md').write_text('\n'.join(md)+'\n')
