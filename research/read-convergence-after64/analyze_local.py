#!/usr/bin/env python3
"""Independent offline audit and paired analysis; never runs a workload.

Run on housekeeping CPU under the same timing lock as the collectors:
  taskset -c 8 flock /tmp/nazo-state-round5-timing.lock python3 analyze_local.py
An incomplete suite produces an audit only; its missing runs are never rerun.
"""
from __future__ import annotations

import argparse
import csv
import datetime as dt
import hashlib
import json
import math
import random
import statistics as st
from collections import Counter, defaultdict
from functools import lru_cache
from pathlib import Path

HERE = Path(__file__).resolve().parent
CANDIDATE = 'af3f425c13d345e168eddb91dec60ee53baee237'
MODES = ['ordinary_vec', 'prepared_vec', 'prepared_slice', 'ordinary_slice']
MASK = (1 << 64) - 1
MIN_PHASE_NS = 50_000_000


def sha(path):
    h = hashlib.sha256()
    with Path(path).open('rb') as f:
        for block in iter(lambda: f.read(1 << 20), b''):
            h.update(block)
    return h.hexdigest()


def read(path):
    return json.loads(Path(path).read_text())


def save(path, value):
    Path(path).write_text(json.dumps(value, ensure_ascii=False, indent=2) + '\n')


def csvwrite(path, rows):
    if not rows:
        return
    fields = list(dict.fromkeys(k for r in rows for k in r))
    with Path(path).open('w', newline='') as f:
        w = csv.DictWriter(f, fieldnames=fields)
        w.writeheader()
        w.writerows(rows)


def require(condition, message):
    if not condition:
        raise ValueError(message)


def close(a, b):
    return math.isclose(float(a), float(b), rel_tol=1e-10, abs_tol=1e-8)


def args_dict(argv):
    require(argv[:2] == ['taskset', '-c'], 'argv must explicitly set affinity')
    require(len(argv[4:]) % 2 == 0, 'argv flags require values')
    return dict(zip(argv[4::2], argv[5::2]))


def paired_summary(rows, dimensions, metrics, expected_pairs=5):
    groups = defaultdict(list)
    for row in rows:
        groups[tuple(row[d] for d in dimensions)].append(row)
    result = []
    for key, group in sorted(groups.items()):
        require(len({r['repeat'] for r in group}) == len(group), 'duplicate independent repeat')
        for metric in metrics:
            vals = [r[metric] for r in group]
            result.append(dict(zip(dimensions, key), metric=metric, pairs=len(group),
                               expected_pairs=expected_pairs, ratio_median=st.median(vals),
                               ratio_min=min(vals), ratio_max=max(vals),
                               favorable=sum(v > 1 if metric == 'throughput_ratio' else v < 1 for v in vals),
                               ties=sum(v == 1 for v in vals),
                               qualified_pairs=sum(r.get('qualified', True) for r in group),
                               per_repeat_ratios=json.dumps({r['repeat']: r[metric] for r in group}, sort_keys=True)))
    return result


def expected_read_plan():
    expected = []
    for rep in range(5):
        cells = [(s, t, e) for s in (64, 256, 1024) for t in (1, 4) for e in ('nazo', 'kevy')]
        random.Random(2026120100 + rep).shuffle(cells)
        expected.extend((rep, s, t, e) for s, t, e in cells)
    return expected


def expected_prepared_plan():
    cells = [(65536, kb, 256, r, 100) for kb in (16, 64) for r in (1, 2, 4, 8, 32)]
    for r in (1, 4, 32):
        cells.extend([(256, 16, 256, r, 100), (65536, 256, 256, r, 100)])
    cells += [(65536, 16, s, 8, 100) for s in (64, 1024)]
    cells += [(65536, 16, 256, 8, h) for h in (0, 50)]
    expected = []
    for rep in range(5):
        order = list(cells)
        random.Random(2026120142 + rep).shuffle(order)
        expected.extend((rep, *c) for c in order)
    return expected


