"""Read a completed U hour or admission directory. No network or timing workload."""
import argparse
import hashlib
import json
import statistics
from pathlib import Path

def inspect(root):
    read=lambda name:json.loads((root/name).read_bytes())
    contract,raw,summary=map(read,['contract.json','driver.json','summary.json'])
    events=[json.loads(s) for s in (root/'samples.jsonl').read_bytes().splitlines()]
    samples={e['phase']:e for e in events if e['phase']!='minute'}
    ids=[e['executable_sha256'] for e in events if e['phase']=='service_identity']
    assert not ids or ids==[contract['candidate_sha256']]
    assert raw['commands_per_job']==1
    count=raw['completed']
    assert raw['offered']==contract['rate']*contract['seconds']==count+raw['dropped']
    assert 0<=raw['before_cutoff']<=count and raw['oracle_keys']==8192 and raw['errors']==0
    assert raw['ordered_stages']==['producer_lateness','user_fifo','encode','tcp_request_wall','due_to_reply']
    assert len(raw['latency_ns'])==len(raw['ordered_stages'])
    for h in raw['latency_ns']:
        assert h['count']==count and h['p95']<=h['p99']
        assert (h['p999'] is None)==(count<100000)
        assert h['p999'] is None or h['p999']>=h['p99']
    delivery=(count==raw['offered'] and raw['errors']==0 and raw['before_cutoff']>=.999*raw['offered']
              and raw['wall_ns']>=contract['seconds']*10**9)
    assert delivery==summary['delivery_gate']
    minutes=[e for e in events if e['phase']=='minute']
    assert [e['minute'] for e in minutes]==list(range(1,1+len(minutes)))
    ordered=[e for e in events if 'processes'in e]
    assert all(b['mono_start_ns']>=a['mono_end_ns'] for a,b in zip(ordered,ordered[1:]))
    for name in ['server','orchestrator','load']:
        proc=[e['processes'][name] for e in ordered if name in e['processes'] and 'start_ticks' in e['processes'][name]]
        assert len({(p['pid'],p['start_ticks']) for p in proc})<=1
    sentinel_windows=[e.get('sentinel',{}) for e in minutes]+[samples['sentinel_partial_window']['values']]
    sentinel_total=0
    for entry in sentinel_windows:
        if not entry:
            continue
        assert set(entry)=={'generator_ns','tcp_ns','e2e_ns'}
        ns={v['count'] for v in entry.values()}
        assert len(ns)==1 and all(0<=v['median_ns']<=v['max_ns'] for v in entry.values())
        sentinel_total+=next(iter(ns))
    assert sentinel_total==summary['sentinel_ok']
    drift={}
    for name,tol in [('server',1024),('load',8192)]:
        vals=[]
        for lo,hi in [(10,19),(50,59)]:
            a=[e['processes'][name]['pss_KiB'] for e in minutes if lo<=e['minute']<=hi and 'pss_KiB' in e['processes'].get(name,{})]
            vals.append(statistics.median(a) if len(a)==10 else None)
        if vals[0] is not None and vals[1] is not None:
            ok=vals[1]-vals[0]<=max(tol,vals[0]*.05)
            assert [summary['pss_drift'][name][k] for k in ['warm_KiB','late_KiB','pass_gate']]==[*vals,ok]
            drift[name]=dict(warm_KiB=vals[0],late_KiB=vals[1],pass_gate=ok)
    full=contract['seconds']==3600
    start=samples['listener_baseline']
    after=samples['after_close_65s' if full else 'after_close_1s']
    sock=after['tcp_by_service_port']
    fds=[e['processes']['server']['fd_count'] for e in [start,after]]
    queue_ok=(fds[0]==fds[1] and sock.get('server_state_0a_count')==1 and
              all(sock.get(f'{side}_state_01_count',0)==0 for side in ('server','client')) and
              all(sock.get(f'{side}_{way}_queue_B',0)==0 for side in ('server','client') for way in ('rx','tx')))
    assert fds==[summary['baseline_server_fd'],summary['recovery_server_fd']] and queue_ok==summary['fd_queue_recovery_gate']
    cpu={name:summary[name+'_lifecycle_cpu_s']*1e6/count for name in ['orchestrator','service','load_process']}
    hz=contract['clock_ticks_per_second']
    cpu_snapshots={}
    for name,key in [('orchestrator','orchestrator'),('server','service'),('load','load_process')]:
        records=[e['processes'][name] for e in ordered if 'utime_ticks' in e['processes'].get(name,{})]
        if not records:
            continue
        def ticks(r):
            return r['utime_ticks']+r['stime_ticks']
        delta=(ticks(records[-1])-ticks(records[0]))/hz
        reported=summary[key+'_lifecycle_cpu_s']
        assert delta>=0 and delta<=reported+.05
        cpu_snapshots[name]={'observed_seconds_inside_lifecycle':delta,'reported_full_lifecycle_seconds':reported}
    source_hashes={f:hashlib.sha256((root/f).read_bytes()).hexdigest() for f in ['contract.json','driver.json','samples.jsonl','summary.json']}
    return dict(source=contract.get('source'),mode=contract.get('mode'),rate=contract['rate'],seconds=contract['seconds'],live_elf_verified=bool(ids),
                service_elf=contract['candidate_sha256'], offered=raw['offered'],completed=count,cutoff=raw['before_cutoff'],
                completed_during_drain=count-raw['before_cutoff'],rejected=raw['dropped'],errors=raw['errors'],live_oracle_keys=raw['oracle_keys'],
                window_ns=raw['wall_ns'],drain_ns=max(0,raw['wall_ns']-contract['seconds']*10**9),
                throughput_completed_per_s=count*1e9/raw['wall_ns'],stages=dict(zip(raw['ordered_stages'],raw['latency_ns'])),
                stage_evidence='reported HDR summaries with count; no lossless bins or per-request timestamps in driver.json',
                phase_server_us_per_completed_op=raw['server_ticks']*1e6/hz/count,
                phase_driver_us_per_completed_op=raw['client_cpu_ns']/1e3/count,
                full_lifecycle_us_per_completed_op=cpu,full_lifecycle_total_us_per_completed_op=sum(cpu.values()),
                lifecycle_cpu_snapshot_crosscheck=cpu_snapshots,sample_minutes=len(minutes),interval_baseline_to_drained_seconds=(samples['load_drained_oracle_complete']['mono_start_ns']-start['mono_start_ns'])/1e9,
                pss=drift,fd_before_after=fds,recovery_gate=queue_ok,delivery_gate=delivery,
                sentinel_errors=summary['sentinel_errors'],sentinel_skipped=summary['sentinel_skipped'],sentinel_ok=summary['sentinel_ok'],
                hour_qualified=bool(full and len(minutes)>=60 and delivery and queue_ok and len(drift)==2 and all(x['pass_gate'] for x in drift.values())
                                    and not summary['sentinel_errors'] and not summary['sentinel_skipped']),sha256=source_hashes)
if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('roots',nargs='+',type=Path)
    print(json.dumps({str(root):inspect(root) for root in p.parse_args().roots},indent=2))
