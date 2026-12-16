"""Exercise deque growth, wrapping, trimming, sorting and transaction publication."""
import argparse
from contextlib import closing
import hashlib
import json
from pathlib import Path
import random
from tempfile import TemporaryDirectory
from matrix import reference
from streams import server
from wire import Connection


def exercise(port,protocol):
    rows=[]
    with closing(Connection(port,protocol))as c:
        def q(*command):
            reply=c.request(*command);rows.append((command[0],reply));return reply
        q('DEL','deque','other','sorted')
        values=[bytes([n%251])*((n*17)%103) for n in range(256)]
        q('RPUSH','deque',*values)
        for i in range(180):
            q('LPUSH','deque',bytes([i%251])*(i%83),b'',str(i))
            q('RPOP','deque',3)
        q('LRANGE','deque',0,-1)
        for command in [('LINDEX','deque',-1),('LINDEX','deque',0),('LRANGE','deque',-7,-1),('LTRIM','deque',-23,-1),('LPUSHX','deque','x','y'),('RPUSHX','deque','z'),('LINSERT','deque','BEFORE','x','new'),('LINSERT','deque','AFTER','x','tail'),('LSET','deque',-1,'end'),('LREM','deque',-1,'x'),('LPOS','deque','y','COUNT',0),('LPOS','deque','missing'),('LMOVE','deque','other','LEFT','RIGHT'),('LMOVE','other','deque','RIGHT','LEFT'),('SORT','deque','ALPHA'),('SORT','deque','ALPHA','STORE','sorted'),('LRANGE','sorted',0,-1),('PEXPIREAT','deque',1900000000000),('LPUSH','deque','ttl-preserved'),('PEXPIRETIME','deque'),('PERSIST','deque')]:q(*command)
        rng=random.Random(158)
        palette=[b'',b'1',b'2',b'x\x00y',b'42',b'x'*127]
        for i in range(180):
            verb=rng.choice(['LPUSH','RPUSH','LPOP','RPOP','LTRIM','LSET','LREM','LRANGE'])
            if verb in ['LPUSH','RPUSH']:q(verb,'deque',rng.choice(palette),rng.choice(palette))
            elif verb in ['LPOP','RPOP']:q(verb,'deque',rng.randrange(4))
            elif verb=='LTRIM':q(verb,'deque',-rng.randrange(1,31),-1)
            elif verb=='LSET':q(verb,'deque',rng.randrange(-8,8),rng.choice(palette))
            elif verb=='LREM':q(verb,'deque',rng.choice([-2,-1,0,1,2]),rng.choice(palette))
            else:q(verb,'deque',rng.randrange(-20,0),rng.randrange(-1,20))
        q('DEL','deque');q('RPUSH','deque','1','2','3')
        with closing(Connection(port,protocol))as watch:
            for mutator in [('LTRIM','deque',0,-1),('LREM','deque',0,'absent'),('LSET','deque',0,'1'),('LPUSHX','absent-list','x')]:
                assert watch.request('WATCH','deque')==['+','OK']
                q(*mutator)
                watch.request('MULTI');watch.request('PING')
                rows.append(('WATCH '+mutator[0],watch.request('EXEC')))
        q('MULTI');q('LPUSH','deque','4','5');q('RPOP','deque');q('LRANGE','deque',0,-1);q('EXEC')
        q('MULTI')
        for i in range(1, 101):
            q('LPUSH', 'deque', i)
            q('RPOP', 'deque')
        q('LRANGE', 'deque', 0, -1)
        q('EXEC')
        dumped=c.request('DUMP','deque');assert dumped[0]=='$'
        q('RESTORE','other',0,bytes.fromhex(dumped[1]),'REPLACE');q('LRANGE','other',0,-1)
        state=[c.request('LRANGE',key,0,-1)for key in ['deque','other','sorted']]
    return rows,state


def main():
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('--redis-server',required=True);p.add_argument('--nazo-server',required=True);p.add_argument('--output',type=Path);args=p.parse_args()
    checked=differences=0;receipts=[]
    for protocol in [2,3]:
        with reference(args,'bare')as port:expected,reference_state=exercise(port,protocol)
        for mode in [None,'write-group','sync-group']:
            with TemporaryDirectory()as tmp:
                with server(args.nazo_server,Path(tmp),mode)as port:actual,state=exercise(port,protocol)
                if mode:
                    with server(args.nazo_server,Path(tmp),mode)as port, closing(Connection(port,protocol))as c:
                        reopened=[c.request('LRANGE',key,0,-1)for key in ['deque','other','sorted']]
                        checked+=1;differences+=state!=reopened
                        if state!=reopened:print(json.dumps(dict(protocol=protocol,mode=mode,reopen_expected=state,reopen_actual=reopened)))
            assert len(expected)==len(actual)
            for i,(a,b)in enumerate(zip(expected,actual)):
                checked+=1
                if a!=b:
                    differences+=1;print(json.dumps(dict(protocol=protocol,mode=mode,index=i,reference=a,candidate=b)),flush=True)
            receipts.append(dict(protocol=protocol,mode=mode or'memory',checks=len(actual),reference_sha256=hashlib.sha256(json.dumps(expected).encode()).hexdigest(),candidate_sha256=hashlib.sha256(json.dumps(actual).encode()).hexdigest()))
    summary=dict(checks=checked,differences=differences,receipts=receipts)
    if args.output:args.output.write_text(json.dumps(summary,indent=2)+'\n')
    print(json.dumps(dict(checks=checked,differences=differences)));raise SystemExit(bool(differences))
if __name__=='__main__':main()