def load_suite(evidence, name):
    folder = evidence / name
    manifest = read(folder / 'plan.json')
    plan = manifest['plan']
    ids = [r['id'] for r in plan]
    require(manifest['candidate'] == CANDIDATE, 'candidate mismatch')
    require(len(ids) == len(set(ids)), 'duplicate planned ID')
    is_reads = name == 'local-reads'
    expected_count = 60 if is_reads else 100
    require(len(plan) == expected_count, 'plan count mismatch')
    if is_reads:
        require([(r['repeat'], r['shards'], r['threads'], r['engine']) for r in plan] == expected_read_plan(), 'read plan scope/order mismatch')
    else:
        require([(r['repeat'], r['keys'], r['key_bytes'], r['shards'], r['reuse'], r['hit_percent']) for r in plan] == expected_prepared_plan(), 'prepared plan scope/order mismatch')
    binaries = {r['argv'][3] for r in plan}
    require(len(binaries) == 1, 'multiple binaries in one plan')
    binary = Path(next(iter(binaries)))
    binary_available = binary.is_file()
    if binary_available:
        require(sha(binary) == manifest['binary_sha256'], 'binary identity changed')
    runner = HERE / ('run_reads.py' if is_reads else 'run_prepared.py')
    require(sha(runner) == manifest['runner_sha256'], 'runner identity changed')
    if not is_reads:
        require(sha(HERE / 'prepared/src/main.rs') == manifest['source_sha256'], 'prepared source identity changed')
    actual = {p.name.removesuffix('.receipt.json') for p in folder.glob('*.receipt.json')}
    require(not (actual-set(ids)), 'unexpected receipt ID')
    missing = [i for i in ids if i not in actual]
    result = []
    intervals = []
    for row in plan:
        ident = row['id']
        if ident not in actual:
            continue
        receipt = read(folder / f'{ident}.receipt.json')
        require(all(receipt.get(k) == v for k, v in row.items()), f'{ident}: receipt differs from planned row')
        require(receipt['returncode'] == 0, f'{ident}: recorded process failed')
        stdout = folder / f'{ident}.stdout.json'
        require(sha(stdout) == receipt['stdout_sha256'], f'{ident}: stdout hash mismatch')
        obj = read(stdout)
        start, end = [dt.datetime.fromisoformat(receipt[k]).timestamp() for k in ('start_utc', 'end_utc')]
        require(end >= start and receipt['outer_wall_ns'] > 0, f'{ident}: invalid outer interval')
        require(abs((end-start)*1e9-receipt['outer_wall_ns']) < 1_000_000_000, f'{ident}: wall clock/monotonic interval discrepancy >=1s')
        if intervals:
            require(start >= intervals[-1]['end_unix'], f'{ident}: overlaps previous process in same plan')
        intervals.append({'id': ident, 'start_unix': start, 'end_unix': end})
        result.append((row, receipt, obj))
    audit = {'suite': name, 'candidate': CANDIDATE, 'plan_sha256': sha(folder / 'plan.json'),
             'planned': expected_count, 'recorded': len(result), 'missing': missing,
             'complete': not missing, 'binary_sha256': manifest['binary_sha256'],
             'binary_available_and_hash_verified': binary_available, 'runner_hash_verified': True,
             'intervals': intervals, 'raw_rows_retained': True}
    interruption_path = folder / 'INTERRUPTION.json'
    if interruption_path.is_file():
        interruption = read(interruption_path)
        require(interruption['plan_sha256'] == audit['plan_sha256'], 'interruption plan identity mismatch')
        require(interruption['completed_observations_repeated'] == 0, 'completed observations were repeated')
        prefix = interruption['completed_original_receipts']
        require(interruption['remaining_original_ids'] == ids[prefix:], 'continuation was not the original planned tail')
        require(sha(HERE / 'continue_prepared.py') == interruption['continuation_collector_sha256'], 'continuation collector identity mismatch')
        for row, receipt, _ in result[prefix:]:
            require(receipt['collector_sha256'] == interruption['continuation_collector_sha256'] and receipt['resumed_after_unknown_original_session_exit'], 'missing continuation receipt identity')
        audit['interruption'] = interruption
        audit['uninterrupted_complete_run'] = False
        audit['unknown_original_attempt_must_not_be_counted_as_success'] = True
    return result, audit


