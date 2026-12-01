#!/usr/bin/env python3
import hashlib,json,statistics
from pathlib import Path
q=Path(__file__).resolve().parent;e=q/'evidence'
def load(n):return [json.loads(x) for x in (e/n).read_text().splitlines() if x.strip()]
def v(r,path):
 for k in path.split('.'):r=r[k]
 return r
def med(rs,p):return statistics.median(v(r,p) for r in rs)
def ratio(rs,base,arm,p,lower=True,qualify=True):
 pairs={}
 for r in rs:pairs.setdefault(r['rep'],{})[r['mode']]=r
 out=[v(x[arm],p)/v(x[base],p) for x in pairs.values() if (not qualify or (x[base].get('matched_complete',True) and x[arm].get('matched_complete',True)))]
 if not out:return 'N/A (no matched pair)'
 return f'{statistics.median(out):.3f} [{min(out):.3f}, {max(out):.3f}]; {sum(y<1 if lower else y>1 for y in out)}/{len(out)}'
s=['# Round82 results','','Same ELF per site, Rust1.100.0, release thin LTO/codegen-units1; no per-command service clocks. Three rotated orders, fixed finite request trace. CPU is time actually consumed, not wall time spent blocked. All service threads share one guest CPU. No cache/PMU or exclusive-core inference.','']
s+=['## Ownership / channel / wake monolith','','200,000 roundtrips per process; same CPU affinity as the service, all thread CPU counted. Actual Connection moves include its Vec metadata, not copying the 16KiB input allocation. No engine or TCP work executes within this measured loop; these are **not engine op/s or additive service cost percentages**.','',
'| Path | Payload | Bytes | CPU ns/roundtrip median [range] | Wall ns/roundtrip median | Voluntary switches/roundtrip | Full process CPU ns/roundtrip |',
'|---|---|---:|---:|---:|---:|---:|']
hr=load('handoff-final-a.jsonl')
for mode in ['move','channel','thread','event']:
 for payload in ['token','connection']:
  rr=[r for r in hr if r['mode']==mode and r['payload']==payload]
  cpu=[r['cpu_ns']/r['roundtrips'] for r in rr]
  s+=[f"| {mode} | {payload} | {rr[0]['payload_bytes']} | {statistics.median(cpu):.2f} [{min(cpu):.2f}, {max(cpu):.2f}] | {statistics.median(r['wall_ns']/r['roundtrips'] for r in rr):.2f} | {statistics.median(r['voluntary']/r['roundtrips'] for r in rr):.3f} | {statistics.median(r['lifecycle_cpu_ns']/r['roundtrips'] for r in rr):.2f} |"]
