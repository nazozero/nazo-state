#!/usr/bin/env python3
"""Recompute compact same-ELF paired results and validate all preregistered rows."""
from pathlib import Path
from collections import Counter
import hashlib
import json
import statistics as st

Q=Path(__file__).resolve().parent
state={}
sha=lambda p:hashlib.file_digest(p.open('rb'),'sha256').hexdigest()
for name,n in [('count',18),('trace',6),('ablate',50)]:
    p=Q/f'{name}-plan.json'
    plan=json.loads(p.read_text())
    rs=[json.loads(x) for x in (Q/f'{name}.jsonl').read_text().splitlines()]
    assert len(plan['rows'])==len(rs)==n
    for pre,r in zip(plan['rows'],rs):
        assert all(r[k]==v for k,v in pre.items())
        assert r['status']=='recorded' and r['validated'] and r['errors']==0
        assert r['elf_sha256']==plan['bins'][r['arm']]['sha256']
        assert plan['wrapper']==sha(Q/'sync-next.py')
        assert r['plan_sha256']==sha(p)
        assert r['lifecycle_total_cpu_ns']==r['lifecycle_service_cpu_ns']+r['lifecycle_client_cpu_ns']
        if name=='count':
            assert r['completed']==768 and r['reopen_oracle_keys']==1024
            assert r['syscalls']['wal_sync']['fail']==0
            if r['arm']=='candidate' or r['clients']==1:
                assert r['syscalls']['wal_sync']['calls']==768
            else:
                assert r['syscalls']['wal_sync']['calls']<768
        elif name=='trace':
            assert r['completed']==4096 and r['trace_matched']>4000
        else:
            assert r['completed']==r['ops']
            n_samples=r['ops']//r['depth'] if r['pass_name']=='latency' else 0
            assert r['metrics']['samples']==n_samples
            assert (r['metrics']['p999_ns'] is not None)==(n_samples>=100000)
    state[name]=rs

print('# C-next Sync diagnostics and receive ablation\n')
print('All 74 preregistered rows completed with exact responses and identical plan/ELF identities. Normal timings and I/O instrumentation are separate. Closed-loop phase tracing begins at the attempted send, so an upstream client FIFO or the first overload event is unobserved.\n')
print('## Real append/sync calls. 768 checked 4KiB replacements per process\n')
print('| Callers | Arm | WAL/AOF writes each round | WAL/AOF syncs each round | Sync wall fraction range | Observed diagnostic ops/s median |')
print('|---:|---|---:|---:|---:|---:|')
for clients in (1,4):
    for a in ('candidate','redis','valkey'):
        rr=[r for r in state['count'] if r['clients']==clients and r['arm']==a]
        fmt=lambda k:'/'.join(str(r['syscalls'][k]['calls']) for r in rr)
        x=[r['syscalls']['wal_sync']['wall_ns']/r['elapsed_ns'] for r in rr]
        print(f"| {clients} | {a} | {fmt('wal_write')} | {fmt('wal_sync')} | {min(x):.3f}–{max(x):.3f} | {st.median(r['throughput'] for r in rr):.1f} |")
print('\nCounters observe successful real calls on the open WAL/AOF fd. The synchronization wall measurement includes thread scheduling while inside the call. No group commit modification. Timing numbers in this table are diagnostic and do not replace the frozen uninstrumented performance panel.\n')
print('## Pipeline32 batch stage trace\n')
print('| Arm / repetition | Exactly matched batches /4096 | recv return→send entry P95 µs | Maximum RTT µs | Largest segment of that batch |')
print('|---|---:|---:|---:|---|')
t=Counter()
for r in state['trace']:
    fast=r['matched_stages']['recv_to_send_ns']['0.95']/1000
    bad=r['top_12_matched'][0]
    keys={k for k in bad if k.endswith('_ns')}-{ 'rtt_ns','send_enter_ns','send_exit_ns'}
    for row in r['top_12_matched']:
        t[max(keys,key=row.__getitem__)]+=1
    stage=max(keys,key=bad.__getitem__)
    print(f"| {r['arm']} / {r['rep']} | {r['trace_matched']} | {fast:.3f} | {bad['rtt_ns']/1000:.3f} | {stage} |")
