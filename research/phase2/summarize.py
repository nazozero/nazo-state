"""Retain absolute medians and every paired observation; never merge observer modes."""
import argparse, collections, csv, json, statistics
from pathlib import Path

def metrics(row):
    r=row['result']
    if 'operations' in r:
        n=r['operations'];wall=r['wall_ns'];cpu=r['cpu_ns'];mem=r['peak'];h=r['api']
        return {'ops_s':n*1e9/wall,'cpu_ns_op':cpu/n,'worker_cpu_ns_op':r['worker_cpu_ns']/n,
                'client_cpu_ns_op':r.get('client_cpu_ns',cpu-r['server_cpu_ns'])/n,
                'server_cpu_ns_op':r['server_cpu_ns']/n,'rss_kib':mem.get('rss_kib'),'pss_kib':mem.get('pss_kib'),
                **{p+'_ns':h.get(p) for p in ['p50','p95','p99','p999']},'samples':h['samples']}
    n=r['ops'];wall=r.get('wall_ns',r.get('elapsed_ns'));cpu=r['cpu_ns']
    return {'ops_s':n*1e9/wall,'cpu_ns_op':cpu/n, 'rss_kib':r['rss_kib'],'pss_kib':r['pss_kib'],
            **{p+'_ns':r.get(p+'_ns') if r['samples']>=(100000 if p=='p999' else 1) else None for p in ['p50','p95','p99','p999']},'samples':r['samples'],
            **{k:r[k] for k in ['barrier_ns','checkpoint_ns','checkpoint_max_ns','reopen_ns','drop_ns',
                                'wal_bytes','wal_peak_bytes','allocated_disk_bytes'] if k in r},
            **{k:r[k] if r.get('pass')=='alloc' else None for k in ['allocations','allocated_bytes'] if k in r}}

def main():
    p=argparse.ArgumentParser();p.add_argument('directory',type=Path);a=p.parse_args()
    rows=[json.loads(x) for x in (a.directory/'rounds.jsonl').read_text().splitlines()]
    good=[r for r in rows if r['exit']==0];groups=collections.defaultdict(list)
    for row in good: groups[(tuple(row['parameters']),row['phase'],row['arm'])].append(row)
    summary=[]
    for (cell,phase,arm),items in groups.items():
        values=[metrics(i) for i in items];entry={'cell':cell,'phase':phase,'arm':arm,'n':len(items),'metrics':{}}
        for name in values[0]:
            nums=[v[name] for v in values if v.get(name) is not None]
            entry['metrics'][name]=None if not nums else {'median':statistics.median(nums),'min':min(nums),'max':max(nums),'qualified_rows':len(nums)}
        summary.append(entry)
    (a.directory/'summary.json').write_text(json.dumps({'processes':len(rows),'failed':len(rows)-len(good),'cells':summary},indent=2)+'\n')
    panel=json.loads((a.directory/'plan.json').read_text())['panel'];pairs=[]
    refs=['kevy'] if panel in ['native','typed'] else ['redis','valkey'] if panel=='network' else ['memory','sync']
    target='nazo-wire' if panel=='network' else 'write' if panel=='reliability' else 'nazo'
    for (cell,phase,arm),items in groups.items():
        if arm!=target:continue
        for ref in refs:
            other={i['repeat']:i for i in groups.get((cell,phase,ref),[])}
            v=[]
            for item in items:
                if item['repeat'] not in other:continue
                left,right=metrics(item),metrics(other[item['repeat']])
                ratios={k:left[k]/right[k] for k in left if left[k] is not None and right.get(k) not in [None,0]}
                v.append({'repeat':item['repeat'],'ratios':ratios})
            sums={}
            for k in v[0]['ratios'] if v else []:
                x=[i['ratios'][k] for i in v if k in i['ratios']]
                sums[k]={'median':statistics.median(x),'min':min(x),'max':max(x),
                         'favorable':sum(t>1 if k=='ops_s' else t<1 for t in x),'n':len(x)}
            pairs.append({'cell':cell,'phase':phase,'candidate':target,'reference':ref,'summary':sums,'rounds':v})
    (a.directory/'pairs.json').write_text(json.dumps(pairs,indent=2)+'\n')
    print(json.dumps({'panel':panel,'processes':len(rows),'failures':len(rows)-len(good),
        'pairs':[{'cell':v['cell'],'phase':v['phase'],'ref':v['reference'],
        'throughput':v['summary'].get('ops_s'),'cpu':v['summary'].get('cpu_ns_op'),
        'p999':v['summary'].get('p999_ns')} for v in pairs if v['phase']=='rate']},separators=(',',':')))

if __name__=='__main__': main()
