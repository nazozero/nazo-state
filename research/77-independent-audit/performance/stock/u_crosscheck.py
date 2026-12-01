"""Compare a published U stock-paired CSV with V's matching-repeat reconstruction."""
import argparse
import csv
import json
import math
import statistics
from pathlib import Path


def verify(own, published):
    dims='suite work workers pass_name keys payload shards pipeline io_threads durability seconds warmup rate numerator denominator'.split()
    names={'cpu':'cpu_ns_per_op','rss':'rss_kib','pss':'pss_kib','cutoff_fraction':'deadline_fraction'}
    def canonical(r):
        entry=[]
        for i,v in enumerate(r):
            if dims[i] in ('seconds','warmup','rate'):
                v=format(float(v),'g')
            entry.append(v)
        return tuple(entry)
    def cell(r,metric):
        return canonical(tuple(r[k] for k in dims))+(metric,)
    expected={}
    for row in csv.DictReader(own.open()):
        m=row['metric']
        if m.startswith(('rss_at_', 'pss_at_')):
            continue
        if m.startswith(('all_p','read_p','write_p')):
            m=m.removeprefix('all_')+'_ns'
        k=cell(row,names.get(m,m))
        expected.setdefault(k,{})[int(row['rep'])]=float(row['ratio'])
    values=0;complete=0;review_flags=0;discrepancies=[];seen=set()
    for row in csv.DictReader(published.open()):
        k=cell(row,row['metric'])
        if k in seen:
            discrepancies.append([k,'duplicate published group'])
        seen.add(k)
        observed={rep:float(row['rep'+str(rep)]) for rep in range(5) if row.get('rep'+str(rep))}
        pairs=expected.get(k,{})
        if observed.keys()!=pairs.keys() or any(not math.isclose(value,pairs.get(rep,0),rel_tol=1e-8,abs_tol=1e-9) for rep,value in observed.items()):
            discrepancies.append([k,'individual paired ratios',pairs,observed]);continue
        values+=len(observed)
        if int(row['paired_count'])!=len(pairs):
            discrepancies.append([k,'pair count',len(pairs),row['paired_count']])
        if len(pairs)==5:
            m=statistics.median(pairs.values());complete+=1
            if not math.isclose(m,float(row['median']),rel_tol=1e-8,abs_tol=1e-9):
                discrepancies.append([k,'median',m,row['median']])
            metric=row['metric']
            review=(m<.95 if metric=='throughput' else m>1.05 if metric in ('cpu_ns_per_op','rss_kib','pss_kib')
                    else m>1.10 if metric.endswith('_ns') and metric!='drain_ns' else None)
            if (row.get('review') or '')!=('' if review is None else str(review)):
                discrepancies.append([k,'median review decision',review,row.get('review')])
            if review is not None:review_flags+=1
        elif row.get('median'):
            discrepancies.append([k,'median of incomplete group',row['median']])
    for k in expected.keys()-seen:
        discrepancies.append([k,'V group missing in U export'])
    return dict(individual_ratios_compared=values,full_medians_compared=complete,
                review_flags_compared=review_flags,groups_seen=len(seen),discrepancies=discrepancies)

if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('v_pairs',type=Path)
    p.add_argument('u_pairs',type=Path)
    a=p.parse_args()
    print(json.dumps(verify(a.v_pairs,a.u_pairs),indent=2))
