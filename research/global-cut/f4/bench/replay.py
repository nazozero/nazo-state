"""Verify supplied receipts, reproduce complete CSV tables, or collect independently re-run host output."""
from pathlib import Path
import argparse,csv,hashlib,json,shutil,subprocess,sys,zipfile
root=Path(__file__).resolve().parent
cli=argparse.ArgumentParser()
cli.add_argument('destination',type=Path)
cli.add_argument('--hosts',type=Path,help='directory with 0js, 78t and bad run/ outputs instead of rounds.zip')
opts=cli.parse_args()
out=opts.destination.resolve()
out.mkdir(parents=True,exist_ok=False)
hosts=['0js','78t','bad']
phases=['memory','local','f4local','archive','parallel','parallel_extra','production']
counts=dict(memory=192,local=192,f4local=90,archive=250,parallel=54,parallel_extra=54,production=64)
ids=json.loads((root/'identities/build.json').read_text())
if opts.hosts:
    for host in hosts:
        for n in phases+['portable']:
            p=(out if n in ('memory','local') else out/'final')/host/(n+'.jsonl')
            p.parent.mkdir(parents=True,exist_ok=True)
            shutil.copyfile(opts.hosts/host/p.name,p)
else:
    with zipfile.ZipFile(root/'rounds.zip') as z:
        assert z.testzip() is None
        z.extractall(out)
shutil.copyfile(root/'stats/reduce.py',out/'reduce.py')
shutil.copyfile(root/'stats/memory_reduce.py',out/'memory_reduce.py')
count=0;restore_points=0
for h in hosts:
    for n in phases:
        src=(out if n in ('memory','local') else out/'final')/h/(n+'.jsonl')
        rows=[json.loads(l) for l in src.read_text().splitlines()]
        assert len(rows)==counts[n],(h,n,len(rows))
        seen=set()
        for r in rows:
            key=(r.get('case',(r.get('writers'),r.get('size'),r.get('keys'),r.get('work'))),r['seed'],r['timed'],r['arm'])
            assert r['host']==h and r['returncode']==0 and key not in seen
            seen.add(key)
            m=r['metrics']
            if n=='memory':
                assert m['verified_keys']==r['keys'] and m['ops']==(131072 if r['timed'] else 262144)
            else:
                if not opts.hosts:assert r['sha256']==ids[r['arm']]['binary']
                assert m['verified_live']==m['verified_live_reopen']==m['keys']
                assert m['operations']==m['read_ops']+m['write_ops']
                if r['arm'] in ['full','reuse','f3','f4parallel']:
                    assert m['physical_rotations']>0 and m['verified_archive_reopen']==m['keys']
        count+=len(rows)
    traces=[json.loads(l) for l in (out/'final'/h/'portable.jsonl').read_text().splitlines()]
    assert {r['mode'] for r in traces}=={'full','reuse'} and len(traces)==2
    for r in traces:
        assert r['source_dev']!=r['target_dev'] and len(r['points'])==5
        for i,x in enumerate(r['points']):
            assert x['point']==i and x['verified']==256 and x['verified_missing']==x['verified_resumed_write']==1
            assert x['source_read']==x['target_verified']
            restore_points+=1
assert count==2688 and restore_points==30
if not opts.hosts:
    negative=[json.loads(l) for l in (out/'ack-work.jsonl').read_text().splitlines()]
    assert len(negative)==10 and all(x['verified']=='256' and x['verify_code']==0 for x in negative)
    subprocess.run([sys.executable,str(root/'fixtures/trace_reduce.py')],cwd=out,check=True)
    diag=json.loads((out/'final/sync-diag.json').read_text())
    assert [r['archive_syncs'] for r in diag]==[40,37,37,37,37,40,29,29,29,29]
for n in phases:
    cmd=['memory_reduce.py'] if n=='memory' else ['reduce.py',n]
    subprocess.run([sys.executable,*cmd],cwd=out,check=True)
if not opts.hosts:
    pools={}
    def table(path):return list(csv.DictReader(path.open(newline='')))
    mem={(r['writers'],r['size'],r['keys'],r['work'],r['metric']):r for r in table(out/'memory-pairs.csv')}
    for phase in phases[1:]:
        d=out if phase=='local' else out/'final'
        pools[phase]={(r['case'],r['candidate'],r['reference'],r['metric']):r for r in table(d/(phase+'-ratios.csv')) if r['host']=='all'}
    for r in table(root/'paired.csv'):
        if r['phase']=='memory':
            t,b,k,w=r['case'].split('-')
            x=mem[t[:-1],b[:-1],k[:-4],w,r['metric']]
            assert r['paired_median']==x['ratio'] and r['higher']==x['nz_high'] and r['n']==x['n']
        else:
            x=pools[r['phase']][r['case'],r['candidate'],r['reference'],r['metric']]
            assert r['paired_median']==x['median'] and r['higher']==x['higher'] and r['n']==x['n']
print(f'Validated {count} scored processes, {restore_points} transported checkpoints and all paired tables.')
