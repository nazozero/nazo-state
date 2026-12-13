"""Validate H35 arms and the complete public workloads in the retained data."""
from pathlib import Path
import hashlib,json,sys
here=Path(__file__).resolve().parent
dest=Path(sys.argv[1])
for path in sorted((here/'raw').glob('reuse-*.json')):
    tag=path.stem
    rec=json.loads(path.read_bytes())['receipts']
    origin=dest/'original'/tag
    for k in ('passed','timed','verify.rc','release.rc','done-short','done-observed','done-service','rc','checked-local','checked-reuse'):
        assert rec['../'+k]==0, k
    links={s:h for h,s in (v.split('  ',1) for v in rec['links35.txt']['lines'])}
    for fn,h in links.items():
        if '/' not in fn and (here/fn).is_file():
            assert hashlib.sha256((here/fn).read_bytes()).hexdigest()==h, fn
    for name in ('bench/tcp/bin/{}','on/bin/{}/embedded-native','off/bin/{}/embedded-native'):
        assert links[name.format('anchor')]==links[name.format('self')]!=links[name.format('local')]
    old=json.loads((here.parent/'j33'/'raw'/path.name.replace('reuse-', 'roll-')).read_bytes())['receipts']
    old_links={s:h for h,s in (v.split('  ',1) for v in old['links.txt']['lines'])}
    for arm,source in [('base','base'),('pr','anchor'),('anchor','local')]:
        for suffix in ('tcp/bin/{}','bin/{}/embedded-native'):
            prefix='bench/' if suffix.startswith('tcp') else 'off/'
            assert links[prefix+suffix.format(arm)]==old_links[suffix.format(source)]
    for k,h in [('reuse','0234aab5243fa112cf8b19355d7c490cd31093b4'),('checked-reuse','bb70494984e6cc426186efeeb2ee512b6a2a35db'),('local','ad08cee719f5b43a877e66db6b7111cb8e0f1fe5')]:
        assert rec[k+'.tree']['lines'][0].split()[1:]==[h,'288b569737445fdf697870a2c7f6d49bfc8633cf','a11a71c3ba44b6b0da5b1b14b336c277360ac038']
    def read(name,n):
        rows=list(map(json.loads,(origin/(name+'.jsonl')).read_bytes().splitlines()))
        assert len(rows)==n, name
        return rows
    for v in read('capacity',2):
        assert v['oom_rejected'] and v['transitions']==34 and v['initial'][:2]==v['final'][:2]==[0,0]
    for v in read('wire',2):
        assert v['watch_aborted'] and v['final_keys']==v['final_payload']==0
    read('proof',8)
    for panel,n in (('observed',162),('short',270),('service',294)):
        arms={'local','anchor','self'}
        if panel!='observed':
            arms.update(('base','pr'))
        rows=read(panel,n)
        assert set(r['arm'] for r in rows)==arms
        for i,r in enumerate(rows):
            if panel!='service':
                assert r['complete'] and i==r['index']
                assert r['work']==r['n']*16*r['batches']
            else:
                assert r['work']>0 and r['work']%(r['n']*r['p'])==0
    if tag=='reuse-iqu':
        assert rec['../profiled']==0
        for s in read('samples',9):
            assert s['owners']['nazo_state::byte_memory']>0 and s['work']>0
        for x,y in zip(read('count-local',5),read('count-reuse',5),strict=True):
            n=x['completed']
            assert (n,x['delta'],x['size'])==(y['completed'],y['delta'],y['size'])
            assert n==1024 and x['calls']['edit']==y['calls']['edit']==n
            if not x['delta'] or x['size']>80:
                assert x['calls']==y['calls']
                continue
            for k in ('find','short_find','capture','physical','state','tracked'):
                assert x['calls'][k]==n*(1+(k=='state')) and not y['calls'][k]
            for k in ('touch','resize','finish'):
                assert x['calls'][k]==y['calls'][k]==n
    print(tag,'identities, controls, workload and results verified')
