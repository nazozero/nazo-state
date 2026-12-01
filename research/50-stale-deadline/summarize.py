"""Recompute pairwise results and enforce advertised sweep/visibility conditions."""
import csv
import json
from pathlib import Path
from statistics import median

ROOT = Path(__file__).resolve().parent
OUT = ROOT / "results"

def save(name, rows):
    with (OUT/name).open("w") as f:
        w = csv.DictWriter(f,rows[0])
        w.writeheader()
        w.writerows(rows)

rows = [json.loads(x) for x in (OUT/'panel.jsonl').read_text().splitlines()]
assert len(rows)==len({(r["rep"],r["variant"],r["mode"],r["workers"]) for r in rows})
summary = []
for mode,w in sorted({(r['mode'],r['workers']) for r in rows}):
    arms = {}
    for arm in ['baseline','candidate']:
        g = sorted([r for r in rows if (r['variant'],r['mode'],r['workers'])==(arm,mode,w)],key=lambda r:r['rep'])
        for r in g:
            assert r['drain_examined']==r['drain_removed']==0
            if mode in ('stale-renew','stale-cancel') and arm=='candidate':
                assert r['examined']==r['removed']==0
            assert r['samples']>=100000
            assert r['removed']==({'far-majority':r['keys']//100,'sparse':r['ttl_keys'],'burst':r['keys'],'stagger':(r['ttl_keys']+3)//4}.get(mode,0))
            r['throughput']=r['ops']*1e9/r['region_wall_ns']
            r['region_cpu_op']=r['region_cpu_ns']/r['ops']
            r['life_cpu_ms']=(r['proc_user_us']+r['proc_sys_us'])/1000
        arms[arm]=g
    b,c=arms.values()
    assert [r['rep'] for r in b]==[r['rep'] for r in c] and len(b)>=4
    for metric in ['examined','removed','sweep_wall_ns','sweep_thread_cpu_ns','assign_cpu_ns','reschedule_cpu_ns','throughput','region_cpu_op','fg_thread_cpu_ns','life_cpu_ms','pss_pre_kib','pss_post_kib','peak_rss_kib','drop_cpu_ns','p95_ns','p99_ns','p999_ns']:
        bv=[r[metric] for r in b]; cv=[r[metric] for r in c]
        ratios=[y/x for x,y in zip(bv,cv) if x]
        summary.append(dict(mode=mode,workers=w,metric=metric,pairs=len(bv),base_median=median(bv),candidate_median=median(cv),median_pair_ratio=median(ratios) if ratios else '',min_pair_ratio=min(ratios) if ratios else '',max_pair_ratio=max(ratios) if ratios else '',candidate_higher=sum(y>x for x,y in zip(bv,cv))))
save('panel-summary.csv',summary)

def read(n): return list(csv.DictReader((OUT/n).open()))
process=read('open-process.csv'); events=read('open-events.csv')
assert len(process)==16 and len(events)==160
summary=[]
for rate in [60000,240000]:
    for arm in ['baseline','candidate']:
        ps=[r for r in process if int(r['rate'])==rate and r['arm']==arm]
        es=[r for r in events if int(r['rate'])==rate and r['arm']==arm]
        assert len(ps)==4 and len(es)==40
        assert all((int(r['examined'])==0)==(arm=='candidate') for r in es)
        out=dict(rate=rate,arm=arm,runs=len(ps),sweeps=len(es))
        for key in ['api_p95_ns','api_p99_ns','api_p999_ns','e2e_p95_ns','e2e_p99_ns','e2e_p999_ns','maintenance_thread_cpu_ns','panel_cpu_ns','wait4_cpu_ns','last_ns','pss_end','maxrss_kib']:
            out[key]=median(int(r[key]) for r in ps)
        for key in ['examined','wall_ns','sweep_cpu_ns','arm_cpu_ns']:
            out['event_'+key]=median(int(r[key]) for r in es)
        summary.append(out)
save('open-summary.csv',summary)
print(len(rows),'closed-loop processes;',len(process),'open-loop processes;',len(events),'timed sweeps')
