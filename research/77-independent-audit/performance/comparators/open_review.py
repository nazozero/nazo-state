"""Validate one extracted U open-arrival artifact, rebuild role quantiles and matched zero-drop comparisons."""
from collections import Counter,defaultdict
from pathlib import Path
from statistics import median
import argparse
import gzip
import json
import math

def quantiles(hist):
    bins=hist['bins'];n=hist['count']
    assert sum(q for _,q in bins)==n and all(q>0 for _,q in bins)
    assert all(a[0]<b[0] for a,b in zip(bins,bins[1:]))
    result={}
    for label,percent in [('p95',.95),('p99',.99),('p999',.999)]:
        if label=='p999' and n<100000:
            assert hist[label] is None;continue
        if not n:continue
        rank=max(1,math.ceil(percent*n))
        seen=0
        for v,q in bins:
            seen+=q
            if seen>=rank:break
        assert v==hist[label],(label,v,hist[label])
        result[label]=v
    return result

def verify(root):
    plan=json.loads((root/'plan.json').read_text());rows=[];mode=plan['mode'];cases={}
    rates=[20000,60000,120000,240000] if mode=='memory' else [250,2000,8000]
    planned={(rep,rate,eng) for eng in ['nazo','redis','valkey'] for rate in rates for rep in range(5)}
    assert {(r['rep'],r['rate'],r['engine']) for r in plan['rows']}==planned and len(plan['rows'])==len(planned)
    assert plan['seconds']==6 and plan['active']==4 and plan['idle']==0
    assert plan['keys']==8192 and plan['payload_B']==64 and len(plan['resources'])==4
    for spec in plan['rows']:
        rep,rate,eng=(spec[k] for k in ['rep','rate','engine'])
        d=root/f'{rep:02d}-{rate}-{eng}';rec=d/'receipt.json';raw=d/'stdout.json.gz'
        row=dict(**spec,status='incomplete');rows.append(row)
        if not (rec.exists() and raw.exists()):continue
        p=json.loads(rec.read_text())
        expected_binary={'nazo':'nazo-state-server','redis':'redis-server','valkey':'valkey-server'}[eng]
        expected_elf,=[h for k,h in plan['source_sha256'].items() if Path(k).name==expected_binary]
        assert p['server_elf']==expected_elf and p['status']=='passed' and p['mode']==mode
        data=json.loads(gzip.decompress(raw.read_bytes()));n=data['completed']
        assert data['commands_per_job']==1 and data['errors']==0 and data['oracle_keys']==8192
        assert data['offered']==rate*6==n+data['dropped']==sum(data['role_offered'])
        assert data['before_cutoff']==sum(data['role_cutoff'])<=n
        roles=data['roles'];assert list(sorted(roles))==['read','write']
        result={};sample_counts={}
        for i,name in enumerate(['read','write']):
            hs=roles[name];rn=hs[0]['count'];sample_counts[name]=rn
            assert len(hs)==5 and all(h['count']==rn for h in hs)
            assert data['role_cutoff'][i]<=rn<=data['role_offered'][i]
            result[name]={stage:quantiles(h) for stage,h in zip(data['ordered_stages'],hs)}
        assert n==sum(sample_counts.values())
        for j,g in enumerate(data['latency_ns']):
            assert g['count']==n
            combined=Counter()
            for role in roles.values(): combined.update(dict(role[j]['bins']))
            assert combined==dict(g['bins'])
            quantiles(g)
        server_ns=data['server_ticks']*1e9/p['ticks_per_sec']
        assert data['producer_cpu_ns']<=data['client_cpu_ns']
        if eng!='nazo':
            cf=p['settings'];assert cf['appendonly']==('yes' if mode=='sync' else 'no')
            assert cf['io-threads']=='1' and cf['auto-aof-rewrite-percentage']=='0' and cf['maxmemory-policy']=='noeviction' and cf['save']==''
            if mode=='sync': assert cf['appendfsync']=='always'
        if mode=='sync':assert len(p['clean_reopen'])==64
        row.update(status='complete',offered=data['offered'],dropped=data['dropped'],completed=n,before_cutoff=data['before_cutoff'],
                   drained_after=n-data['before_cutoff'],role_samples=sample_counts,
                   p999_eligible={k:m>=100000 for k,m in sample_counts.items()},
                   server_ticks=data['server_ticks'],cpu_ns_tick=1e9/p['ticks_per_sec'],role_distributions=result,
                   cpu_tick_as_fraction=1/data['server_ticks'] if data['server_ticks'] else None)
        mem={}
        for who in ['service','client']:
            for key in ['Rss','Pss']:
                v=[s[who][key] for s in p['samples_kib'] if key in s[who]]
                if v:mem[who+'_'+key+'_sample_high']=max(v)
        metrics=dict(throughput=n*1e9/data['wall_ns'],total_cpu=(server_ns+data['client_cpu_ns'])/n,
                     server_cpu=server_ns/n,producer_cpu=data['producer_cpu_ns']/n,**mem)
        for r in result:
            for k,v in result[r]['due_to_reply'].items():metrics[r+'_due_'+k]=v
        cases[rep,rate,eng]=(row,metrics)
    comparisons=[]
    for rate in rates:
        for eng in ['redis','valkey']:
            paired=defaultdict(dict);matched=[]
            for rep in range(5):
                if (rep,rate,'nazo') not in cases or (rep,rate,eng) not in cases:continue
                (a,am),(b,bm)=cases[rep,rate,'nazo'],cases[rep,rate,eng]
                if a['dropped'] or b['dropped']:continue
                assert a['role_samples']==b['role_samples'] and a['completed']==b['completed']
                matched.append(rep)
                for met in am.keys() & bm.keys():
                    if bm[met]>0:paired[met][rep]=am[met]/bm[met]
            comparisons.append(dict(rate=rate,reference=eng,matched=matched,
                      medians={m:median(v.values()) for m,v in paired.items() if len(v)==5},
                      all_ratios=dict(paired)))
    return dict(mode=mode,mode_root=str(root),rows=rows,comparisons=comparisons)

if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('artifact_run',type=Path)
    print(json.dumps(verify(p.parse_args().artifact_run),indent=2))
