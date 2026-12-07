from pathlib import Path
import csv,json,statistics as st,sys
root=Path(__file__).resolve().parent
phase=sys.argv[1]
folder=root if phase=='local' else root/'final'
arms={'production':['prodwrite','aof_fence'],'local':['os','local','aof_fence'],'f4local':['f4os','f4local','aof_fence'],'archive':['full','reuse','f3','aof_snapshot','epoch'],'parallel_extra':['f4parallel','reuse','aof_snapshot'],'parallel':['f4parallel','reuse','aof_snapshot']}[phase]
def write(n,rs):
    with (folder/(phase+'-'+n+'.csv')).open('w',newline='',encoding='utf-8') as f:
        w=csv.DictWriter(f,fieldnames=rs[0]);w.writeheader();w.writerows(rs)
def scale(m,k,q):
    return m[k]/q if k in m else None
g={}
for h in ['0js','78t','bad']:
    ls=(folder/h/(phase+'.jsonl')).read_text().splitlines()
    expect={'production':64,'local':192,'f4local':90,'archive':250,'parallel_extra':54,'parallel':54}[phase]
    assert len(ls)==expect,(h,phase,len(ls))
    for line in ls:
        r=json.loads(line);m=r['metrics']; assert r['host']==h and not r['returncode']
        assert m['operations']==m['read_ops']+m['write_ops'] and m['verified_live']==m['verified_live_reopen']==m['keys']
        if r['arm'] not in ['prodwrite','aof_fence','aof_snapshot','epoch']: assert m['wal_records']==m['write_ops'] and m['pending_after_drain']==0
        if r['arm'] in ['full','reuse','f4parallel','f3']:assert m['verified_archive_reopen']==m['keys']
        row=g.setdefault((h,r['case'],r['pair'],r['arm']),{})
        assert r['timed'] not in row
        row[r['timed']]=m
rows=[]
for (h,c,i,a),ms in sorted(g.items()):
    m,t=ms[False],ms[True];ops=m['operations']
    assert m['seed']==t['seed'] and t['all_n']==ops
    saves=[v for k,v in m.items() if k.startswith('save_') and k.endswith('_ns')]
    rows.append(dict(host=h,case=c,pair=i,seed=m['seed'],arm=a,ops=ops,reads=m['read_ops'],writes=m['write_ops'],remaining=m.get('pending_after_drain'),
        ops_s=ops*1e9/m['wall_ns'],cpu_us_op=m['cpu_ns']/1000/ops,all_p99_us=scale(t,'all_p99_ns',1000),all_p999_us=scale(t,'all_p999_ns',1000),
        overlap_n=t['overlap_n'],overlap_p99_us=scale(t,'overlap_p99_ns',1000),overlap_p999_us=scale(t,'overlap_p999_ns',1000),
        save_ms=st.median(saves)/1e6 if saves else None,first_save_ms=m['first_save_ns']/1e6,first_kernel_write_mib=m['first_save_kernel_write_bytes']/2**20,
        first_proc_read_mib=m['first_save_rchar']/2**20,final_save_ms=m['final_save_ns']/1e6,window_proc_read_mib=m['window_rchar']/2**20,
        window_kernel_write_mib=m['kernel_write_bytes']/2**20,window_wchar_mib=m['write_call_bytes']/2**20,
        hot_hwm_mib=m['hot_hwm_kib']/1024,hot_pss_mib=m['hot_final_pss_kib']/1024,physical_rotations=m.get('physical_rotations'),full=m.get('rejected_full'),
        total_logical_mib=m['final_file_bytes']/2**20,live_logical_mib=m['live_bytes']/2**20,archive_logical_mib=m['archive_bytes']/2**20,
        archive_unique_mib=scale(m,'archive_unique_bytes',2**20),archive_allocated_mib=scale(m,'archive_allocated_bytes',2**20),
        linked_names=m.get('archive_link_names'),live_reopen_ms=m['live_open_ns']/1e6,archive_restore_ms=scale(m,'archive_open_ns',1e6),
        archive_restore_write_mib=scale(m,'archive_open_write_bytes',2**20),archive_restore_hwm_mib=scale(m,'archive_open_hwm_kib',1024)))
write('rounds',rows)
s=[];pairs=[]
for host in ['all','0js','78t','bad']:
 for c in sorted({r['case'] for r in rows}):
    group=[r for r in rows if r['case']==c and (host=='all' or r['host']==host)]
    for a in arms:
        ref=[r for r in group if r['arm']==a]
        rd={(r['host'],r['pair']):r for r in ref}
        for metric in list(rows[0])[5:]:
            seq=[r[metric] for r in ref if r[metric] is not None]
            if seq:s.append(dict(host=host,case=c,arm=a,metric=metric,n=len(seq),median=st.median(seq),minimum=min(seq),maximum=max(seq)))
            for cand in arms:
                if cand==a:continue
                rr=[]
                for r in group:
                    if r['arm']!=cand:continue
                    v=rd[r['host'],r['pair']][metric]
                    if v not in [0,None] and r[metric] is not None:rr.append(r[metric]/v)
                if rr:pairs.append(dict(host=host,case=c,candidate=cand,reference=a,metric=metric,n=len(rr),median=st.median(rr),minimum=min(rr),maximum=max(rr),higher=sum(x>1 for x in rr),lower=sum(x<1 for x in rr)))
write('absolute',s);write('ratios',pairs)
print(phase,len(g)*2,'ops',sum(m['operations'] for ms in g.values() for m in ms.values()))
for r in pairs:
    if r['host']=='all' and r['metric']=='ops_s' and r['candidate']=={'production':'prodwrite','local':'os','f4local':'f4os','archive':'reuse','parallel_extra':'f4parallel','parallel':'f4parallel'}[phase] and r['reference'] in ['aof_fence','aof_snapshot','full','reuse']:
        print(r['case'],r['candidate'],r['reference'],round(r['median'],3),r['higher'],r['n'])
