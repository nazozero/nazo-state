#!/usr/bin/env python3
"""Report all completed rows and independent paired ratios for Stage83 Sync."""
import csv
import json
from pathlib import Path
import statistics
import sys

Q=Path(sys.argv[1]) if len(sys.argv)>1 else Path.cwd()
FILES=[('reads-v2-plan.json','reads-v2.jsonl'),('pipeline-tail-plan.json','pipeline-tail.jsonl'),('sync-plan.json','sync.jsonl')]
METRICS=['ops_s','server_cpu_ns_op','client_cpu_ns_op','total_cpu_ns_op','server_rss_kib','server_pss_kib',
         'combined_rss_kib','combined_pss_kib','p95_ns','p99_ns','p999_ns']
def median(x):
    return statistics.median(x)
def outcome_ratio(metric,x):
    if metric=='ops_s' and x<0.95:
        return 'blocked-review'
    if metric.endswith(('cpu_ns_op','rss_kib','pss_kib')) and x>1.05:
        return 'blocked-review'
    if metric.startswith('p') and x>1.10:
        return 'blocked-review'
    return 'within-selected-bound'
def f(x):
    return f'{x:.3f}' if x is not None else '—'
def form(s):
    ms=s['metrics']
    q=dict(ops_s=s['throughput'],server_cpu_ns_op=s['server_cpu_ns']/s['ops'],
         client_cpu_ns_op=s['client_cpu_ns']/s['ops'],total_cpu_ns_op=s['combined_cpu_ns']/s['ops'])
    q.update({k:s['memory'][k] for k in ['server_rss_kib','server_pss_kib','combined_rss_kib','combined_pss_kib']})
    q.update({k:ms[k] for k in ['p95_ns','p99_ns','p999_ns']})
    return q
