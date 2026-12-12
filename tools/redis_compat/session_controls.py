"""Connection controls execute in order inside MULTI, including protocol and ACL changes."""
import argparse
from contextlib import closing
import json
from pathlib import Path
from tempfile import TemporaryDirectory
from matrix import reference
from streams import server
from wire import Connection


def normalize(reply):
    tag,value=reply
    if tag=='%' and isinstance(value,list):
        pairs=value
    elif tag=='*' and isinstance(value,list) and value and value[0]==['$',b'server'.hex()]:
        pairs=list(zip(value[::2],value[1::2]))
    else:pairs=None
    if pairs and any(key==['$',b'proto'.hex()] for key,_ in pairs):
        # Server identity, optional modules and connection IDs describe each implementation.
        keep={b'proto'.hex(),b'mode'.hex(),b'role'.hex()}
        pairs=sorted([(key,normalize(v)) for key,v in pairs if key[1] in keep],key=repr)
        return [tag,pairs if tag=='%' else [item for pair in pairs for item in pair]]
    if tag in ('*','~','>') and isinstance(value,list):return [tag,[normalize(v) for v in value]]
    if tag in ('%','|'):return [tag,[[normalize(k),normalize(v)] for k,v in value]]
    return reply


def exercise(port,version):
    answers=[]
    with closing(Connection(port,version)) as c:
        def ask(*args):
            response=c.request(*args);answers.append((args,normalize(response)));return response
        def tx(*commands):
            ask('MULTI')
            for command in commands:ask(*command)
            return ask('EXEC')
        tx(('AUTH','bad'),('ACL','WHOAMI'))
        tx(('HELLO',3,'SETNAME','protocol-three'),('GET','absent'),('CLIENT','GETNAME'),
           ('HELLO',2),('GET','absent'),('CLIENT','GETNAME'))
        ask('GET','absent')
        tx(('CLIENT','SETNAME','queued-name'),('CLIENT','GETNAME'),('CLIENT','SETNAME',''),('CLIENT','GETNAME'))
        tx(('ASKING',),('READONLY',),('READWRITE',),('CLUSTER','INFO'),('REPLCONF','listening-port',0))
        for command in [('CLIENT','SETNAME'),('CLIENT','ID','extra'),('ACL','WHOAMI','extra'),('CLUSTER','MYID','extra'),('CLIENT','NO-SUCH-COMMAND')]:
            tx(command)
        ask('CONFIG','SET','maxmemory-policy','allkeys-lfu','lfu-log-factor',0,'lfu-decay-time',0)
        ask('SET','frequency','1')
        tx(('CLIENT','NO-TOUCH','ON'),('GET','frequency'),('OBJECT','FREQ','frequency'),
           ('CLIENT','NO-TOUCH','OFF'),('GET','frequency'),('OBJECT','FREQ','frequency'))
        ask('CLIENT','NO-TOUCH','ON')
        tx(('GET','frequency'),('CLIENT','NO-TOUCH','OFF'),('GET','frequency'),('OBJECT','FREQ','frequency'))
        ask('OBJECT','FREQ','frequency')
        ask('ACL','SETUSER','limited','reset','on','>secret','+@all','-set','~allowed*','&*')
        tx(('AUTH','limited','secret'),('ACL','WHOAMI'),('SET','allowed-key','blocked'),
           ('AUTH','default','unused'),('SET','allowed-key','written'),('ACL','WHOAMI'))
        ask('GET','allowed-key')
        ask('AUTH','limited','secret')
        tx(('AUTH','default','unused'),('EVAL',"return redis.call('SET','outside-prefix','v')",0),('ACL','WHOAMI'))
        ask('GET','outside-prefix')
        ask('AUTH','limited','wrong');ask('ACL','WHOAMI');ask('SET','after-failure','v')
        ask('ACL','DELUSER','limited')
        ask('MULTI');ask('SET','discarded-by-quit','v');ask('QUIT')
        try:ask('PING')
        except (EOFError,ConnectionError,OSError) as error:answers.append((('after-quit',),'closed'))
        else:raise AssertionError('QUIT retained its connection')
    with closing(Connection(port,version)) as c:answers.append((('discarded',),c.request('GET','discarded-by-quit')))
    return answers


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--redis-server',required=True);parser.add_argument('--nazo-server');parser.add_argument('--output',type=Path,required=True)
    args=parser.parse_args();rows=[];checks=differences=0
    for version in (2,3):
        with reference(args,'bare') as port:expected=exercise(port,version)
        if not args.nazo_server:rows.append(dict(version=version,reference=expected));continue
        for mode in (None,'write-group','sync-group'):
            with TemporaryDirectory() as directory:
                with server(args.nazo_server,Path(directory),mode) as port:actual=exercise(port,version)
            assert len(expected)==len(actual)
            for index,(left,right) in enumerate(zip(expected,actual)):
                checks+=1
                if left!=right:
                    differences+=1;print(json.dumps(dict(version=version,mode=mode,index=index,reference=left,candidate=right)),flush=True)
            rows.append(dict(version=version,mode=mode or 'memory',reference=expected,candidate=actual))
    args.output.write_text(json.dumps(dict(checks=checks,differences=differences,rows=rows),separators=(',',':'))+'\n')
    print(json.dumps(dict(checks=checks,differences=differences)));raise SystemExit(bool(differences))
if __name__=='__main__':main()
