from pathlib import Path
from collections import defaultdict
import hashlib,json,sys
here=Path(__file__).resolve().parent
for path in (here/'raw').glob('owner-*.json'):
    r=json.loads(path.read_bytes())['receipts']
    old=json.loads((here.parent/'j35/raw'/path.name.replace('owner-','reuse-')).read_bytes())['receipts']
    for k in ('rc','timed','built','build.rc','guard.rc','checked-same','checked-local','checked','done-observed','done-short'):
        assert r['../'+k]==0,k
    for k,h in [('same','0234aab5243fa112cf8b19355d7c490cd31093b4'),('local','4f854dd98960298c5331ad3975b8829a70e1fccd')]:
        assert r[k+'.tree']['lines'][0].split()[1:]==[h,'288b569737445fdf697870a2c7f6d49bfc8633cf','a11a71c3ba44b6b0da5b1b14b336c277360ac038']
        assert r[k+'-config.txt']['lines'][-1]=='same deps False'
    def links(rec,name):
        return {v:k for k,v in (line.split('  ',1) for line in rec[name]['lines'])}
    for f,h in links(r,'tools.txt').items():
        if (here/f).is_file():assert hashlib.sha256((here/f).read_bytes()).hexdigest()==h,f
    l=links(r,'links.txt')
    prev=links(old,'links35.txt')
    root=Path(sys.argv[1])/'original'/path.stem
    for p,panel in [('on','observed'),('off','short')]:
        fmt=p+'/bin/{}/embedded-native'
        assert l[fmt.format('self')]==l[fmt.format('anchor')]==l[fmt.format('parent')]==prev[fmt.format('local')]
        assert l[fmt.format('prior')]==prev[fmt.format('anchor')]
        assert len({l[fmt.format(k)] for k in ('anchor','prior','same','local')})==4
        rows=list(map(json.loads,(root/(panel+'.jsonl')).read_bytes().splitlines()))
        orders=defaultdict(list)
        assert len(rows)==240
        for i,x in enumerate(rows):
            assert x['complete'] and i==x['index'] and x['work']==x['n']*16*x['batches']
            orders[((x['op'],x['n'],x['size'],x['work']),x['r'])].append(x['arm'])
        assert len(orders)==48
        for (c,rnd),o in orders.items():
            assert set(o)=={'anchor','prior','self','local','same'} and o==orders[(c,rnd^1)][::-1]
    print(path.stem,'H33/H35 and control binaries, work and all 480 windows checked')
