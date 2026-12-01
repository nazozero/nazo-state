#!/usr/bin/env python3
"""Deterministic summary of retained small JSON evidence; no new benchmarks."""
import hashlib,json,statistics,subprocess
from pathlib import Path
root=Path(__file__).resolve().parent
ev=root/'evidence'
def rows(name):return [json.loads(x) for x in (ev/name).read_text().splitlines() if x.strip()]
def med(xs):return statistics.median(xs)
def val(r,path):
 for k in path.split('.'):r=r[k]
 return r
def ms(r,path):return val(r,path)/1e6
def paired(rs,field,lower=False):
 pairs={}
 for r in rs:pairs.setdefault(r['rep'],{})[r['arm']]=r
 out=[val(v['candidate'],field)/val(v['baseline'],field) for v in pairs.values()]
 return f"{med(out):.3f} [{min(out):.3f}, {max(out):.3f}]; {sum(x<1 if lower else x>1 for x in out)}/{len(out)}"
lines=["# Round 81 / final paired results","","All medians are across three balanced pairs. Ratios are medians of within-pair candidate/baseline ratios, with min/max and candidate win count. Values below are deployed TCP/RESP service measurements, not engine-only costs. No unmeasured cache or scheduler explanation is asserted.",""]
summary={}
for panel in ['batch','open']:
 lines += ["## "+("Fixed work, Pipeline64" if panel=='batch' else "Open cold GET with Sync SET writer"),""]
 if panel=='batch':
  lines += ["Each process completes 100,352 validated writes; A uses one connection / same-key INCR, B four independent SET64B connections. Latency is common batch send to each decoded response, including FIFO and storage.",""]
 else:
  lines += ["Each process offers 120,000 GETs independently over 24 seconds (5,000/s), with client FIFO cap 128; concurrent writer uses Pipeline64. Total throughput/CPU denominator includes actual completed GET + SET; this is fixed offered read load, not identical total completed workload. No maximum-throughput claim.",""]
 lines += ["| Site / arm | Total op/s | Server / total CPU us/op | Server CPU cores | Server / total RSS KiB | Server / total PSS KiB | P95 / P99 / P99.9 ms | Error / refused |",
           "|---|---:|---:|---:|---:|---:|---:|---:|"]
 for site in ['a','b']:
  rs=rows(f'{panel}-{site}.jsonl');assert len(rs)==6 and all(r['correct'] and not r['errors'] for r in rs)
  summary[f'{panel}-{site}']={}
  for arm in ['baseline','candidate']:
   rr=[r for r in rs if r['arm']==arm]
   metric=lambda p:med([val(r,p) for r in rr])
   lat='response_ns' if panel=='batch' else 'tcp_ns'
   m='memory_and_kernel_peak.'
   lines += [f"| {site.upper()} {arm} | {metric('throughput'):.1f} | {metric('server_cpu_ns_op')/1000:.2f} / {metric('total_cpu_ns_op')/1000:.2f} | {metric('server_cores'):.4f} | {metric(m+'server_Rss_kib'):.0f} / {metric(m+'total_Rss_kib'):.0f} | {metric(m+'server_Pss_kib'):.0f} / {metric(m+'total_Pss_kib'):.0f} | "+' / '.join(f"{metric(lat+'.'+q)/1e6:.3f}" for q in ['p95','p99','p999'])+f" | 0 / {sum(r.get('dropped',0) for r in rr)} |"]
   summary[f'{panel}-{site}'][arm]={k:metric(k) for k in ['throughput','server_cpu_ns_op','total_cpu_ns_op',lat+'.p999']}
  lines += []
 lines += ["","| Site | Throughput ratio; wins | Server CPU ratio; wins | Total CPU ratio; wins | Response P99.9 ratio; wins |","|---|---:|---:|---:|---:|"]
 for site in ['a','b']:
  rs=rows(f'{panel}-{site}.jsonl');lat='response_ns' if panel=='batch' else 'tcp_ns'
  lines += [f"| {site.upper()} | {paired(rs,'throughput')} | {paired(rs,'server_cpu_ns_op',True)} | {paired(rs,'total_cpu_ns_op',True)} | {paired(rs,lat+'.p999',True)} |"]
 if panel=='open':
  lines+=["","| Site / arm | Writer completed (median) | Generator P95 / P99 / P99.9 ms | Schedule-to-response P95 / P99 / P99.9 ms | Max sampled server TCP rx / tx bytes |","|---|---:|---:|---:|---:|"]
  for site in ['a','b']:
   rs=rows(f'open-{site}.jsonl')
   for arm in ['baseline','candidate']:
    rr=[r for r in rs if r['arm']==arm]
    metric=lambda p:med([val(r,p) for r in rr])
    triples=lambda p:' / '.join(f"{metric(p+'.'+q)/1e6:.3f}" for q in ['p95','p99','p999'])
    lines += [f"| {site.upper()} {arm} | {metric('writer.commands'):.0f} | {triples('generator_ns')} | {triples('e2e_ns')} | {max(r['memory_and_kernel_peak']['rx_bytes'] for r in rr)} / {max(r['memory_and_kernel_peak']['tx_bytes'] for r in rr)} |"]
  lines+=["","TCP begins at actual send; schedule-to-response also includes load-generator lateness. Both include protocol, reactor scheduling, queueing and engine work. Quantiles cannot be subtracted to obtain engine-only cost. Baseline A refused 529/360,000 offers; candidate A refused zero. All other final open rows refused zero. All final latency rows have at least 100,000 completed samples. Client CPU includes the controller/sampler and writer, but its substantial Python/protocol cost prevents attributing all total-CPU delta to the engine.",""]
 lines += [""]
