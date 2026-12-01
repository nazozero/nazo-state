"""Summarize fixed-probe controls without equating unequal competing work."""
import argparse,csv,json,statistics,zipfile
from pathlib import Path
p=argparse.ArgumentParser();p.add_argument('archive',type=Path);p.add_argument('out',type=Path);args=p.parse_args()
with zipfile.ZipFile(args.archive) as z:
    assert z.testzip() is None
    plan=json.loads(z.read('run/plan.json')); rows=[]
    for rep,case,arm in plan['rows']:
        fn=f'run/{rep}-{case}-{arm}.json'
        if fn not in z.namelist():
            rows.append(dict(rep=rep,case=case,arm=arm,status='failed or missing'));continue
        d=json.loads(z.read(fn));n=d['completed']
        assert d['offered']==102000==n+d['dropped'] and not d['errors']
        r=dict(rep=rep,case=case,arm=arm,status='recorded',offered=d['offered'],completed=n,dropped=d['dropped'],cutoff=d['before_cutoff'],server_ticks=d['server_ticks'],probe_cpu_ns=d['probe_cpu_ns'],service_rss_kib=d['final_kib']['Rss'],service_pss_kib=d['final_kib']['Pss'],aggressor_commands=d.get('aggressor',{}).get('commands'),aggressor_cpu_ns=d.get('aggressor',{}).get('cpu_ns'))
        for segment in ['generator_ns','tcp_ns','e2e_ns']:
            h=d[segment];assert h['count']==n and (h['p999'] is None)==(n<100000)
            for q in ['p95','p99','p999','max']:r[segment+'_'+q]=h[q]
        rows.append(r)
summary=[]
for case in sorted(set(r['case'] for r in rows)):
    for arm in ['candidate','redis','valkey']:
        group=[r for r in rows if r['case']==case and r['arm']==arm and r['status']=='recorded']
        desc=dict(case=case,arm=arm,n=len(group))
        for k in ['dropped','cutoff','e2e_ns_p95','e2e_ns_p99','e2e_ns_p999','tcp_ns_p99','aggressor_commands']:
            vals=[r[k] for r in group if r[k] is not None]
            desc[k]=statistics.median(vals) if len(vals)==5 else None
        summary.append(desc)
args.out.write_text(json.dumps(dict(plan=plan,rows=rows,medians=summary),indent=2)+'\n')
print([(r['case'],r['arm'],r['n'],r['e2e_ns_p99'],r['dropped']) for r in summary])