boundary=t['client_send_to_epoll_ready_ns']+t['send_to_client_reply_ns']
print(f'\nAmong the top 12 matched batches per process, {boundary}/72 largest measurable intervals were outside epoll-ready→server-send-complete. These intervals can include network effects or preemption. The trace does not provide engine-only latency or a scheduler join. The diagnostic 4096 batches/run do not qualify P99.9.\n')
print('## Same-ELF no recurrent zero-fill ablation\n')
print('| Work and observer | Arm | ops/s | Service / total CPU ns/op | Combined RSS/PSS KiB | P95/P99/P99.9 µs | Lifecycle total CPU ns/op |')
print('|---|---|---:|---:|---:|---:|---:|')
meta={}
metrics=dict(throughput=lambda r:r['throughput'],
             server_cpu=lambda r:r['server_cpu_ns']/r['ops'],
             total_cpu=lambda r:r['combined_cpu_ns']/r['ops'],
             rss=lambda r:r['memory']['combined_rss_kib'],
             pss=lambda r:r['memory']['combined_pss_kib'],
             p95=lambda r:r['metrics']['p95_ns'],p99=lambda r:r['metrics']['p99_ns'],
             p999=lambda r:r['metrics']['p999_ns'],
             lifecycle=lambda r:r['lifecycle_total_cpu_ns']/r['ops'])
summary=[]
for i in range(5):
    rr=[r for r in state['ablate'] if r['cell']==i]
    first=rr[0]
    label=f"{first['clients']}×{first['value']}B GET P{first['depth']} {first['pass_name']}"
    meta[i]=label
    for a in ('zero','reuse'):
        xs=[r for r in rr if r['arm']==a]
        median={k:st.median(fn(r) for r in xs) if fn(xs[0]) is not None else None for k,fn in metrics.items()}
        tail='/'.join('—' if median[k] is None else f'{median[k]/1000:.3f}' for k in ('p95','p99','p999'))
        print(f"| {label} | {a} | {median['throughput']:.1f} | {median['server_cpu']:.3f}/{median['total_cpu']:.3f} | {median['rss']:.0f}/{median['pss']:.0f} | {tail} | {median['lifecycle']:.3f} |")
    for k,fn in metrics.items():
        z=[]
        for rep in range(5):
            p={r['arm']:r for r in rr if r['rep']==rep}
            x,y=fn(p['reuse']),fn(p['zero'])
            if x is not None and y is not None:
                z.append(x/y)
        if z:
            summary.append(dict(cell=i,work=label,metric=k,median=st.median(z),minimum=min(z),maximum=max(z),
                               wins=sum(x>1 if k=='throughput' else x<1 for x in z),ratios=z))
print('\n| Work and observer | Throughput | Service CPU | Total CPU | P99.9 |')
print('|---|---:|---:|---:|---:|')
for i in range(5):
    d={x['metric']:x for x in summary if x['cell']==i}
    v=lambda k:(f"{d[k]['median']:.3f} [{d[k]['minimum']:.3f},{d[k]['maximum']:.3f}] {d[k]['wins']}/5"
                if k in d else '—')
    print(f"| {meta[i]} | {v('throughput')} | {v('server_cpu')} | {v('total_cpu')} | {v('p999')} |")
print('\nRatios are reuse/zero. Wins use the good direction for each metric. Paired distributions in paired.json. Every latency comparison uses independent full-observer processes with >=100,000 batch or single-request samples and exact application reply validation. No P99.9 is assigned to untimed processes.')
(Q/'paired.json').write_text(json.dumps(summary,indent=2)+'\n')

