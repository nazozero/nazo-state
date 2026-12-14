"""RESP2/3 RedisBloom distribution comparisons and Sync recovery."""
import argparse
from contextlib import closing
import json
from pathlib import Path
from tempfile import TemporaryDirectory
from matrix import reference
from streams import server
from wire import Connection
from probabilistic_cases import cases


def dump_crossload(a,b,ver,failures):
    matched=0
    for family,key in [('BF','b'),('CF','c')]:
        original=f'prob{ver}/{key}'
        for source,target,suffix in [(a,b,'from-reference'),(b,a,'from-native')]:
            iterator=0
            while True:
                reply=source.request(family+'.SCANDUMP',original,iterator)
                if reply[0]!='*':raise AssertionError(reply)
                cursor,data=reply[1]
                if cursor==[':','0']:break
                iterator=int(cursor[1])
                data=bytes.fromhex(data[1])
                actual=target.request(family+'.LOADCHUNK',original+suffix,iterator,data)
                if actual!=['+','OK']:failures.append([ver,[family+'.LOADCHUNK',suffix,iterator],['+','OK'],actual])
                else:matched+=1
            for item in (['item0','item29','item89','missing'] if family=='BF' else ['entry0','entry20','entry39','missing']):
                cmd=family+('.EXISTS' if family=='BF' else '.COUNT')
                expected=source.request(cmd,original,item)
                actual=target.request(cmd,original+suffix,item)
                if expected!=actual:failures.append([ver,[cmd,suffix,item],expected,actual])
                else:matched+=1
    return matched


def watched(port,ver):
    prefix=f'prob{ver}/watch/'
    rows=[]
    with closing(Connection(port,ver)) as observer,closing(Connection(port,ver)) as writer:
        for cmd in [('TDIGEST.CREATE',prefix+'d'),('TDIGEST.ADD',prefix+'d',1,2,3)]:rows.append(writer.request(*cmd))
        rows.append(observer.request('WATCH',prefix+'d'))
        rows.append(writer.request('TDIGEST.QUANTILE',prefix+'d',.5))
        rows += [observer.request('MULTI'),observer.request('PING'),observer.request('EXEC')]
        rows.append(writer.request('TDIGEST.ADD',prefix+'d',4))
        rows.append(observer.request('WATCH',prefix+'d'))
        rows.extend(writer.request(*cmd) for cmd in [('MULTI',), ('TDIGEST.QUANTILE', prefix+'d', .5), ('EXEC',)])
        rows += [observer.request('MULTI'),observer.request('PING'),observer.request('EXEC')]
        rows.append(writer.request('TDIGEST.ADD',prefix+'d',5))
        rows.append(observer.request('WATCH',prefix+'d'))
        rows.append(writer.request('TDIGEST.MERGE',prefix+'merged',1,prefix+'d'))
        rows += [observer.request('MULTI'),observer.request('PING'),observer.request('EXEC')]
        rows.append(writer.request('BF.ADD',prefix+'b','x'))
        rows.append(observer.request('WATCH',prefix+'b'))
        rows.append(writer.request('BF.ADD',prefix+'b','x'))
        rows += [observer.request('MULTI'),observer.request('PING'),observer.request('EXEC')]
    return rows


def main():
    ap=argparse.ArgumentParser(description=__doc__)
    for arg in ('redis-server','modules','nazo-server'):
        ap.add_argument('--'+arg,required=True,type=lambda p:Path(p).resolve())
    args=ap.parse_args()
    failures=[]
    with reference(args,'distribution') as rp,TemporaryDirectory() as tmp:
        directory=Path(tmp)
        with server(args.nazo_server,directory,'sync-group') as np:
            for ver in (2,3):
                matched=0
                with closing(Connection(rp,ver)) as a,closing(Connection(np,ver)) as b:
                    for cmd in cases(ver):
                        expected,actual=a.request(*cmd),b.request(*cmd)
                        if expected!=actual:failures.append([ver,cmd,expected,actual])
                        else:matched+=1
                    matched+=dump_crossload(a,b,ver,failures)
                    expected,actual=watched(rp,ver),watched(np,ver)
                    if expected!=actual:failures.append([ver,['WATCH and readonly compression'],expected,actual])
                    else:matched+=len(expected)
                print(json.dumps({'resp':ver,'matched':matched,'differences':sum(f[0]==ver for f in failures)}),flush=True)
        with server(args.nazo_server,directory,'sync-group') as np:
            for ver in (2,3):
                with closing(Connection(rp,ver)) as a,closing(Connection(np,ver)) as b:
                    for cmd in [('BF.MEXISTS','b','item3','item40','never'),('CF.COUNT','c','entry4'),('CMS.QUERY','dest','other','item3'),('TOPK.LIST','t','WITHCOUNT'),('TDIGEST.QUANTILE','d',.1,.5,.9),('TDIGEST.BYRANK','dm',0,1,2),('BF.MEXISTS','bfrom-reference','item0','item89')]:
                        args=[cmd[0],f'prob{ver}/'+cmd[1],*cmd[2:]]
                        expected_args=[args[0],args[1].removesuffix("from-reference"),*args[2:]]
                        expected,actual=a.request(*expected_args),b.request(*args)
                        if expected!=actual:failures.append(['reopen',args,expected,actual])
    print(json.dumps({'sync_reopen_checks':14,'differences':len(failures)}))
    for row in failures:print(json.dumps(row))
    raise SystemExit(bool(failures))

if __name__=='__main__':main()