def analyze_reads(records):
    rows = []
    for plan, receipt, obj in records:
        ident = plan['id']; flags = args_dict(plan['argv']); cfg = obj['config']
        require(obj['harness'] == 'acceptance-closed-v1', f'{ident}: harness mismatch')
        required = {'engine': plan['engine'], 'shards': plan['shards'], 'threads': plan['threads'],
                    'seed': 20261201+plan['repeat'], 'workload': 'read', 'mode': 'memory', 'pass': 'throughput',
                    'keys': 65536, 'payload': 64, 'seconds': 2.0, 'warmup': 0.25, 'pipeline': 1}
        require(all(cfg[k] == v for k, v in required.items()), f'{ident}: output config mismatch')
        for arg, field in [('engine','engine'), ('shards','shards'), ('threads','threads'), ('seed','seed'), ('keys','keys'), ('payload','payload')]:
            require(str(required[field]) == flags['--'+arg], f'{ident}: argv/output mismatch {arg}')
        require(plan['argv'][2] == ('0' if cfg['threads'] == 1 else '0-3'), f'{ident}: affinity mismatch')
        oracle = obj['result']['oracle']
        require(oracle == {'changed_keys': 0, 'kind': 'exact_key_and_version_full_payload', 'passed': True, 'verified_keys': 65536}, f'{ident}: invalid oracle')
        for phase, duration in [('warmup', .25), ('measurement', 2.0)]:
            m = obj['result'][phase]; ops = m['operations']; elapsed = m['elapsed_seconds']; cpu = m['client_cpu_ns']
            require(ops > 0 and elapsed >= duration and elapsed*1e9 <= receipt['outer_wall_ns'], f'{ident}: invalid elapsed/operations')
            require(m['errors'] == 0 and not m['instrumented'], f'{ident}: errors/instrumentation mismatch')
            require(m['read_operations'] == ops and m['write_operations'] == m['churn_pairs'] == m['transactions'] == 0, f'{ident}: operation population mismatch')
            require(m['process_cpu_after_ns']-m['process_cpu_before_ns'] == cpu > 0, f'{ident}: CPU bracket mismatch')
            require(m['server_cpu_ns'] is None, f'{ident}: unexpected server CPU')
            require(close(m['operations_per_second'], ops/elapsed), f'{ident}: throughput arithmetic')
            require(close(m['total_cpu_ns_per_operation'], cpu/ops), f'{ident}: CPU/op arithmetic')
            require(close(m['total_mean_cpu_cores'], cpu/1e9/elapsed), f'{ident}: core arithmetic')
            require(m['latency']['samples'] == 0 and m['latency_hdr']['recorded_buckets'] == [], f'{ident}: unexpected samples')
            require(m['sampling']['kind'] == 'throughput', f'{ident}: wrong pass')
            workers = m['workers']
            require(len(workers) == cfg['threads'] and {w['worker_id'] for w in workers} == set(range(cfg['threads'])), f'{ident}: worker set')
            require(sum(w['operations'] for w in workers) == ops, f'{ident}: worker operation sum')
            require(sum(w['worker_cpu_ns'] for w in workers) == m['worker_cpu_ns'], f'{ident}: worker CPU sum')
            require(m['process_cpu_wall_window_ns'] > 0, f'{ident}: empty CPU wall bracket')
        m = obj['result']['measurement']
        rows.append({'id': ident, 'repeat': plan['repeat'], 'engine': plan['engine'], 'shards': plan['shards'],
                     'threads': plan['threads'], 'operations': m['operations'], 'elapsed_seconds': m['elapsed_seconds'],
                     'cpu_ns': m['client_cpu_ns'], 'ops_s': m['operations_per_second'],
                     'cpu_ns_op': m['total_cpu_ns_per_operation'], 'mean_cores': m['total_mean_cpu_cores'],
                     'cpu_wall_window_ns': m['process_cpu_wall_window_ns'],
                     'worker_cpu_ns': m['worker_cpu_ns'], 'rss_kib': m['total_sampled_peak']['rss_kib'],
                     'pss_kib': m['total_sampled_peak']['pss_kib'], 'oracle_passed': True})
    lookup = {(r['repeat'], r['shards'], r['threads'], r['engine']): r for r in rows}
    pairs = []
    for rep in range(5):
        for shards in (64,256,1024):
            for threads in (1,4):
                if (rep,shards,threads,'nazo') not in lookup or (rep,shards,threads,'kevy') not in lookup:
                    continue
                n,k = [lookup[rep,shards,threads,e] for e in ('nazo','kevy')]
                pairs.append({'repeat':rep,'shards':shards,'threads':threads,
                              'throughput_ratio':n['ops_s']/k['ops_s'],'cpu_ratio':n['cpu_ns_op']/k['cpu_ns_op'],
                              'rss_ratio':n['rss_kib']/k['rss_kib'],'pss_ratio':n['pss_kib']/k['pss_kib'],
                              'nazo_ops_s':n['ops_s'],'kevy_ops_s':k['ops_s'],
                              'nazo_cpu_ns_op':n['cpu_ns_op'],'kevy_cpu_ns_op':k['cpu_ns_op'], 'qualified':True})
    summary = paired_summary(pairs, ['shards','threads'], ['throughput_ratio','cpu_ratio','rss_ratio','pss_ratio'])
    return rows, pairs, summary