s+=['','move: local ownership roundtrip. channel: same-thread bounded send/receive twice. thread: two capacity-one channels, blocking completion. event: same thread transfer plus eventfd/epoll completion. Event and thread change notification mechanisms; their difference is not an isolated fdatasync or kernel primitive measurement.','']
for name,title in [('network-a.jsonl','A: read packetization, no concurrent writes'),('mixed-b.jsonl','B: fixed GET arrival trace + 960 scheduled real Sync INCR')]:
 rs=load(name)
 s+=['## '+title,'',
 'Each process offers 120,000 GETs at 5,000/s for 24s, FIFO capacity128. Burst1: one request/200us; burst64:64 requests/12.8ms. This changes arrival granularity between panels; **within** a panel all modes use the same trace. Actual replies are observed, never delayed to manufacture a win. For mixed panels only, writer:40/s, one outstanding command; late generation and refusals are reported. All replies/value/order checks pass.','',
 '| Burst / mode | Completed GET range / client-refused sum | Total op/s | Server / total CPU us/op | Cores | Server / total RSS KiB | Server / total PSS KiB | TCP P95 / P99 / P99.9 ms | Full total CPU us/op |',
 '|---|---:|---:|---:|---:|---:|---:|---:|---:|']
 modes=sorted({r['mode'] for r in rs},key=['inline','lane','quiet'].index)
 for burst in [1,64]:
  for mode in modes:
   rr=[r for r in rs if r['burst']==burst and r['mode']==mode]
   mm=lambda p:med(rr,p)
   s+=[f"| {burst} {mode} | {min(r['reads']['completed'] for r in rr)}–{max(r['reads']['completed'] for r in rr)} / {sum(r['reads']['refused'] for r in rr)} | {mm('throughput'):.1f} | {mm('server_cpu_ns_op')/1000:.3f} / {mm('total_cpu_ns_op')/1000:.3f} | {mm('server_cores'):.4f} | {mm('resources.server_Rss_kib'):.0f} / {mm('resources.total_Rss_kib'):.0f} | {mm('resources.server_Pss_kib'):.0f} / {mm('resources.total_Pss_kib'):.0f} | "+' / '.join(f"{mm('reads.tcp_ns.'+k)/1e6:.3f}" for k in ['p95','p99','p999'])+f" | {mm('full_total_cpu_ns_op')/1000:.3f} |"]
 s+=['','| Burst / paired comparison | Server CPU ratio; wins | Total CPU ratio; wins | TCP P99.9 ratio; wins |','|---|---:|---:|---:|']
 for burst in [1,64]:
  rr=[r for r in rs if r['burst']==burst]
  for base,arm in [('inline','lane')]+([('lane','quiet')] if 'quiet' in modes else []):
   s+=[f"| {burst} {arm}/{base} | {ratio(rr,base,arm,'server_cpu_ns_op')} | {ratio(rr,base,arm,'total_cpu_ns_op')} | {ratio(rr,base,arm,'reads.tcp_ns.p999')} |"]
 s+=['','Ratios above include only pairs where **both** completed every offered request; excluded processes remain in the median/range/raw tables and do not disappear. Wins are against baseline direction. These three small rounds are a bounded acceptance screen, not statistical universal dominance.','',
 '| Burst / mode | Generator P95/P99/P99.9 ms | Schedule-to-response P95/P99/P99.9 ms | Client send / receive calls | Peak pending | Sampled peak server TCP queued rx / tx bytes |',
 '|---|---:|---:|---:|---:|---:|']
 for burst in [1,64]:
  for mode in modes:
   rr=[r for r in rs if r['burst']==burst and r['mode']==mode];mm=lambda p:med(rr,p)
   dist=lambda k:' / '.join(f"{mm('reads.'+k+'.'+z)/1e6:.3f}" for z in ['p95','p99','p999'])
   s+=[f"| {burst} {mode} | {dist('generator_ns')} | {dist('e2e_ns')} | {mm('reads.client_sends'):.0f} / {mm('reads.client_recvs'):.0f} | {max(r['reads']['pending_peak'] for r in rr)} | {max(r['resources']['rx_bytes'] for r in rr)} / {max(r['resources']['tx_bytes'] for r in rr)} |"]
 s+=['','Full lifecycle CPU includes directory/process creation, setup, validation, teardown and all child CPU plus parent CPU, excluding subsequent JSON serialization/hashing; TIME_WAIT duration is not counted as CPU. RSS/PSS includes generator/writer and sampler; kernel queued payload is separate, not complete socket memory. End-to-end includes generator delay; no quantile subtraction is used to infer engine time. Writer latency has 960 samples/run: P99.9 is unqualified and explicitly null in raw results.','']
dr=load('diag-a.jsonl')
s+=['## Separate software-count controls','','25,024 GETs +200 Sync INCR per process; same rotated modes/arrival bursts, three rounds. Interposer performs real syscalls, no mocked synchronization. Counter window excludes initial setup and final verification. Counts are not normal performance results.','',
'| Burst / mode | Sync calls | eventfd read / write | epoll_wait | recv / send | Voluntary switches | Refused sum |','|---|---:|---:|---:|---:|---:|']
for burst in [1,64]:
 for mode in ['inline','lane','quiet']:
  rr=[r for r in dr if r['burst']==burst and r['mode']==mode]
  assert all(r['syscalls']['fdatasync']==200 for r in rr)
  mm=lambda k:med(rr,'syscalls.'+k)
  s+=[f"| {burst} {mode} | {mm('fdatasync'):.0f} | {mm('event_read'):.0f} / {mm('event_write'):.0f} | {mm('epoll_wait'):.0f} | {mm('recv'):.0f} / {mm('send'):.0f} | {med(rr,'switches.voluntary_ctxt_switches'):.0f} | {sum(r['reads']['refused'] for r in rr)} |"]
s+=['','quiet uses the same one-command lane and capacity-one mailboxes. Its only change is arming sleep/rechecking completion and suppressing an unnecessary eventfd write when reactor already runs. It never delays an ACK or pre-admits a suffix. It does not remove the mpsc work wake or the need to regain Connection ownership.','']
(q/'TABLES.md').write_text('\n'.join(s)+'\n',encoding='utf-8')
print('tables generated')

