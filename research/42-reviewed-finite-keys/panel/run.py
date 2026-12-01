#!/usr/bin/env python3
"""Four-round public API screen for fix, direct-pair, lazy-clock, and interaction."""
import argparse
import csv
import fcntl
import hashlib
import json
import math
import os
import platform
import statistics
import subprocess
from datetime import datetime, timezone
from pathlib import Path

ARMS = ('B', 'D', 'L', 'DL')
WRITE_ARMS = ('B', 'DL', 'A', 'B2')
SQUARE = ((0, 1, 3, 2), (1, 2, 0, 3), (2, 3, 1, 0), (3, 0, 2, 1))
CELLS = ('tx2-untimed', 'tx2-sampled', 'changing-write', 'tx20-open')
PAIRS = (('B', 'A'), ('D', 'B'), ('L', 'B'), ('DL', 'B'), ('DL', 'D'), ('DL', 'L'), ('B2', 'B'))
Q = (('p95', 95, 100), ('p99', 99, 100), ('p999', 999, 1000))
OPEN_BOUNDS = {'api': 'start_to_finish', 'wait': 'arrival_to_start', 'e2e': 'arrival_to_finish'}
AGG = ('ops_s', 'cpu_ns_op', 'rss_kib', 'pss_kib', 'rss_before_kib', 'pss_before_kib',
       'rss_after_kib', 'pss_after_kib')

def sha(path):
    with path.open('rb') as data:
        return hashlib.file_digest(data, 'sha256').hexdigest()

def stamp():
    return datetime.now(timezone.utc).isoformat()

def schedule():
    entries = []
    for r in range(4):
        for cell in CELLS[r:] + CELLS[:r]:
            members = WRITE_ARMS if cell == 'changing-write' else ARMS
            order = [members[i] for i in SQUARE[r]]
            if cell != 'changing-write':
                order.insert(0 if r % 2 == 0 else len(order), 'A')
            entries.extend((r, cell, arm, slot) for slot, arm in enumerate(order))
    return entries

def save_json(path, value):
    path.write_text(json.dumps(value, indent=2) + '\n')

def save_csv(path, rows):
    names = list(dict.fromkeys(k for row in rows for k in row))
    with path.open('w', newline='') as f:
        w = csv.DictWriter(f, names)
        w.writeheader()
        w.writerows(rows)

def command(elf_dir, raw_dir, cpus, rnd, cell, arm):
    variant = 'B' if arm == 'B2' else arm
    kind = 'open' if cell == 'tx20-open' else 'closed'
    cmd = ['taskset', '-c', cpus, str(elf_dir / f'{variant}-{kind}'), '--engine', 'nazo',
           '--shards', '256', '--keys', '65536', '--seed', str(42 + 17*rnd)]
    if kind == 'open':
        return cmd + ['--work', 'tx20', '--workers', '4', '--worker-cpus', cpus, '--value-bytes', '64',
                      '--rate', '250000', '--duration-ms', '3000', '--warmup-ms', '500', '--spin-ns', '0']
    return cmd + ['--workload', 'changing_write' if cell=='changing-write' else 'tx2',
                  '--mode', 'memory', '--pass', 'sampled' if cell=='tx2-sampled' else 'throughput',
                  '--sample-every', '16', '--threads', '4', '--payload', '64', '--seconds', '2', '--warmup',
                  '0.25', '--pipeline', '1', '--io-threads', '1', '--directory', str(raw_dir/'data')]

def quantiles(hist, bins, prefix):
    n = hist['samples']
    assert n >= 100000 and sum(count for _, count in bins) == n
    assert all(bins[i-1][0] < bins[i][0] for i in range(1,len(bins)))
    out = {prefix+'samples': n}
    for key, num, den in Q:
        rank = (n*num + den-1)//den
        total = 0
        for upper, count in bins:
            total += count
            if total >= rank:
                # The upstream HDR crate uses ceil(quantile * count) in f64.
                if upper != hist[key+'_ns']:
                    fp_rank = math.ceil((num/den)*n)
                    assert fp_rank != rank
                    fp_total = 0
                    for fp_upper, fp_count in bins:
                        fp_total += fp_count
                        if fp_total >= fp_rank:
                            assert fp_upper == hist[key+'_ns']
                            break
                out[prefix+key+'_ns'] = hist[key+'_ns']
                break
    return out

