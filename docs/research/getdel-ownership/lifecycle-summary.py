"""Report CPU for all calls through freeing, held-point memory and entry-to-free tails."""
import csv
import itertools
from pathlib import Path
from statistics import median
p=Path(__file__).parent
out=[]
for name,expected in [('reclaim',120),('origin',60)]:
    rows=list(csv.DictReader((p/(name+'.csv')).open()))
    assert len(rows)==expected
    def cell(r): return r['engine'], r['producer'],r['op']
    for k,g in itertools.groupby(sorted(rows,key=cell),cell):
        modes={int(r['sample']):[] for r in rows}
        for r in g:
            assert r['verified']==r['n'] and int(r['n'])==524288
            assert int(r['samples'])==int(r['release_samples'])==(131072 if int(r['sample']) else 0)
            modes[int(r['sample'])].append(r)
        assert [len(modes[s]) for s in [0,4]]==[5,5]
        row=dict(driver=name,engine=k[0],producer=k[1],operation=k[2])
        for key in ('process_ns','worker_full_ns','worker_inner_ns','cleanup_worker_ns','setup_process_ns','incl_oracle_process_ns'):
            row[key+'_per_op']=round(median(int(r[key])/int(r['n']) for r in modes[0]),3)
        row['Mops_complete']=round(median(int(r['n'])*1e3/int(r['wall_full_ns']) for r in modes[0]),3)
        for key in ['before_rss_kib','before_pss_kib','retained_memory_rss_kib','retained_memory_pss_kib','after_rss_kib','after_pss_kib']:
            row[key.replace('kib','MiB')]=round(median(int(r[key])/1024 for r in modes[0]),2)
        for key in ('p95','p99','p999','release_p95','release_p99','release_p999'):
            row[key+'_us']=round(median(int(r[key])/1000 for r in modes[4]),3)
        out.append(row)
with (p/'lifecycle-absolute.csv').open('w') as f:
    w=csv.DictWriter(f,list(out[0]));w.writeheader();w.writerows(out)
