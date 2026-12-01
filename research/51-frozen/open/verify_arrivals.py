"""Read original HDR buckets, check counts/quantiles, independently reconstruct completion and CPU."""
import argparse,collections,gzip,hashlib,json,math,statistics,zipfile
from pathlib import Path
p=argparse.ArgumentParser(description=__doc__);p.add_argument('archive',type=Path);p.add_argument('output',type=Path);a=p.parse_args()
records=[]
with zipfile.ZipFile(a.archive) as z:
    assert z.testzip() is None
    plan=json.loads(z.read('run/plan.json')); audit=json.loads(z.read('run/audit.json')); refs=json.loads(z.read('reference-build.json'))
    for arm in ['redis','valkey']: assert refs['servers'][arm]['commit'] in ('d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef','215f2e33da9dfb2e0783cdd3a7acd29f8f6e9dd2')
    for row,summary in zip(plan['rows'],audit['rows'],strict=True):
        rep,arm,rate=(row[k] for k in ['rep','engine','rate'])
        prefix=f'run/{rep:02d}-{rate}-{arm}/'
        assert all(row[k]==summary[k] for k in row)
        if summary['status']!='recorded':
            records.append(dict(**row,status=summary['status']));continue
        raw=json.loads(gzip.decompress(z.read(prefix+'stdout.json.gz')));r=json.loads(z.read(prefix+'receipt.json'))
        if arm!='nazo': assert r['server_elf']==refs['servers'][arm]['binary_sha256']
        else: assert r['server_elf'] in plan['source_sha256'].values()
        if plan['mode']=='sync': assert len(r['clean_reopen'])==64
        assert raw['oracle_keys']==8192 and raw['errors']==0 and raw['commands_per_job']==1
        assert raw['offered']==rate*plan['seconds']==sum(raw['role_offered'])==raw['completed']+raw['dropped']
        assert raw['before_cutoff']==sum(raw['role_cutoff'])
        vals={}
        for i,stage in enumerate(raw['ordered_stages']):
            union=collections.Counter()
            for role in ['read','write','all']:
                h=raw['latency_ns'][i] if role=='all' else raw['roles'][role][i]
                bins=h['bins'];assert sum(c for b,c in bins)==h['count']
                if role=='all': assert sorted(union.items())==[tuple(x) for x in bins]
                else: union.update(dict(bins))
                vals[f'{role}_{stage}_n']=h['count']
                for label,q in [('p95',.95),('p99',.99),('p999',.999)]:
                    if q==.999 and h['count']<100000:
                        assert h[label] is None
                        vals[f'{role}_{stage}_{label}']=None;continue
                    threshold=math.ceil(h['count']*q); acc=0
                    for b,c in bins:
                        acc+=c
                        if acc>=threshold:break
                    assert b==h[label],(arm,rate,stage,role,label,b,h[label],h['count'])
                    vals[f'{role}_{stage}_{label}']=b
        n=raw['completed'];scpu=raw['server_ticks']*1e9/r['ticks_per_sec']; cpu=(scpu+raw['client_cpu_ns'])/n
        assert abs(summary['total_cpu']-cpu)<1e-6
        assert 0<=raw['producer_cpu_ns']<=raw['client_cpu_ns']
        records.append(dict(**row,status='recorded',completed=n,offered=raw['offered'],dropped=raw['dropped'],cutoff=raw['before_cutoff'],server_cpu=scpu/n,client_cpu=raw['client_cpu_ns']/n,total_cpu=cpu,generator_cpu=raw['producer_cpu_ns']/n,server_elf=r['server_elf'],**vals))
out=dict(mode=plan['mode'],archive_sha256=hashlib.sha256(a.archive.read_bytes()).hexdigest(),records=records)
a.output.write_text(json.dumps(out,separators=(',',':'))+'\n')
print(plan['mode'],len(records),sum(r['status']=='recorded' for r in records))