def observation(raw, cell):
    v = json.loads(raw.read_bytes())
    if cell != 'tx20-open':
        result = v['result']
        m, oracle = result['measurement'], result['oracle']
        is_tx = cell.startswith('tx2-')
        assert oracle['passed'] and oracle['verified_keys'] == 65536
        assert oracle['kind'] == ('exact_per_key_net_delta' if is_tx else 'exact_key_and_version_full_payload')
        assert m['errors'] == 0 and m['operations'] > 0
        assert result['warmup']['errors'] == 0
        assert m['transactions' if is_tx else 'write_operations'] == m['operations']
        out = {'ops':m['operations'], 'ops_s':m['operations_per_second'], 'cpu_ns_op':m['total_cpu_ns_per_operation'],
               'cpu_qualified':True, 'rss_kib':m['total_sampled_peak']['rss_kib'],
               'pss_kib':m['total_sampled_peak']['pss_kib'], 'oracle':oracle['kind'],
               'verified_keys':oracle['verified_keys'], 'errors':0, 'elapsed_s':m['elapsed_seconds'],
               'cpu_window_ns':m['process_cpu_wall_window_ns'], 'process_cpu_ns':m['client_cpu_ns'],
               'worker_cpu_ns':m['worker_cpu_ns']}
        assert out['rss_kib'] > 0 and out['pss_kib'] > 0
        assert math.isclose(out['ops']/out['elapsed_s'],out['ops_s'])
        assert math.isclose(out['process_cpu_ns']/out['ops'],out['cpu_ns_op'])
        h = m['latency']
        if cell == 'tx2-sampled':
            assert abs(h['samples'] - m['operations']/16) <= 4
            out.update(quantiles(h, m['latency_hdr']['recorded_buckets'], 'api_'))
        else:
            assert h['samples'] == 0
        return out
    m = v['metrics']
    assert v['semantic_checks_pass'] and v['final_payload_errors'] == v['warmup_errors'] == m['errors'] == 0
    assert v['api_calls'] == m['offered'] == m['completed'] == v['expected_offered'] == 750000
    assert m['reads']+m['writes']==m['completed']
    out = {'ops':m['completed'], 'ops_s':v['completed_ops_per_second_including_drain'],
           'cpu_ns_op':v['process_cpu_ns_per_completed'], 'cpu_qualified':v['cpu_accounting_qualified'],
           'rss_before_kib':v['memory_before']['rss_kib'], 'pss_before_kib':v['memory_before']['pss_kib'],
           'rss_after_kib':v['memory_after']['rss_kib'], 'pss_after_kib':v['memory_after']['pss_kib'],
           'oracle':'scheduled_count_and_full_final_payloads', 'errors':0,
           'reads':m['reads'], 'transactions':m['writes'], 'drain_ns':v['request_drain_ns'],
           'backlog_ns':v['warmup_backlog_ns'], 'cpu_snapshot_late_ns':v['cpu_snapshot_late_ns'],
           'voluntary_switches':v['process']['voluntary_context_switches'],
           'involuntary_switches':v['process']['involuntary_context_switches'],
           'minor_faults':v['process']['minor_faults'], 'major_faults':v['process']['major_faults']}
    assert out['cpu_qualified']==(out['backlog_ns']==0 and out['cpu_snapshot_late_ns']<=1000000)
    assert min(out[k] for k in AGG if k in out and k.endswith('_kib'))>0
    for role,h,n in (('all',m,m['completed']),('read',m['read_latency'],m['reads']),('tx',m['write_latency'],m['writes'])):
        for bound,field in OPEN_BOUNDS.items():
            hist = h[field]
            assert hist['samples']==n
            out.update(quantiles(hist, hist['recorded_buckets'], role+'_'+bound+'_'))
    return out

def summarize(rows, out):
    pairs, absolute, interaction = [], [], []
    for cell in CELLS:
        index={(x['round'],x['arm']):x for x in rows if x['cell']==cell}
        arms=list(dict.fromkeys(a for r,a in index))
        obs=list(index.values())[0]
        metrics=[k for k in obs if k in AGG or k.endswith(('_p95_ns','_p99_ns','_p999_ns'))]
        for k in metrics:
            for arm in arms:
                selected=[index[(r,arm)][k] for r in range(4)
                          if k!='cpu_ns_op' or index[(r,arm)]['cpu_qualified']]
                if selected:
                    absolute.append(dict(cell=cell,arm=arm,metric=k,n=len(selected),median=statistics.median(selected)))
            for arm,base in PAIRS:
                if not {arm,base}.issubset(arms):
                    continue
                ratios=[]
                for r in range(4):
                    d,b=index[r,arm],index[r,base]
                    if k=='cpu_ns_op' and not (d['cpu_qualified'] and b['cpu_qualified']):
                        continue
                    if b[k]>0:
                        ratios.append(d[k]/b[k])
                if ratios:
                    pairs.append(dict(cell=cell,comparison=arm+'/'+base,metric=k,pairs=len(ratios),
                                      median=statistics.median(ratios),minimum=min(ratios),maximum=max(ratios),
                                      lower=sum(v<1 for v in ratios),equal=sum(v==1 for v in ratios)))
            if set(ARMS).issubset(arms) and k in ['ops_s','cpu_ns_op','api_p95_ns','api_p99_ns','api_p999_ns']:
                ratios=[]
                for r in range(4):
                    if k=='cpu_ns_op' and not all(index[r,a]['cpu_qualified'] for a in ARMS):
                        continue
                    v={a:index[r,a][k] for a in ARMS}
                    ratios.append((v['DL']/v['D'])/(v['L']/v['B']))
                if ratios:
                    interaction.append(dict(cell=cell,metric=k,rounds=len(ratios),median=statistics.median(ratios),
                                            minimum=min(ratios),maximum=max(ratios)))
    save_csv(out/'paired.csv',pairs)
    save_csv(out/'absolute.csv',absolute)
    save_csv(out/'interaction.csv',interaction)
    save_json(out/'summary.json', dict(processes=len(rows),operations=sum(x['ops'] for x in rows),
              open_cpu_qualified=sum(x['cpu_qualified'] for x in rows if x['cell']=='tx20-open'),
              open_processes=sum(x['cell']=='tx20-open' for x in rows),zero_error_oracles=len(rows),
              independent_rounds=4,formal_minimum=5,
              ratios='Per-round ratio, then median; resource/tail rows with no eligible denominator omitted.',
              intervention='(DL/D)/(L/B) per round; an interaction contrast, without mechanistic attribution.'))

