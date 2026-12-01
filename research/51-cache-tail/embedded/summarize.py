#!/usr/bin/env python3
"""Regenerate compact receipts and report quantiles without dropping failed rows."""
import argparse,csv,gzip,hashlib,json
from collections import Counter
from pathlib import Path
P=argparse.ArgumentParser();P.add_argument('raw',type=Path);P.add_argument('out',type=Path)
a=P.parse_args();a.out.mkdir(parents=True,exist_ok=True)
process=[];events=[];windows=[];traces=[];episodes=[]
for p in sorted(a.raw.glob('*.json.gz')):
    v=json.load(gzip.open(p));c=v['config'];m=v['metrics'];rid=p.name.removesuffix('.json.gz')
    row={'id':rid,'engine':c['engine'],'work':c['work'],'seed':c['seed'],
         **{k:c[k] for k in ('rate','duration_ms','warmup_ms','keys','workers','hot_percent','ttl_ms','ttl_percent','spread_ms','maintenance_ms','value_bytes')},
         **{k:v[k] for k in ('expected_offered','semantic_checks_pass','cpu_accounting_qualified','completed_ops_per_second_including_drain','completed_before_deadline_per_second','process_cpu_ns_per_completed','cohort_native_cpu_ns_per_completed','request_drain_ns','warmup_backlog_ns','nominal_warmup_backlog_ns','arrival_shift_ns','ttl_hits','ttl_misses','expiry_armed','deadline_max_uncertainty_ns','resident_before_validation','final_payload_errors','warmup_errors')},
         'errors':m['errors'],'rss_before_kib':v['memory_before']['rss_kib'],'rss_after_kib':v['memory_after']['rss_kib'],
         'pss_before_kib':v['memory_before']['pss_kib'],'pss_after_kib':v['memory_after']['pss_kib'],
         'maintenance_n':len(v['background_events']),'maintenance_max_ns':max((e['duration_ns'] for e in v['background_events']),default=None),
         'maintenance_removed':sum((e['stats'] or {}).get('removed',0) for e in v['background_events']),
         'sha256':hashlib.sha256(p.read_bytes()).hexdigest()}
    for field,dim in [('start_to_finish','api'),('arrival_to_start','queue'),('arrival_to_finish','e2e')]:
        for q in ('p95_ns','p99_ns','p999_ns','max_ns'):row[dim+'_'+q]=m[field][q]
    process.append(row)
    for w in v['windows']:
        i=w['scheduled_window'];wm=w['metrics']
        # The inherited JSON has a literal 1000ms display label; index and counts
        # use configured window_ms. Recompute width directly from the schedule.
        start_ms=c['warmup_ms']+i*c['window_ms']
        end_ms=min(c['warmup_ms']+c['duration_ms'],start_ms+c['window_ms'])
        expected=(end_ms*c['rate']+999)//1000-(start_ms*c['rate']+999)//1000
        assert wm['offered']==expected,(rid,i,expected,wm['offered'])
        windows.append(dict(id=rid,start_ms=i*c['window_ms'],duration_ms=min(c['window_ms'],c['duration_ms']-i*c['window_ms']),
                     offered=wm['offered'],errors=wm['errors'],api_p95_ns=wm['start_to_finish']['p95_ns'],api_p99_ns=wm['start_to_finish']['p99_ns'],api_p999_ns=wm['start_to_finish']['p999_ns'],e2e_p99_ns=wm['arrival_to_finish']['p99_ns'],queue_p99_ns=wm['arrival_to_start']['p99_ns']))
    for e in v['background_events']:
        events.append(dict(id=rid,**{k:e[k] for k in ['scheduled_ns','start_ns','end_ns','duration_ns','error']},**(e['stats'] or {})))
    # Independent invariant checks; all measured scheduled jobs must be counted/drained.
    assert sum(x['metrics']['offered'] for x in v['windows'])==m['offered']==v['expected_offered']
    assert all(m[k]['samples']==m['offered'] for k in ['start_to_finish','arrival_to_start','arrival_to_finish'])
    if c['work']=='expiry':assert v['ttl_hits']+v['ttl_misses']==m['offered']-m['errors']
    if c['work']=='expiry' and c['engine'] not in ('noop',) and not v.get('official_auto_reaper'):
        assert c['keys']-row['maintenance_removed']==row['resident_before_validation']
for p in sorted(a.raw.glob('*.trace.csv.gz')):
    eng=p.name.split('.')[0]
    events_v=[e for e in events if e['id']==f'trace-0-{eng}']
    cfg=next(r for r in process if r['id']==f'trace-0-{eng}')
    measured_origin=cfg['arrival_shift_ns']+cfg['warmup_ms']*1_000_000
    seen=set();prev_late={};last_api={};counts=Counter()
    with gzip.open(p,'rt') as f:
        for r in csv.DictReader(f):
            if r['measured']!='1':continue
            w=int(r['worker']);job=int(r['job']);due=int(r['arrival_ns']);prev=int(r['previous_finish_ns']);gs=int(r['generator_start_ns']);ge=int(r['generator_end_ns']);ws=int(r['before_wait_ns']);we=int(r['after_wait_ns']);s=int(r['api_start_ns']);t=int(r['api_end_ns'])
            assert gs<=ge<=ws<=we<=s<=t and s>=due
            late=s-due>=50000
            starts=late and not prev_late.get(w,False)
            prev_late[w]=late
            prior_api=last_api.get(w)
            last_api[w]=t-s
            if not late:continue
            threshold=due+50000
            boundary=next((name for name,when in [('previous_completion',prev),('before_generator',gs),('inside_generator',ge),('before_wait',ws),('inside_pacing',we),('after_pacing_before_api',s)] if when>=threshold),'none')
            overlap=sum(e['start_ns']+measured_origin<=t and e['end_ns']+measured_origin>=s for e in events_v)
            counts["late",boundary]+=1
            if starts:counts["episode_starts",boundary]+=1
            if w in seen:continue
            seen.add(w)
            traces.append(dict(prior_api_ns=prior_api,engine=eng,worker=w,job=job,due_ns=due,queue_ns=s-due,api_ns=t-s,generator_ns=ge-gs,prior_end_minus_due_ns=prev-due,threshold_first_crossed_by=boundary,overlapping_maintenance_events=overlap))
    for (kind,b),count in sorted(counts.items()):
        episodes.append(dict(engine=eng,kind=kind,threshold_first_crossed_by=b,count=count))
def write(name,rows):
    if not rows:return
    cols=list(dict.fromkeys(k for row in rows for k in row))
    with (a.out/name).open('w',newline='') as f:
        w=csv.DictWriter(f,fieldnames=cols);w.writeheader();w.writerows(rows)
for name,rows in [('process.csv',process),('maintenance.csv',events),('windows.csv',windows),('trace-first.csv',traces),('trace-episodes.csv',episodes)]:write(name,rows)
print(f'{len(process)} processes, {len(events)} maintenance events, {len(windows)} windows, {len(traces)} traced first late starts')