lines+=["## Memory and full lifecycle supplements","","Memory uses 1,048,576 validated GETs/process, Pipeline64, no per-operation clock. Both ELF files start one service thread. Three pairs are a limited regression screen, not proof of all native or Memory workloads.","","| Arm | Memory op/s | Server / total CPU us/op | Server RSS / PSS KiB | Full lifecycle server / total CPU us/write |","|---|---:|---:|---:|---:|"]
mr=rows('memory-a.jsonl');lr=rows('lifecycle-a.jsonl')
for arm in ['baseline','candidate']:
 mm=[r for r in mr if r['arm']==arm];ll=[r for r in lr if r['arm']==arm]
 metric=lambda p:med([val(r,p) for r in mm])
 life=lambda p:med([val(r,p) for r in ll])
 lines += [f"| {arm} | {metric('throughput'):.0f} | {metric('server_cpu_ns_op')/1000:.3f} / {metric('total_cpu_ns_op')/1000:.3f} | {metric('server_kib.Rss'):.0f} / {metric('server_kib.Pss'):.0f} | {life('full_server_cpu_ns_op')/1000:.2f} / {life('full_total_cpu_ns_op')/1000:.2f} |"]
lines+=["",f"Memory paired throughput: {paired(mr,'throughput')}; server CPU: {paired(mr,'server_cpu_ns_op',True)}; total CPU: {paired(mr,'total_cpu_ns_op',True)}.",
        f"Full lifecycle paired server CPU: {paired(lr,'full_server_cpu_ns_op',True)}; total CPU: {paired(lr,'full_total_cpu_ns_op',True)}.",
        "Lifecycle uses 4,096 INCR per process and includes directory/WAL creation, startup, setup, validation, teardown and child CPU through wait; excludes TCP TIME_WAIT wall duration. Steady tables explicitly exclude this lifecycle envelope.",""]
lines+=["## Software cost controls","","Interposed real syscalls and /proc context switches are diagnostic processes, separate from ranking. Counts include setup/final validation within the service context. They are evidence of added work, not an exact CPU-time attribution or hardware cache measurement.","","| Arm | Median writer commands | read + recv | write + send | epoll wait | epoll add / mod / del | voluntary / involuntary switches |","|---|---:|---:|---:|---:|---:|---:|"]
cr=rows('cost-a.jsonl')
for arm in ['baseline','candidate']:
 rr=[r for r in cr if r.get('arm')==arm];m=lambda k:med([r['counts'][k] for r in rr])
 lines += [f"| {arm} | {med([r['writer'] for r in rr]):.0f} | {m('read')+m('recv'):.0f} | {m('write')+m('send'):.0f} | {m('epoll_wait'):.0f} | {m('epoll_add'):.0f} / {m('epoll_mod'):.0f} / {m('epoll_del'):.0f} | {m('voluntary_ctxt_switches'):.0f} / {m('nonvoluntary_ctxt_switches'):.0f} |"]
for row in cr:
 if row['panel']=='same_elf_notification':
  lines += [f"Same-ELF {'one-shot' if row['oneshot'] else 'level'}: 4,096 correct sequential GETs, epoll MOD = {row['counts']['epoll_mod']}."]
lines+=["","The accepted local refinement removes per-response one-shot rearming. The remaining design still performs a bounded lane handoff/completion and eventfd notification for every durable command, without reducing sync count or journal work. Its measured CPU penalty is not evidence that sync-before-publish itself necessarily requires this overhead.","","## Correctness and sync count","",""]
for site in ['a','b']:
 rr=rows(f'count-{site}.jsonl')
 assert len(rr)==4 and all(r['syncs']==r['commands']==1024 and r['correct'] for r in rr)
 gate=rows(f'gate-level-{site}.jsonl')
 lines += [f"- {site.upper()}: 4 sync-count processes, each 1,024 commands / 1,024 real synchronizations; 12 held-sync controls retained."]
lines += ["- Final A semantic/client/bounds panel and six focused error/recovery/regression panels passed; final B 11 admission/error-isolation controls passed.",
          "- Test/check outcomes are retained in CHECKS.md. Source receipts record every compiler input and actual single-CPU thread affinities.",
          "- Initial one-shot screen is retained separately with prototype patch; it used 100 ms kernel queue sampling, so it is not pooled into final 1 s queue-sampling comparisons.",
          "- All server memory figures are sampled process RSS/PSS; client totals include writer/controller. Sampled TCP payload is separate and is not complete kernel socket memory.",
          "- No new one-hour endurance, physical power-loss, direct engine nanosecond breakdown, or broad competitor performance claim is made."]
(root/'TABLES.md').write_text('\n'.join(lines)+'\n',encoding='utf-8')
print(json.dumps(summary,indent=2))

