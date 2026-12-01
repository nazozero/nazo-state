"""Recheck U concentrated-expiry and fixed-duration large-response role populations."""
import argparse
import json
from pathlib import Path
from statistics import median

def review(root):
    plan=json.loads((root/'plan.json').read_text());family=plan['family']
    cells=['expiry_none','expiry'] if family=='expiry' else ['idle','large']
    assert plan['seconds']==51 and plan['rate']==2000 and plan['expected_offered']==102000
    assert len(plan['rows'])==30 and {tuple(row) for row in plan['rows']}=={
        (r,c,e) for r in range(5) for c in cells for e in ('candidate','redis','valkey')}
    blocks=[];rows={}
    for rep,c,arm in plan['rows']:
        row={'rep':rep,'case':c,'arm':arm,'status':'missing'};blocks.append(row)
        stem=root/f'{rep}-{c}-{arm}'
        if stem.with_suffix('.failed').exists():row['status']='failed';continue
        if not stem.with_suffix('.json').exists():continue
        d=json.loads(stem.with_suffix('.json').read_bytes())
        assert d['rep']==rep and d['arm']==arm and d['seconds']==51 and d['case']==c
        n=d['completed'];assert d['errors']==0 and n+d['dropped']==d['offered']==102000 and d['before_cutoff']<=n
        for kind in ['generator_ns','tcp_ns','e2e_ns']:
            delta=d[kind];assert delta['count']==n and (delta.get('p999') is not None)==(n>=100000)
            worst_idx={'generator_ns':(1,0),'tcp_ns':(2,1),'e2e_ns':(2,0)}[kind]
            for x in d['worst']:
                assert 0<=x[worst_idx[0]]-x[worst_idx[1]]<=delta['max']
        assert max(done-due for due,sent,done in d['worst'])==d['e2e_ns']['max']
        ag=d.get('aggressor',{})
        if c=='large':assert ag['commands']>0 and ag['cpu_ns']>0
        else:assert not ag
        row.update(status='complete',offered=102000,completed=n,cutoff=d['before_cutoff'],rejected=d['dropped'],
                   p999_eligible=n>=100000,large_commands=ag.get('commands',0),
                   total_verified_bytes_of_large_replies=524288*ag.get('commands',0),
                   p95=d['e2e_ns']['p95'],p99=d['e2e_ns']['p99'],p999=d['e2e_ns'].get('p999'),
                   srv_ticks=d['server_ticks'],probe_cpu_ns=d['probe_cpu_ns'],competitor_client_cpu_ns=ag.get('cpu_ns',0))
        rows[rep,c,arm]=row
    paired=[]
    for c in cells:
        for comparator in ['redis','valkey']:
            matches=[];ratios={}
            for rep in range(5):
                a,b=rows.get((rep,c,'candidate')),rows.get((rep,c,comparator))
                if (a is None or b is None or a['rejected'] or b['rejected'] or
                    a['large_commands']!=b['large_commands']):continue
                matches.append(rep)
                for m in ['p95','p99','p999','srv_ticks','probe_cpu_ns']:
                    if a[m] is not None and b[m]:
                        ratios.setdefault(m,{})[rep]=a[m]/b[m]
            paired.append(dict(case=c,ref=comparator,matched=matches,all_ratios=ratios,
                               medians={m:median(v.values()) for m,v in ratios.items() if len(v)==5}))
    return dict(family=family,rows=blocks,pairs=paired)

if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('extracted_run',type=Path)
    print(json.dumps(review(p.parse_args().extracted_run),indent=2))
