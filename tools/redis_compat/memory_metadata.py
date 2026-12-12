"""Global logical-key counts and read-only key memory introspection across Lua/EXEC."""
import argparse
from contextlib import closing
import json
from pathlib import Path
from tempfile import TemporaryDirectory
from matrix import reference
from streams import server
from wire import Connection


def field(reply,name):
    values=reply[1]
    pairs=values if reply[0]=='%' else zip(values[::2],values[1::2])
    return dict((bytes.fromhex(k[1]).decode(),v) for k,v in pairs)[name]


def exercise(port,version):
    rows=[]
    with closing(Connection(port,version)) as c:
        def count(label):
            reply=c.request('MEMORY','STATS');rows.append((label,field(reply,'keys.count')))
        count('initial')
        c.request('FUNCTION','LOAD',"#!lua name=metadata_count\nredis.register_function('count_function',function() return 1 end)")
        count('function metadata excluded')
        c.request('SET','memory-key','v');c.request('SELECT',1);c.request('SET','other-db','v')
        count('global from db1');c.request('SELECT',0);count('global from db0')
        script="redis.call('SET','lua-private','v');local m=redis.call('MEMORY','STATS');for i=1,#m,2 do if m[i]=='keys.count' then return m[i+1] end end;return m['keys.count']"
        rows.append(('Lua merged count',c.request('EVAL',script,0)))
        c.request('MULTI');c.request('SET','exec-private','v');c.request('MEMORY','STATS');c.request('DEL','memory-key');c.request('MEMORY','STATS');r=c.request('EXEC')
        rows.append(('EXEC before delete',field(r[1][1],'keys.count')));rows.append(('EXEC after delete',field(r[1][3],'keys.count')))
        for key,value in [('short',b'x'),('medium',b'x'*1000),('key:'+'x'*100,b'x'*10000)]:
            c.request('SET',key,value)
            ordinary=c.request('MEMORY','USAGE',key)
            lua=c.request('EVAL',"return redis.call('MEMORY','USAGE',KEYS[1])",1,key)
            c.request('MULTI');c.request('MEMORY','USAGE',key);transaction=c.request('EXEC')[1][0]
            assert ordinary==lua==transaction,(key,ordinary,lua,transaction)
            assert ordinary[0]==':' and int(ordinary[1])>=len(value)
            rows.append(('unchanged allocation consistent',len(key),len(value),True))
    return rows


def main():
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('--redis-server',required=True);p.add_argument('--nazo-server');p.add_argument('--output',type=Path,required=True);a=p.parse_args();rows=[];checks=differences=0
    for version in (2,3):
        with reference(a,'bare') as port:expected=exercise(port,version)
        if not a.nazo_server:rows.append(dict(version=version,reference=expected));continue
        for mode in (None,'write-group','sync-group'):
            with TemporaryDirectory() as directory:
                with server(a.nazo_server,Path(directory),mode) as port:actual=exercise(port,version)
            for index,(left,right) in enumerate(zip(expected,actual)):
                checks+=1
                if left!=right:differences+=1;print(json.dumps(dict(version=version,mode=mode,index=index,reference=left,candidate=right)),flush=True)
            rows.append(dict(version=version,mode=mode or 'memory',reference=expected,candidate=actual))
    a.output.write_text(json.dumps(dict(checks=checks,differences=differences,rows=rows),separators=(',',':'))+'\n');print(json.dumps(dict(checks=checks,differences=differences)));raise SystemExit(bool(differences))
if __name__=='__main__':main()
