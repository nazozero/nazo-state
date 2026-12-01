#!/usr/bin/env python3
import hashlib,json,statistics
from pathlib import Path
root=Path(__file__).resolve().parent
def rows(name):return [json.loads(s) for s in (root/'evidence'/name).read_text().splitlines()]
def med(v):return statistics.median(v)
out=['# Round 80 results','',
'All performance rows are corrected/old single-executor service deployments. The invalid grouped-journal control is excluded from performance ranking. Pipeline64 response latency starts at the common send of each batch and ends when that response is decoded; it includes ordering, storage, queueing, TCP and the client. CPU includes user and system execution. Client CPU includes per-response clocks and 20 ms RSS/PSS sampling; no engine latency or lock-wait attribution is inferred. Peak RSS/PSS values are sampled separately and cannot be added as simultaneous peaks.','',
'| Site / operation / arm | kops/s median [range] | server/client/total CPU µs/op | server cores | server RSS/PSS MiB | client RSS/PSS MiB | TCP P95/P99/P99.9 ms | errors |',
'|---|---:|---:|---:|---:|---:|---:|---:|']
pairs=[]
for site in ('a','b'):
 data=rows(f'performance-{site}.jsonl')
 assert len(data)==8 and all(r['correct'] and r['error_count']==0 for r in data)
 for r in data:
  if r['counting']:assert r['syncs']==r['commands']==1024
 for arm in ('baseline','fixed'):
  rr=[r for r in data if r['arm']==arm and not r['counting']]
  assert len(rr)==3 and all(r['commands']==100352 and r['tcp_response_ns']['count']==100352 for r in rr)
  t=[r['throughput']/1000 for r in rr]
  costs='/'.join(f'{med([r[k]/1000 for r in rr]):.2f}' for k in ('server_cpu_ns_op','client_cpu_ns_op','total_cpu_ns_op'))
  mem=lambda who:'/'.join(f'{med([r[who][k]/1024 for r in rr]):.2f}' for k in ('Rss','Pss'))
  lat='/'.join(f'{med([r["tcp_response_ns"][k]/1e6 for r in rr]):.3f}' for k in ('p95','p99','p999'))
  out.append(f'| {site}/{rr[0]["case"]}/{arm} | {med(t):.2f} [{min(t):.2f}–{max(t):.2f}] | {costs} | {med([r["server_cores"] for r in rr]):.3f} | {mem("server_peak_kib")} | {mem("client_peak_kib")} | {lat} | 0 |')
 for metric in ('throughput','server_cpu_ns_op','total_cpu_ns_op','p999'):
  ratios=[]
  for rep in range(3):
   a=next(r for r in data if r['rep']==rep and r['arm']=='baseline')
   b=next(r for r in data if r['rep']==rep and r['arm']=='fixed')
   get=lambda r:r['tcp_response_ns'][metric] if metric=='p999' else r[metric]
   ratios.append(get(b)/get(a))
  pairs.append(dict(site=site,case=a['case'],metric=metric,median=med(ratios),min=min(ratios),max=max(ratios),lower=sum(x<1 for x in ratios),ratios=ratios))
out+=['','Paired ratios are fixed/baseline, paired by repetition before aggregation. Three rounds give a bounded regression check, not a claim of general superiority. Each site has a different operation, so do not pool sites or claim cross-environment performance replication. CPU and latency costs do not subtract into components.','',
'| Site / metric | fixed/baseline median [range] | lower in rounds |','|---|---:|---:|']
for r in pairs:out.append(f'| {r["site"]}/{r["metric"]} | {r["median"]:.3f} [{r["min"]:.3f}–{r["max"]:.3f}] | {r["lower"]}/3 |')
out+=['','Both arms and both cases performed 1024 actual fdatasync calls for 1024 commands in their diagnostic counting runs. No sync-count claim is inferred from throughput. P99.9 uses 100,352 responses per measured process. Per-response timing has not been independently ablated here; performance comparisons apply to this same instrumented client. No uninstrumented peak is claimed.','',
'## Physical correctness controls','']
for site in ('a','b'):
 d=rows(f'boundary-{site}.jsonl');assert len(d)==33
 groups=[r for r in d if r['panel']=='original_frames' and r['mode']=='group' and r['fail_after_real_sync']]
 assert len(groups)==6 and all(not r['respects_suffix_contract'] and r['syncs']==1 and r['records']==2 for r in groups)
 for fail in groups:
  success=next(r for r in d if r['panel']=='original_frames' and r['mode']=='group' and not r['fail_after_real_sync'] and r['case']==fail['case'] and r['rep']==fail['rep'])
  assert success['wal_sha256']==fail['wal_sha256']
 service=[r for r in d if r['panel']=='service_failure'];assert len(service)==6 and all(r['correct'] and r['syncs']==1 for r in service)
 ttl=[r for r in d if r['panel']=='ttl_boundary'];assert len(ttl)==3 and all(r['correct'] and r['syncs']==1 for r in ttl)
 out.append(f'- Site {site}: 24 original-frame controls, 6 real-service EIO+SIGKILL/reopen checks, 3 TTL-crossing checks. All expected counterexamples and baseline assertions reproduced.')
cold=rows('cold-a.jsonl');assert len(cold)==3 and all(r['independent_reads_before_release']==0 and r['correct'] for r in cold)
out+=['- Corrected baseline, 3 controls held before the real fdatasync with 4 write connections and 32 cold reads: 0/32 cold reads completed before release in every round. This confirms the synchronous reactor boundary; it does not claim scheduler or cache causation. All requests complete correctly after release. The inherited round78 pool saturation counterexample remains valid.','',
'Backpressure, limits, connection order, failure closure and recovery were retained. No new buffering, worker pool or default batching interface was introduced. Bounded-input/output and 10-second slow-client behavior inherit round77/78 and U evidence; no new long-duration/whole-matrix qualification is claimed.']
(root/'TABLES.md').write_text('\n'.join(out)+'\n', newline='\n')
(root/'summary.json').write_text(json.dumps(pairs,indent=2)+'\n', newline='\n')
print('\n'.join(out))

