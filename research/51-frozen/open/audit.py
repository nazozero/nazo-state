"""Audit completion, histogram counts and paired ratios for one wire deployment."""
from pathlib import Path
from statistics import median
import gzip
import json
import sys
import hashlib

root=Path(sys.argv[1])
plan=json.loads((root/'plan.json').read_text()); rows=[]
for spec in plan['rows']:
    label='{rep:02d}-{rate}-{engine}'.format(**spec)
    p=root/label
    if not (p/'receipt.json').exists():
        rows.append(dict(**spec,status='failed or missing'));continue
    data=json.loads(gzip.decompress((p/'stdout.json.gz').read_bytes()))
    receipt=json.loads((p/'receipt.json').read_text())
    n=data['completed']
    assert data['offered']==n+data['dropped']
    assert sum(x[0]['count'] for x in data['roles'].values())==n
    assert len(data['role_cutoff'])==2 and sum(data['role_cutoff'])==data['before_cutoff']
    def hstats(h):
        entries=h['bins']; assert sum(b[1] for b in entries)==h['count']
        return {k:v for k,v in h.items() if k!='bins'}
    s_cpu=data['server_ticks']*1e9/receipt['ticks_per_sec']
    mem=receipt['samples_kib']
    row=dict(**spec,status='recorded',n=n,dropped=data['dropped'],offered=data['offered'],admitted=n,cutoff=data['before_cutoff'],drained_after=n-data['before_cutoff'],
             tput=n*1e9/data['wall_ns'],server_cpu=s_cpu/n,client_cpu=data['client_cpu_ns']/n,total_cpu=(s_cpu+data['client_cpu_ns'])/n,
             producer_cpu=data['producer_cpu_ns']/n,stages=[hstats(h) for h in data['latency_ns']],roles={r:[hstats(h) for h in hs] for r,hs in data['roles'].items()})
    for who in ['service','client']:
        for k in ['Rss','Pss']:
            values=[s[who][k] for s in mem if k in s[who]]
            row[who+'_'+k+'_peak']=max(values) if values else None
            row[who+'_'+k+'_median']=median(values) if values else None
    rows.append(row)
by={(r['rep'],r['rate'],r['engine']):r for r in rows}
paired=[]
for rate in sorted(set(x['rate'] for x in rows)):
    for comparator in ['redis','valkey']:
        ratios=[]
        for rep in range(5):
            a,b=(by[(rep,rate,e)] for e in ['nazo',comparator])
            if any(x['status']!='recorded' or x['dropped']!=0 for x in (a,b)):
                ratios.append(dict(rep=rep,matched=False));continue
            rr=dict(rep=rep,matched=True)
            for k in ['tput','server_cpu','total_cpu','service_Rss_peak','service_Pss_peak']:
                if b[k]: rr[k]=a[k]/b[k]
            for r in ['read','write']:
                for q in ['p95','p99','p999']:
                    av,bv=(x['roles'][r][-1][q] for x in (a,b))
                    if av is not None and bv: rr[r+'_e2e_'+q]=av/bv
            ratios.append(rr)
        med={}
        if all(r['matched'] for r in ratios):
            for k in (set.intersection(*(set(r) for r in ratios))-{'matched','rep'}):
                med[k]=median(r[k] for r in ratios)
        paired.append(dict(rate=rate,comparator=comparator,pairs=ratios,five_pair_medians=med))
summary=dict(mode=plan['mode'],planned=len(rows),recorded=sum(x['status']=='recorded' for x in rows),rows=rows,paired=paired)
(root/'audit.json').write_text(json.dumps(summary,separators=(',',':'))+'\n')
print('AUDIT',plan['mode'],summary['recorded'],'/',len(rows))
for a in paired: print('PAIR',a['rate'],a['comparator'],sum(x['matched'] for x in a['pairs']),json.dumps(a['five_pair_medians'],sort_keys=True))