def splitmix(state):
    state = (state + 0x9e3779b97f4a7c15) & MASK
    z = state
    z = ((z ^ (z >> 30)) * 0xbf58476d1ce4e5b9) & MASK
    z = ((z ^ (z >> 27)) * 0x94d049bb133111eb) & MASK
    return state, z ^ (z >> 31)


@lru_cache(maxsize=None)
def full_payload_checksum(keys, hits, value_bytes):
    """Independently reconstruct payload bytes, once for each dataset shape."""
    total = ((keys-hits) * 0xbb67ae8584caa73b) & MASK
    for ident in range(hits):
        state = ident ^ 0x7061796c6f61645f
        consumed = 0x6a09e667f3bcc909
        for pos in range(0, value_bytes, 8):
            state, word = splitmix(state)
            for byte in word.to_bytes(8,'little')[:min(8,value_bytes-pos)]:
                consumed = (((consumed << 5) | (consumed >> 59)) & MASK) ^ byte
        total = (total+consumed) & MASK
    return total


def analyze_prepared(records):
    phases=[]; pids=[]; pairs=[]; components=[]; memories=[]
    for plan,receipt,obj in records:
        ident=plan['id']; flags=args_dict(plan['argv'])
        for k in ('keys','key_bytes','shards','reuse','cycles'):
            require(obj[k]==plan[k], f'{ident}: config {k}')
        require(obj['source']==CANDIDATE and obj['blocks']==2 and obj['value_bytes']==64 and obj['seed']==20261201+plan['repeat'], f'{ident}: identity/config mismatch')
        require(obj['hit_percent_requested']==plan['hit_percent'], f'{ident}: hit rate mismatch')
        require(plan['argv'][2]=='0', f'{ident}: affinity mismatch')
        for arg,field in [('keys','keys'),('key-bytes','key_bytes'),('shards','shards'),('reuse','reuse'),('cycles','cycles'),('hit-percent','hit_percent_requested'),('seed','seed')]:
            require(int(flags['--'+arg])==obj[field],f'{ident}: argv {arg}')
        keys,reuse,cycles=obj['keys'],obj['reuse'],obj['cycles']; ops=keys*reuse*cycles
        target=4_194_304 if plan['hit_percent']==0 else 2_097_152
        require(cycles==math.ceil(target/(keys*reuse)),f'{ident}: cycles plan mismatch')
        require(obj['trace_entries']==keys and obj['trace_repetitions_per_lifecycle']==reuse and obj['trace_capacity_bytes']==keys*8,f'{ident}: trace footprint changed')
        require(obj['hit_queries']==keys*plan['hit_percent']//100,f'{ident}: hit population')
        require(obj['query_vec_slice_hash_equal'] and obj['resident_payload_oracle_before_after'] and obj['payload_oracle_before_after'],f'{ident}: oracle/hash contract')
        base=full_payload_checksum(keys,obj['hit_queries'],obj['value_bytes'])
        one=(base*reuse)&MASK; total=(one*cycles)&MASK
        rows=obj['total']; require(len(rows)==16,f'{ident}: total phase count')
        expected_order=[]
        for block in range(2):
            forward=MODES[block:]+MODES[:block]
            expected_order += [(block,pos,mode) for pos,mode in enumerate(forward+forward[::-1])]
        require([(r['block'],r['position'],r['mode']) for r in rows]==expected_order,f'{ident}: mode/block balancing')
        require(sum(r['wall_ns'] for r in rows)<receipt['outer_wall_ns'],f'{ident}: total clocks exceed process lifetime')
        common={k:plan[k] for k in ('id','repeat','keys','key_bytes','shards','reuse','hit_percent','cycles')}
        mode_rows={}
        for row in rows:
            require(row['operations']==ops and row['checksum']==total and row['includes_allocation_build_read_drop'],f'{ident}: total population/checksum')
            require(0<row['cpu_ns']<=row['wall_ns']+1_000_000 and row['wall_ns']>0,f'{ident}: phase CPU/wall')
            qualified=min(row['cpu_ns'],row['wall_ns'])>=MIN_PHASE_NS
            phases.append(dict(common,**row,phase_50ms_qualified=qualified))
        for mode in MODES:
            sub=[r for r in rows if r['mode']==mode]; require(len(sub)==4,f'{ident}: mode phase count')
            cpu=sum(r['cpu_ns'] for r in sub);wall=sum(r['wall_ns'] for r in sub);count=ops*len(sub)
            mode_rows[mode]=dict(common,mode=mode,phases=4,operations=count,cpu_ns=cpu,wall_ns=wall,
                                 cpu_ns_op=cpu/count,wall_ns_op=wall/count,ops_s=count*1e9/wall,
                                 min_phase_cpu_ns=min(r['cpu_ns'] for r in sub),min_phase_wall_ns=min(r['wall_ns'] for r in sub),
                                 qualified=all(min(r['cpu_ns'],r['wall_ns'])>=MIN_PHASE_NS for r in sub))
            pids.append(mode_rows[mode])
        for alias in ('vec','slice'):
            ordinary,prepared=[mode_rows[x+'_'+alias] for x in ('ordinary','prepared')]
            pairs.append(dict(common,query_type=alias,cpu_ratio=prepared['cpu_ns_op']/ordinary['cpu_ns_op'],
                              wall_ratio=prepared['wall_ns_op']/ordinary['wall_ns_op'],
                              ordinary_cpu_ns_op=ordinary['cpu_ns_op'],prepared_cpu_ns_op=prepared['cpu_ns_op'],
                              ordinary_wall_ns_op=ordinary['wall_ns_op'],prepared_wall_ns_op=prepared['wall_ns_op'],
                              qualified=ordinary['qualified'] and prepared['qualified']))
        require({r['mode'] for r in obj['components']}==set(MODES) and len(obj['components'])==4,f'{ident}: component modes')
        for row in obj['components']:
            require(row['cycles']==cycles and row['checksum']==total and row['instrumented_stage_sum_only'],f'{ident}: component identity')
            for stage in ('allocation','build','steady','drop'):
                cost=row[stage]
                require(cost['cpu_ns']>=0 and cost['wall_ns']>=0,f'{ident}: negative component')
                components.append(dict(common,mode=row['mode'],stage=stage,**cost,
                                       cpu_ns_per_lifecycle=cost['cpu_ns']/cycles,wall_ns_per_lifecycle=cost['wall_ns']/cycles,
                                       cpu_ns_per_identity=cost['cpu_ns']/(keys*cycles),wall_ns_per_identity=cost['wall_ns']/(keys*cycles),
                                       cpu_ns_per_read=cost['cpu_ns']/ops,wall_ns_per_read=cost['wall_ns']/ops,
                                       independent_instrumented_pass=True))
        require(len(obj['memory_probe_after_timing'])==2,f'{ident}: memory probe count')
        for m in obj['memory_probe_after_timing']:
            require(m['mode'] in ('prepared_vec','prepared_slice') and m['checksum']==one and m['not_peak_or_allocation_census'],f'{ident}: memory identity/checksum')
            alias=m['mode'].removeprefix('prepared_');size=obj['handle_'+alias+'_bytes'];capacity=m['handle_capacity_bytes']
            require(capacity>=keys*size and capacity%size==0,f'{ident}: handle capacity')
            row=dict(common,mode=m['mode'],handle_bytes=size,handle_capacity_bytes=capacity,
                     query_vector_header_bytes=obj['query_vector_header_bytes'],query_payload_capacity_bytes=obj['query_payload_capacity_bytes'],
                     trace_capacity_bytes=obj['trace_capacity_bytes'],oracle_payload_capacity_bytes=obj['expected_oracle_payload_capacity_bytes'])
            for field in ('rss_bytes','pss_bytes'):
                for boundary in ('before','handles_alive','after_drop'):
                    row[boundary+'_'+field]=m[boundary].get(field)
                if all(row[b+'_'+field] is not None for b in ('before','handles_alive','after_drop')):
                    row['alive_minus_before_'+field]=row['handles_alive_'+field]-row['before_'+field]
                    row['drop_minus_before_'+field]=row['after_drop_'+field]-row['before_'+field]
            memories.append(row)
    dims=['keys','key_bytes','shards','reuse','hit_percent','query_type']
    summary=paired_summary(pairs,dims,['cpu_ratio','wall_ratio'])
    component_summary=[]; memory_summary=[]
    grouped=defaultdict(list)
    for r in components:
        grouped[tuple(r[k] for k in dims[:-1])+ (r['mode'],r['stage'])].append(r)
    for key,group in sorted(grouped.items()):
        row=dict(zip(dims[:-1]+['mode','stage'],key),repeats=len(group),independent_instrumented_pass=True)
        for metric in ('cpu_ns_per_lifecycle','wall_ns_per_lifecycle','cpu_ns_per_identity','wall_ns_per_identity','cpu_ns_per_read','wall_ns_per_read'):
            row[metric+'_median']=st.median(r[metric] for r in group)
            row[metric+'_min']=min(r[metric] for r in group)
            row[metric+'_max']=max(r[metric] for r in group)
        component_summary.append(row)
    grouped=defaultdict(list)
    for r in memories:
        grouped[tuple(r[k] for k in dims[:-1])+(r['mode'],)].append(r)
    for key,group in sorted(grouped.items()):
        row=dict(zip(dims[:-1]+['mode'],key),repeats=len(group),endpoints_after_timing_not_peak=True)
        for metric in ('handle_bytes','handle_capacity_bytes','query_vector_header_bytes','query_payload_capacity_bytes','trace_capacity_bytes','oracle_payload_capacity_bytes',
                       'before_rss_bytes','before_pss_bytes','handles_alive_rss_bytes','handles_alive_pss_bytes','after_drop_rss_bytes','after_drop_pss_bytes',
                       'alive_minus_before_rss_bytes','alive_minus_before_pss_bytes','drop_minus_before_rss_bytes','drop_minus_before_pss_bytes'):
            values=[r[metric] for r in group if r.get(metric) is not None]
            row[metric+'_observed']=len(values)
            if values:
                row[metric+'_median']=st.median(values)
                row[metric+'_min']=min(values)
                row[metric+'_max']=max(values)
        memory_summary.append(row)
    return {'phases':phases,'pids':pids,'pairs':pairs,'summary':summary,'components':components,'component-summary':component_summary,
            'memory':memories,'memory-summary':memory_summary}


def report(read_audit, prepared_audit, read_rows, read_summary, prep):
    lines=['# 本地补充实验独立复核', '',
           '固定候选 `'+CANDIDATE+'`。本报告由已封存的计划、逐进程收据和 stdout 独立重算。', '',
           f"普通读取：{read_audit['recorded']}/{read_audit['planned']}；prepared 生命周期：{prepared_audit['recorded']}/{prepared_audit['planned']}。", '',
           '## 普通读取', '',
           '仅 throughput pass；每格5个独立进程配对，单位Mops/s及CPU ns/op。此主机/协议与CNB #64分开。', '',
           '| 分片 | 调用者 | Nazo / Kevy Mops/s | 吞吐比中位[最小,最大] | Nazo / Kevy CPU ns/op | CPU比中位[最小,最大] |',
           '|---|---:|---|---|---|---|']
    if 'interruption' in prepared_audit:
        lines[6:6] = ['prepared原采集会话在95个完整观察后中断，原因和原第96项是否启动未知。原计划/源码/ELF/runner未改变，尾部5项由另记身份的continuation采集；未重复已有观察。100个可用成功结果不等于100次连续无中断执行，未知原尝试不计作成功。', '']
    for s in (64,256,1024):
        for t in (1,4):
            n=[r for r in read_rows if r['shards']==s and r['threads']==t and r['engine']=='nazo'];k=[r for r in read_rows if r['shards']==s and r['threads']==t and r['engine']=='kevy']
            a=next(x for x in read_summary if x['shards']==s and x['threads']==t and x['metric']=='throughput_ratio')
            b=next(x for x in read_summary if x['shards']==s and x['threads']==t and x['metric']=='cpu_ratio')
            fmt=lambda x:f"{x['ratio_median']:.4f} [{x['ratio_min']:.4f},{x['ratio_max']:.4f}]"
            lines.append(f"| {s} | {t} | {st.median(r['ops_s'] for r in n)/1e6:.3f} / {st.median(r['ops_s'] for r in k)/1e6:.3f} | {fmt(a)} | {st.median(r['cpu_ns_op'] for r in n):.3f} / {st.median(r['cpu_ns_op'] for r in k):.3f} | {fmt(b)} |")
    lines += ['', '未知物理拓扑/cgroup；CPU0与逻辑CPU0–3绑定不证明物理独占。这里没有新尾延迟分位，也不从单/多调用者差额分配锁/缓存一致性纳秒。', '',
              '## Prepared 完整生命周期', '',
              '按PID聚合同mode的4个phase后，与相同query表示的ordinary配对。CPU/wall包含每cycle的分配、构建、读取和销毁；components为另一仪器化pass，未加进总计时。', '',
              '| 键数 / 键B / 分片 / 复用 / 命中% | 查询 | CPU比中位[最小,最大]；有利轮 | wall比中位[最小,最大]；有利轮 | 50ms合格配对 |',
              '|---|---|---|---|---|']
    by=defaultdict(dict)
    for r in prep['summary']:
        key=tuple(r[d] for d in ['keys','key_bytes','shards','reuse','hit_percent','query_type']);by[key][r['metric']]=r
    for key,rr in sorted(by.items()):
        c,w=rr['cpu_ratio'],rr['wall_ratio'];label=' / '.join(map(str,key[:5]));fmt=lambda x:f"{x['ratio_median']:.4f} [{x['ratio_min']:.4f},{x['ratio_max']:.4f}]; {x['favorable']}/5"
        lines.append(f"| {label} | {key[-1]} | {fmt(c)} | {fmt(w)} | {c['qualified_pairs']}/5 |")
    short=[p for p in prep['phases'] if not p['phase_50ms_qualified']]
    lines += ['',f"50ms资格：{len(prep['phases'])-len(short)}/{len(prep['phases'])} phases同时满足CPU与wall至少50ms；短phase保留，未补跑。", '',
              '句柄元素实际size及capacity、RSS/PSS端点见 prepared-memory.csv；RSS差为0不代表零驻留。探针在timing之后，分配器已暖，不是首次构建峰值。trace固定N个usize，与reuse无关；这也限定为固定打乱访问顺序反复重访的模型。', '',
              '结果只适用于已直接持有稳定查询身份的合成单线程工作量。没有任意请求键→句柄缓存的额外查找，也没有真实应用trace或并发混合写尾延迟。此诊断使用Vec键并消费全部payload，冻结acceptance的16B数组键及计时内fingerprint消费是另一工作量，二者绝对CPU不能直接相减。不得用此结果替代普通读取公平排名。', '',
              '原始计划ID、stdout摘要、精确oracle、操作计数、时钟算术及模式顺序均校验。所有反向轮次保留；分量和总pass分开；五个PID构成五个独立重复。']
    return '\n'.join(lines)+'\n'


def main():
    parser=argparse.ArgumentParser();parser.add_argument('--evidence',type=Path,default=HERE/'evidence');parser.add_argument('--output',type=Path,default=HERE/'evidence/local-analysis')
    a=parser.parse_args();a.output.mkdir(parents=True,exist_ok=True)
    read_records,ra=load_suite(a.evidence,'local-reads');prepared_records,pa=load_suite(a.evidence,'local-prepared')
    read_rows,read_pairs,read_summary=analyze_reads(read_records)
    prepared=analyze_prepared(prepared_records)
    intervals=sorted(ra['intervals']+pa['intervals'],key=lambda x:x['start_unix'])
    overlaps=[(x['id'],y['id']) for x,y in zip(intervals,intervals[1:]) if y['start_unix']<x['end_unix']]
    require(not overlaps,'read/prepared process intervals overlap')
    complete=ra['complete'] and pa['complete']
    audit={'complete':complete,'reads':ra,'prepared':pa,'cross_suite_overlap':overlaps,
           'independent_checksum_reconstruction':True,'analyzer_sha256':sha(__file__),
           'phase_50ms_floor_ns':MIN_PHASE_NS,'prepared_short_phases':[dict(id=r['id'],mode=r['mode'],block=r['block'],position=r['position'],cpu_ns=r['cpu_ns'],wall_ns=r['wall_ns']) for r in prepared['phases'] if not r['phase_50ms_qualified']]}
    save(a.output/'audit.json',audit)
    if ra['complete']:
        csvwrite(a.output/'reads-runs.csv',read_rows);csvwrite(a.output/'reads-pairs.csv',read_pairs);csvwrite(a.output/'reads-summary.csv',read_summary)
    if pa['complete']:
        for name,rows in prepared.items():csvwrite(a.output/f'prepared-{name}.csv',rows)
        if 'interruption' in pa:
            tail=set(pa['interruption']['remaining_original_ids'])
            affected={tuple(r[d] for d in ('keys','key_bytes','shards','reuse','hit_percent','query_type')) for r in prepared['pairs'] if r['id'] in tail}
            dims=['keys','key_bytes','shards','reuse','hit_percent','query_type']
            original=[r for r in prepared['pairs'] if r['id'] not in tail and tuple(r[d] for d in dims) in affected]
            sensitivity=paired_summary(original,dims,['cpu_ratio','wall_ratio'],expected_pairs=4)
            for r in sensitivity:
                all_row=next(x for x in prepared['summary'] if all(x[d]==r[d] for d in dims) and x['metric']==r['metric'])
                r['all_five_ratio_median']=all_row['ratio_median'];r['all_five_favorable']=all_row['favorable']
                r['median_direction_changed']=(r['ratio_median']<1)!=(all_row['ratio_median']<1)
            csvwrite(a.output/'prepared-continuation-sensitivity.csv',sensitivity)
            audit['continuation_sensitivity']={'affected_query_type_cells':len(affected),'metric_rows':len(sensitivity),
                                               'median_direction_changed':sum(r['median_direction_changed'] for r in sensitivity),
                                               'scope':'Original four observed repeats vs all five; unknown original attempt remains unknown, not discarded as success.'}
            save(a.output/'audit.json',audit)
    if complete:
        save(a.output/'summary.json',{'complete':True,'reads':read_summary,'prepared':prepared['summary'],
                                    'qualification':{'short_phase_count':len(audit['prepared_short_phases']),'total_prepared_phases':len(prepared['phases'])}})
        (a.output/'REPORT.zh_CN.md').write_text(report(ra,pa,read_rows,read_summary,prepared))
    print(json.dumps({'complete':complete,'reads':ra['recorded'],'prepared':pa['recorded'],'short_phases':len(audit['prepared_short_phases']),'output':str(a.output)},ensure_ascii=False))


if __name__=='__main__':
    main()
