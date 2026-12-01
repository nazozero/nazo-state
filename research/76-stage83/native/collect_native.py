#!/usr/bin/env python3
"""Project native acceptance receipts and role-relevant summaries without logs or ELFs."""
import csv
import gzip
import hashlib
import json
from pathlib import Path
import statistics
import sys

R=Path('/workspace/nazo-stage83-native')
O=R/'native-stage83'
sha=lambda p:hashlib.file_digest(p.open('rb'),'sha256').hexdigest()
read=lambda p:json.loads(p.read_text())

def collect():
    plan=read(O/'plan.json')
    report=read(R/'native-summary.json')
    assert report['planned']==len(plan['rows']) and report['plan_sha256']==sha(O/'plan.json')
    rows={r['id']:r for r in report['raw']}
    env=plan['created_environment']
    cpuset=plan['cpus']
    model=next(l.split(':',1)[1].strip() for l in env['files']['/proc/cpuinfo'].splitlines() if l.startswith('model name'))
    records=[]
    for spec in plan['rows']:
        row=rows.get(spec['id'])
        if not row:continue
        d=Path(spec['directory'])
        rec=read(d/'receipt.json')
        assert sha(d/'receipt.json')==row['receipt_sha256']
        if row['status']!='recorded' or 'validation_error' in row:continue
        raw=read(d/'stdout.jsonl')
        measure=raw['result']['measurement']

        def tval(b, field):
            file=f'/sys/fs/cgroup/{b}/cpu.stat'
            text=(rec.get(field) or {}).get('files',{}).get(file)
            if not isinstance(text,str):return None
            return {k:int(v) for k,v in (l.split() for l in text.splitlines())}
        cgroups=[b for b in ['cpu','cpu,cpuacct',''] if tval(b,'before') and tval(b,'after')]
        sched=[]
        for match in ['before','after']:
            files=rec[match]['files']
            stat={l.split()[0]:list(map(int,l.split()[1:])) for l in files['/proc/stat'].splitlines()
                  if l.startswith('cpu') and l.split()[0] in {f'cpu{c}' for c in cpuset}}
            sched.append(stat)
        steal={cpu:sched[1][cpu][7]-vals[7] for cpu,vals in sched[0].items() if cpu in sched[1]}
        records.append(dict(id=spec['id'],process_start=raw['process_start'],
                            populated=raw['result']['populated_client'],
                            measurement_start=measure['client_before'],measurement_end=measure['client_after'],
                            peak=measure['total_sampled_peak'],
                            process_cpu_before_ns=measure['process_cpu_before_ns'],
                            process_cpu_after_ns=measure['process_cpu_after_ns'],
                            recorded_lifecycle_wall_ns=rec['ended_unix_ns']-rec['before']['unix_ns'],
                            full_process_cpu=None,
                            warmup_cpu_ns=raw['result']['warmup']['client_cpu_ns'],
                            role_ops={k:measure[k] for k in ['read_operations','write_operations','transactions','churn_pairs']},
                            maintenance_calls=measure['maintenance_calls'],
                            storage_config=raw['result'].get('effective_configuration'),
                            guest_cpu_steal_delta_ticks=steal,
                            visible_cpu_stat_delta={c:{k:tval(c,'after')[k]-v for k,v in tval(c,'before').items()
                                                       if k in tval(c,'after')} for c in cgroups}))
    def write_gzip(path,obj):
        with gzip.GzipFile(filename=str(path),mode='wb',mtime=0) as out:
            out.write(json.dumps(obj,separators=(',',':'),allow_nan=False,ensure_ascii=False).encode()+b'\n')

    write_gzip(R/'native-receipts-project.json.gz',records)
    compact=dict(schema='stage83-native-site-v1',uname=env['uname'],cpu_model=model,
                 cpu_allowlist=cpuset,affinity=env['affinity'],topology=env['topology'],
                 cgroup={k:v for k,v in env['files'].items() if k.startswith('/sys/fs/cgroup')},
                 proc_cgroup=env['files']['/proc/self/cgroup'],
                 guest_physical_exclusivity='unknown',shutdown_storage=(R/'fs-native.txt').read_text(),
                 process_observability='guest namespace only',qualified_steady_cpu='phase process clock for all native threads')
    (R/'native-site.json').write_text(json.dumps(compact,indent=2)+'\n')
    n_s=[r for r in report['raw'] if r['status']=='recorded' and 'validation_error' not in r]
    names=['throughput','cpu_ns_per_op','rss_kib','pss_kib','p95_ns','p99_ns','p999_ns']
    packs={}
    for r in n_s:packs.setdefault((r['cell'],r['arm'],r['work'],r['workers'],r['payload'],r['durability'],r['pass_name']),[]).append(r)
    with (R/'native-absolute.tsv').open('w') as f:
        w=csv.writer(f,delimiter='\t')
        w.writerow(['cell','arm','work','workers','payload','durability','pass','n']+[m+'-median' for m in names]+[m+'-min' for m in names]+[m+'-max' for m in names])
        for k,rs in sorted(packs.items()):
            vals={m:[r[m] for r in rs if r.get(m) is not None] for m in names}
            values=[fn(vals[m]) if vals[m] else None for fn in [statistics.median,min,max] for m in names]
            w.writerow([*k,len(rs),*values])
    with (R/'native-paired.tsv').open('w') as f:
        w=csv.writer(f,delimiter='\t')
        w.writerow(['cell','reference','work','workers','payload','durability','pass','n']+[m+'-median [min,max];n;favorable' for m in names])
        for v in report['summary']:
            formatted=[]
            for name in names:
                m=v['metrics'][name]
                formatted.append(None if not m else f"{m['median']:.4f} [{m['min']:.4f},{m['max']:.4f}];{m['n']};{m['favorable']}")
            w.writerow([v[k] for k in ['cell','ref','work','workers','payload','durability','pass_name','pair_count']]+formatted)
    with gzip.GzipFile(filename=str(R/'native-plan.json.gz'),mode='wb',mtime=0) as dst: dst.write((O/'plan.json').read_bytes())
    print(json.dumps(dict(planned=report['planned'],recorded=report['recorded'],
                          faults=report['faults'],missing=report['missing'],compact_receipts=len(records))))

if __name__=='__main__':collect()