def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('--elf-dir',type=Path,required=True)
    p.add_argument('--raw',type=Path,required=True)
    p.add_argument('--out',type=Path,required=True)
    p.add_argument('--cpus',default='0,1,2,3')
    p.add_argument('--lock',default='/tmp/nazo-state-round5-timing.lock')
    p.add_argument('--verify-only',action='store_true',help='Recompute from already measured local JSON; do not start processes.')
    args=p.parse_args()
    binary,raw,out=(x.resolve() for x in [args.elf_dir,args.raw,args.out])
    jobs=schedule()
    assert len(jobs)==len(set(jobs))==76
    assert len(set(args.cpus.split(',')))==4
    if args.verify_only:
        plan=json.loads((out/'plan.json').read_text())
        expected={(r['round'],r['cell'],r['arm']):r for r in csv.DictReader((out/'rows.csv').open())}
    else:
        raw.mkdir(parents=True,exist_ok=False)
        out.mkdir(parents=True,exist_ok=False)
        cpuinfo=Path('/proc/cpuinfo').read_text()
        elf={f'{a}-{k}':sha(binary/f'{a}-{k}') for a in ('A',*ARMS) for k in ('open','closed')}
        assert len(elf)==len(set(elf.values()))==10
        plan=dict(utc=stamp(),kernel=platform.release(),allowlist=sorted(os.sched_getaffinity(0)),used=args.cpus,
                  cpu_model=next((l.split(':',1)[1].strip() for l in cpuinfo.splitlines() if l.startswith('model name')),None),
                  cgroup=Path('/proc/self/cgroup').read_text().strip(),cpu_max=None,exclusive_cores='unverified',
                  worker_affinity='closed process cpuset only; open pins each worker',
                  store_salt='fresh RandomState per process; workload seed matched within rounds',
                  perf_events='no hardware attribution attempted',elf_sha256=elf,runner_sha256=sha(Path(__file__)),
                  rounds=4,write_same_elf='B2 runs B-closed in another process',raw_dir=str(raw),lock=args.lock,
                  plan=[dict(round=r,cell=c,arm=a,slot=s,argv=command(binary,raw,args.cpus,r,c,a)) for r,c,a,s in jobs])
        quota=Path('/sys/fs/cgroup/cpu.max')
        if quota.exists():
            plan['cpu_max']=quota.read_text().strip()
        save_json(out/'plan.json',plan)
    rows=[]
    with open(args.lock,'a') as lock:
        fcntl.flock(lock,fcntl.LOCK_EX)
        for r,cell,arm,slot in jobs:
            seq=len(rows); job=plan['plan'][seq]
            assert (r,cell,arm,slot)==(job['round'],job['cell'],job['arm'],job['slot'])
            ident=f'r{r}-{cell}-{arm}'
            filename=raw/(ident+'.json')
            if not args.verify_only:
                with filename.open('xb') as f, (raw/(ident+'.stderr')).open('xb') as e:
                    subprocess.run(job['argv'],stdout=f,stderr=e,timeout=90,check=True)
            elfarm='B' if arm=='B2' else arm
            elf=plan['elf_sha256'][elfarm+('-open' if cell=='tx20-open' else '-closed')]
            row=dict(round=r,cell=cell,arm=arm,slot=slot,sha256=sha(filename),elf_sha256=elf,**observation(filename,cell))
            if args.verify_only:
                prior=expected[str(r),cell,arm]
                assert all(str(v)==prior[k] for k,v in row.items())
            rows.append(row)
            if not args.verify_only:
                save_csv(out/'rows.csv',rows)
                print(f'{len(rows)}/{len(jobs)} {ident} ok',flush=True)
    summarize(rows,out)
    print(f'Checked {len(rows)} processes',flush=True)

if __name__=='__main__':
    main()
