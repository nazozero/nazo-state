import csv,hashlib,json,sys
from pathlib import Path
from statistics import median
p=Path(sys.argv[1] if len(sys.argv)>1 else '.').resolve()
narrow='--narrow' in sys.argv
prefix='narrow-' if narrow else ''
arms=['combined','epoch'] if narrow else ['combined','local','aof_fence','aof_snapshot']
hosts=['0js','78t','bad']
shas={name:bytes.fromhex(digest).hex() for digest,name in (line.split() for line in (p/'SHA256SUMS').read_text().splitlines())}
groups={}
for h in hosts:
    data=[json.loads(s) for s in (p/h/('narrow.jsonl' if narrow else 'raw.jsonl')).read_text().splitlines()]
    assert len(data)==(8 if narrow else 40)
    for r in data:
        m=r['metrics']; a=r['arm']; load=r['workload']; pair=r['pair']; timed=r['timed']
        assert r['sha256']==shas[a] and r['returncode']==0 and r['host']==h
        assert m['value_bytes']==4096 and m['writers']==4 and m['shards']==8 and m['keys']==4096
        n=32768 if load=='dispersed' else 256
        assert m['operations']==n and m['verified_live']==m['verified_live_reopen']==4096
        assert m['rounds']==8 and m['timed']==int(timed) and m['seed']==91111+17*pair
        assert m['final_file_bytes']==m['live_bytes']+m['archive_bytes']
        if a=='combined': assert m['verified_archive_reopen']==4096 and m['archive_bytes']>0 and m['restored_file_bytes']>0
        if a in ['combined','local']:
            assert m['wal_records']==n and m['pending_after_drain']==0 and m['physical_rotations']>0
            assert m['physical_rotations']==sum(m[f'shard_{i}_closed_generation']-m[f'shard_{i}_initial_generation'] for i in range(8))
        k=(h,load,pair,a)
        assert timed not in groups.setdefault(k,{})
        groups[k][timed]=m
def write(name, rows):
    with (p/name).open('w',newline='',encoding='utf-8') as f:
        w=csv.DictWriter(f,fieldnames=rows[0]);w.writeheader(); w.writerows(rows)
rows=[]
for (h,load,pair,a), pairdata in sorted(groups.items()):
    u,t=pairdata[False],pairdata[True]
    assert t['all_n']==u['operations']
    def scaled(d,k,div=1): return d[k]/div if k in d else None
    n=u['operations']
    row=dict(host=h,workload=load,pair=pair,seed=u['seed'],arm=a,operations=n,
        ops_s=n*1e9/u['wall_ns'],drained_ops_s=n*1e9/u['drained_wall_ns'],cpu_us_op=u['cpu_ns']/1e3/n,
        save_ms=median(u[f'save_{i}_ns'] for i in range(8))/1e6,final_save_ms=u['final_save_ns']/1e6,
        overlap_n=t['overlap_n'],overlap_p99_us=scaled(t,'overlap_p99_ns',1e3),overlap_p999_us=scaled(t,'overlap_p999_ns',1e3),
        all_p99_us=scaled(t,'all_p99_ns',1e3),all_p999_us=scaled(t,'all_p999_ns',1e3),
        physical_rotations=u.get('physical_rotations'),worker_rotations=u.get('worker_rotations'),full=u.get('rejected_full'),
        wal_records=u.get('wal_records'),wal_syncs=u.get('wal_syncs'),window_write_mib=u['kernel_write_bytes']/2**20,
        window_wchar_mib=u['write_call_bytes']/2**20,hot_hwm_mib=u['hot_hwm_kib']/1024,hot_pss_mib=u['hot_final_pss_kib']/1024,
        live_mib=u['live_bytes']/2**20,archive_mib=u['archive_bytes']/2**20,retained_mib=u['final_file_bytes']/2**20,
        live_reopen_ms=u['live_open_ns']/1e6,live_reopen_cpu_ms=u['live_open_cpu_ns']/1e6,
        live_reopen_write_mib=u['live_open_write_bytes']/2**20,live_reopen_hwm_mib=u['live_open_hwm_kib']/1024,
        archive_restore_ms=scaled(u,'archive_open_ns',1e6),archive_restore_cpu_ms=scaled(u,'archive_open_cpu_ns',1e6),
        archive_restore_write_mib=scaled(u,'archive_open_write_bytes',2**20),archive_restore_hwm_mib=scaled(u,'archive_open_hwm_kib',1024),
        restored_mib=scaled(u,'restored_file_bytes',2**20))
    rows.append(row)
write(prefix+'rounds.csv',rows)
sums=[]; ratios=[]
for host in ['all',*hosts]:
    for load in ['dispersed','sparse']:
        sub=[x for x in rows if x['workload']==load and host in ['all',x['host']]]
        combo={(x['host'],x['pair']):x for x in sub if x['arm']=='combined'}
        for a in arms:
            ref=[x for x in sub if x['arm']==a]
            for k in list(rows[0])[5:]:
                vs=[x[k] for x in ref if x[k] is not None]
                if vs:
                    sums.append(dict(host=host,workload=load,arm=a,metric=k,n=len(vs),median=median(vs),minimum=min(vs),maximum=max(vs)))
                if a=='combined': continue
                rel=[combo[x['host'],x['pair']][k]/x[k] for x in ref if x[k] not in [None,0] and combo[x['host'],x['pair']][k] is not None]
                if rel:
                    ratios.append(dict(host=host,workload=load,reference=a,metric=k,n=len(rel),median=median(rel),minimum=min(rel),maximum=max(rel),lower=sum(x<1 for x in rel),higher=sum(x>1 for x in rel)))
write(prefix+'absolute.csv',sums);write(prefix+'ratios.csv',ratios)
for l in ['dispersed','sparse']:
    for a in arms:
        print(l,a,{x['metric']:round(x['median'],3) for x in sums if x['host']=='all' and x['arm']==a and x['workload']==l and x['metric'] in ['ops_s','cpu_us_op','save_ms','overlap_n','overlap_p99_us','overlap_p999_us','physical_rotations','window_write_mib','hot_hwm_mib','retained_mib','live_reopen_ms','archive_restore_ms','archive_restore_hwm_mib','archive_restore_write_mib']})
print('ratios to local')
for x in ratios:
    if x['host']=='all' and x['reference']==('epoch' if narrow else 'local') and x['metric'] in ['ops_s','overlap_p99_us','overlap_p999_us','window_write_mib','retained_mib','all_p999_us','cpu_us_op','save_ms']:
        print(x['workload'],x['metric'],*[round(x[k],3) for k in ['median','minimum','maximum','lower','higher','n']])
