#!/usr/bin/env python3
import csv
import json
from pathlib import Path
import statistics as s

root = Path(__file__).resolve().parent
all_rows = []
pairs = []
for p in sorted((root / 'evidence').glob('*-pairs.jsonl')):
    data = [json.loads(line) for line in p.read_text().splitlines()]
    for case in sorted({x['case'] for x in data}):
        rows = [x for x in data if x['case'] == case]
        base = sorted([x for x in rows if x['variant']=='baseline'], key=lambda x:x['round'])
        cand = sorted([x for x in rows if x['variant']=='candidate'], key=lambda x:x['round'])
        assert len(base) == len(cand)
        for b,c in zip(base,cand):
            assert b['round']==c['round'] and b['ops']==c['ops'] and b['seed']==c['seed']
        b = base[0]
        label = f"{b['mode']}/{b['work']}/{b['bytes']}B/t{b['callers']}/{b['pass']}/n{b['ops']}/cp{b['maintenance']}"
        def throughput(x): return x['ops']*1e9/x['elapsed_ns']
        def cpu(x): return x['cpu_ns']/x['ops']
        tr = [throughput(c)/throughput(b) for b,c in zip(base,cand)]
        cr = [cpu(c)/cpu(b) for b,c in zip(base,cand)]
        pairs.append(dict(source=p.name, case=label, pairs=len(base), throughput=s.median(tr),
            throughput_range=[min(tr),max(tr)], throughput_wins=sum(x>1 for x in tr),
            cpu=s.median(cr), cpu_range=[min(cr),max(cr)], cpu_wins=sum(x<1 for x in cr)))
        for metric,minimum in [('p95_ns',200),('p99_ns',1000),('p999_ns',100000)]:
            if min(x['samples'] for x in rows)>=minimum:
                ratios=[c[metric]/b[metric] for b,c in zip(base,cand)]
                pairs[-1][metric]={'median':s.median(ratios),'range':[min(ratios),max(ratios)],
                    'wins':sum(x<1 for x in ratios)}
        for variant,group in [('baseline',base),('candidate',cand)]:
            row={'source':p.name,'case':label,'variant':variant,'rounds':len(group),
                 'throughput_ops_s':s.median(map(throughput,group)),
                 'cpu_ns_op':s.median(map(cpu,group)),
                 'allocations_op':s.median(x['allocations']/x['ops'] for x in group) if b['pass']=='alloc' else None,
                 'allocated_bytes_op':s.median(x['allocated_bytes']/x['ops'] for x in group) if b['pass']=='alloc' else None}
            for key in ['rss_kib','pss_kib','samples','ops','barrier_ns','checkpoint_ns',
                        'checkpoint_max_ns','wal_bytes','wal_peak_bytes','allocated_disk_bytes','drop_ns','reopen_ns']:
                row[key]=s.median(x[key] for x in group)
            for key,minimum in [('p95_ns',200),('p99_ns',1000),('p999_ns',100000)]:
                row[key]=s.median(x[key] for x in group) if min(x['samples'] for x in group)>=minimum else None
            all_rows.append(row)
(root/'PAIRS.json').write_text(json.dumps(pairs,indent=2)+'\n')
if all_rows:
    with (root/'TABLES.csv').open('w',newline='') as f:
        writer=csv.DictWriter(f,fieldnames=list(all_rows[0]));writer.writeheader();writer.writerows(all_rows)
lines=['# Absolute medians, separate measurement processes','',
       'Base = 1be418ac; candidate = e7a47216 runtime. CPU is whole-process work CPU/op.',
       'Final barriers/checkpoints are included in throughput and CPU; latency samples are API calls.',
       'P99.9 NA if <100000 samples per process. Full values, maintenance and recovery: TABLES.csv.', '',
       '|Case|Variant|op/s|CPU ns/op|RSS MiB|PSS MiB|P95 us|P99 us|P99.9 us|',
       '|---|---|---:|---:|---:|---:|---:|---:|---:|']
for r in all_rows:
    def n(key,scale=1):return 'NA' if r[key] is None else f"{r[key]/scale:,.3f}"
    lines.append(f"|{r['case']}|{r['variant']}|{r['throughput_ops_s']:,.0f}|{r['cpu_ns_op']:,.0f}|{n('rss_kib',1024)}|{n('pss_kib',1024)}|{n('p95_ns',1000)}|{n('p99_ns',1000)}|{n('p999_ns',1000)}|")
(root/'TABLES.md').write_text('\n'.join(lines)+'\n')
for p in pairs:
    if '/throughput/' in p['case']:
        print(p['case'],f"T={p['throughput']:.3f} {p['throughput_range']} wins={p['throughput_wins']}/{p['pairs']} CPU={p['cpu']:.3f}")