all_rows=[]
full=[]
with (Q/'SUMMARY.md').open('w', encoding='utf-8') as o:
    print('# Stage 83. Sync wire panels\n',file=o)
    print('Each row is a median over up to five separate service processes within one cell. Throughput-mode tails were not collected. Latency-mode timings include observer cost. TCP includes server queueing and application work from client send attempt to exact reply validation. No independent client admission queue was used. Write latency P99.9 is insufficient (1,536 samples per process). Counts are not pooled.\n',file=o)
    for pn,rn in FILES:
        if not (Q/pn).exists() or not (Q/rn).exists():
            print(f'Pending: {rn}.',file=o)
            continue
        plan=json.loads((Q/pn).read_text())
        raw=[json.loads(x) for x in (Q/rn).read_text().splitlines() if x.strip()]
        recorded=[r for r in raw if r['status']=='recorded']
        print(f'\n## {plan["mode"]}: {len(recorded)}/{len(plan["rows"])} recorded, {len(raw)-len(recorded)} failed\n',file=o)
        print('| Cell | Work | B | Clients | Depth | Pass | Arm | N | ops/s | Server / client / total CPU ns/op | Server / combined RSS KiB | Server / combined PSS KiB | TCP P95 / P99 / P99.9 µs | samples/run |',file=o)
        print('|---:|---|---:|---:|---:|---|---|---:|---:|---:|---:|---:|---:|---:|',file=o)
        for r in recorded:
            x=form(r)
            assert r['errors']==0 and r['completed']==r['ops']
            assert r['metrics']['p999_ns'] is None or r['metrics']['samples']>=100000
            assert r['metrics']['samples']==(r['ops']//r['depth'] if r['pass_name']=='latency' else 0)
            assert r['live_oracle_keys']==(64 if r['key_count']==128 else r['key_count'])
            if r['work']=='replace':
                assert r['reopen_oracle_keys']==r['key_count']
            z={k:r[k] for k in ['id','plan_sha256','elf_sha256','cell','rep','position','arm','work','value','clients','key_count','depth','pass_name','ops','live_oracle_keys','client_lifecycle_cpu_ns','server_lifecycle_cpu_ns','total_lifecycle_cpu_ns','lifecycle_wall_ns','errors','disk_file_bytes','memory_observations']}
            z.update(x,panel=plan['mode'],samples=r['metrics']['samples'],reopen_oracle_keys=r.get('reopen_oracle_keys'))
            all_rows.append(z)
        for cell in sorted({r['cell'] for r in recorded}):
            rs=[r for r in recorded if r['cell']==cell]
            for a in plan['binaries']:
                xs=[form(r) for r in rs if r['arm']==a]
                if not xs:
                    continue
                first=rs[0]
                val=lambda k: median([x[k] for x in xs]) if all(x[k] is not None for x in xs) else None
                cpus=' / '.join(f(val(k)) for k in ['server_cpu_ns_op','client_cpu_ns_op','total_cpu_ns_op'])
                rss=' / '.join(f(val(k)) for k in ['server_rss_kib','combined_rss_kib'])
                pss=' / '.join(f(val(k)) for k in ['server_pss_kib','combined_pss_kib'])
                tail=' / '.join(f(val(k)/1000 if val(k) is not None else None) for k in ['p95_ns','p99_ns','p999_ns'])
                print(f'| {cell} | {first["work"]} | {first["value"]} | {first["clients"]} | {first["depth"]} | {first["pass_name"]} | {a} | {len(xs)} | {f(val("ops_s"))} | {cpus} | {rss} | {pss} | {tail} | {first["metrics"]["samples"]} |',file=o)
            for b in plan['binaries']:
                if b=='candidate':
                    continue
                for k in METRICS:
                    ratios=[]
                    reps=[]
                    for rep in range(5):
                        pair={r['arm']:form(r) for r in rs if r['rep']==rep}
                        if 'candidate' not in pair or b not in pair:
                            continue
                        x,y=pair['candidate'][k],pair[b][k]
                        if x is None or y is None:
                            continue
                        assert y>0
                        ratios.append(x/y)
                        reps.append(rep)
                    if not ratios:
                        continue
                    med=median(ratios)
                    full.append(dict(panel=plan['mode'],cell=cell,work=rs[0]['work'],value=rs[0]['value'],
                         clients=rs[0]['clients'],depth=rs[0]['depth'],pass_name=rs[0]['pass_name'],
                         comparator=b,metric=k,n=len(ratios),median=med,minimum=min(ratios),maximum=max(ratios),
                         favorable=sum(x>1 for x in ratios) if k=='ops_s' else sum(x<1 for x in ratios),
                         ratio_reps=json.dumps(reps),ratios=json.dumps(ratios),
                         gate=outcome_ratio(k,med) if len(ratios)==5 else 'incomplete-pairs'))
    print('\n## Candidate / comparator. Per-run paired medians\n',file=o)
    print('| Panel / cell | Comparator | Throughput | Server CPU | Total CPU | Combined RSS | Combined PSS | TCP P95 | TCP P99 | TCP P99.9 | Complete pairs |',file=o)
    print('|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|',file=o)
    for panel,c,b in dict.fromkeys((x['panel'],x['cell'],x['comparator']) for x in full):
        vals={x['metric']:x for x in full if (x['panel'],x['cell'],x['comparator'])==(panel,c,b)}
        keys=['ops_s','server_cpu_ns_op','total_cpu_ns_op','combined_rss_kib','combined_pss_kib','p95_ns','p99_ns','p999_ns']
        print('| '+f'{panel} / {c} | {b} | '+' | '.join(f(vals[k]['median']) if k in vals else '—' for k in keys)+f' | {vals["ops_s"]["n"]} |',file=o)
    print('\nExact per-round and per-repeat data in wire-rounds.csv and wire-ratios.csv. For all non-time read cells, unavailable tails are a missing acceptance dimension. These guest comparisons do not establish physical allocation, failure-path equivalence or power-loss qualification.',file=o)
for fn, rs in [('wire-rounds.csv',all_rows),('wire-ratios.csv',full)]:
    if rs:
        with (Q/fn).open('w',newline='') as fout:
            w=csv.DictWriter(fout,fieldnames=list(rs[0]))
            w.writeheader()
            w.writerows(rs)

