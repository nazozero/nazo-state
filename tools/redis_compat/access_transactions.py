"""Per-command volatile access semantics inside EXEC, including private keys."""
import argparse
from contextlib import closing
import json
from pathlib import Path
from tempfile import TemporaryDirectory
from matrix import reference
from streams import server
from wire import Connection


def exercise(port,version):
    with closing(Connection(port,version)) as c:
        answers=[]
        def ask(*args):
            reply=c.request(*args);answers.append((args,reply));return reply
        ask('CONFIG','SET','maxmemory-policy','allkeys-lfu','lfu-log-factor',0,'lfu-decay-time',0)
        ask('SET','frequency','1');ask('OBJECT','FREQ','frequency')
        ask('OBJECT','FREQ','frequency')
        ask('MULTI');ask('GET','frequency');ask('GET','frequency');ask('OBJECT','FREQ','frequency');ask('EXEC')
        for commands in [
            [('SET','fresh','1'), ('GET','fresh'), ('GET','fresh')],
            [('DEL','fresh'), ('SET','fresh','2'), ('GET','fresh')],
            [('SET','fresh','3'), ('SET','fresh','4')],
            [('TTL','fresh'), ('PTTL','fresh')],
            [('MSET','fresh','5'), ('MSET','fresh','6')],
            [('PEXPIRE','fresh',100000)], [('GETEX','fresh','PERSIST')],
            [('LPUSH','list','a'), ('LPUSH','list','b'), ('LLEN','list')],
        ]:
            key = commands[-1][1]
            ask('MULTI')
            for cmd in commands:
                ask(*cmd)
            ask('OBJECT','FREQ',key)
            ask('EXEC')
            ask('OBJECT','FREQ',key)
        ask('CLIENT','NO-TOUCH','ON')
        ask('GET','fresh');ask('OBJECT','FREQ','fresh')
        ask('CLIENT','NO-TOUCH','OFF')
        ask('MULTI');ask('SET','new-exec','1');ask('GET','new-exec');ask('GET','new-exec');ask('OBJECT','FREQ','new-exec');ask('MEMORY','PURGE');ask('EXEC')
        return answers


def main():
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('--redis-server',required=True);p.add_argument('--nazo-server');p.add_argument('--output',type=Path,required=True);a=p.parse_args()
    rows=[];checks=differences=0
    for version in (2,3):
        with reference(a,'bare') as port:expected=exercise(port,version)
        if not a.nazo_server:rows.append(dict(version=version,reference=expected));continue
        for mode in (None,'write-group','sync-group'):
            with TemporaryDirectory() as directory:
                with server(a.nazo_server,Path(directory),mode) as port:actual=exercise(port,version)
            for index,(x,y) in enumerate(zip(expected,actual)):
                checks+=1
                if x!=y:
                    differences+=1;print(json.dumps(dict(version=version,mode=mode,index=index,reference=x,candidate=y)),flush=True)
            rows.append(dict(version=version,mode=mode or 'memory',reference=expected,candidate=actual))
    a.output.write_text(json.dumps(dict(checks=checks,differences=differences,rows=rows),separators=(',',':'))+'\n');print(json.dumps(dict(checks=checks,differences=differences)));raise SystemExit(bool(differences))
if __name__=='__main__':main()
