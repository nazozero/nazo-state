"""Real BLESS key metadata, transfer, rollback, expiry and durable recovery oracles."""
import argparse
from contextlib import closing
import hashlib
import json
from pathlib import Path
from tempfile import TemporaryDirectory
from matrix import reference
from streams import server
from wire import Connection


def bytes_of(frame):
    return bytes.fromhex(frame[1])


def scan(c, count):
    cursor = b'0'; found = set()
    for _ in range(20000):
        result = c.request('BLESS', 'SCAN', cursor, 'NO-EVICT', 'COUNT', count)
        if result[0] == '-':
            return result
        assert result[0] == '*' and len(result[1]) == 2, result
        cursor = bytes_of(result[1][0])
        found.update(bytes_of(key).hex() for key in result[1][1][1])
        if cursor == b'0':
            return sorted(found)
    raise AssertionError('BLESS cursor did not complete')


def state(c):
    rows=[]
    for db in (0,1,2):
        c.request('SELECT',db)
        protected=scan(c,7)
        rows.append((db,protected))
    c.request('SELECT',0)
    return rows


def exercise(port, protocol):
    rows=[]
    with closing(Connection(port,protocol)) as c:
        def q(*command):
            result=c.request(*command); rows.append((list(command[:2]),result));return result
        q('FLUSHALL')
        for command in [('BLESS',),('BLESS','GET'),('BLESS','SET'),('BLESS','CLEAR','absent'),('BLESS','GET','absent'),('BLESS','SET','absent','NO-EVICT'),('BLESS','SET','absent','bad'),('BLESS','SCAN','x','NO-EVICT'),('BLESS','SCAN','-1','NO-EVICT'),('BLESS','SCAN','18446744073709551616','NO-EVICT'),('BLESS','SCAN','0','bad'),('BLESS','SCAN','0','NO-EVICT','COUNT',0),('BLESS','SCAN','0','NO-EVICT','COUNT',-1),('BLESS','SCAN','0','NO-EVICT','COUNT','bad'),('BLESS','SCAN','0','NO-EVICT','COUNT','9223372036854775808'),('BLESS','SCAN','0','NO-EVICT','bad',1),('BLESS','SCAN','0','NO-EVICT','COUNT'),('BLESS','HELP'),('BLESS','bad')]:q(*command)
        for key in [b'',b'k',b'0123456789abcdef',b'0123456789abcdefg',b'x'*1024]:
            q('SET',key,'1');q('BLESS','GET',key);q('BLESS','SET',key,'NO-EVICT');q('BLESS','SET',key,'no-evict')
            for size in (3,35,80,106,107,8192,1):
                q('SET',key,b'v'*size);q('BLESS','GET',key)
            q('GETSET',key,'7');q('BLESS','GET',key);q('INCR',key);q('MSET',key,'12','other-unprotected','9');q('BLESS','GET',key)
            q('PEXPIREAT',key,1900000000000);q('BLESS','GET',key);q('PERSIST',key);q('BLESS','GET',key)
            q('BLESS','CLEAR',key,'NO-EVICT');q('BLESS','CLEAR',key,'NO-EVICT');q('BLESS','GET',key)
            q('BLESS','SET',key,'NO-EVICT');q('DEL',key);q('SET',key,'recreated');q('BLESS','GET',key)
            q('BLESS','SET',key,'NO-EVICT');q('PEXPIREAT',key,1);q('SET',key,'expired-new');q('BLESS','GET',key)
        for key,create,mutate in [('hash',('HSET','hash','f','1'),('HINCRBY','hash','f',2)),('list',('RPUSH','list','1','2'),('LPUSH','list',*['item']*80)),('set',('SADD','set','1'),('SADD','set','2','3')),('zset',('ZADD','zset',1,'m'),('ZINCRBY','zset',1,'m')),('stream',('XADD','stream','1-0','f','v'),('XADD','stream','2-0','f','w'))]:
            q(*create);q('BLESS','SET',key,'NO-EVICT');q(*mutate);q('BLESS','GET',key)
        q('LPOP','list',1000);q('RPUSH','list','reborn');q('BLESS','GET','list')
        q('SET','watched','1')
        with closing(Connection(port,protocol)) as w:
            for enabled in ('SET','SET','CLEAR','CLEAR','SET'):
                w.request('WATCH','watched');q('BLESS',enabled,'watched','NO-EVICT');w.request('MULTI');w.request('PING');rows.append((['WATCH',enabled],w.request('EXEC')))
        q('MULTI');q('BLESS','SET','list','NO-EVICT');q('LPUSH','list','transaction');q('PEXPIREAT','list',1900000000000);q('BLESS','GET','list');q('EXEC')
        q('EVAL',"redis.call('BLESS','SET',KEYS[1],'NO-EVICT');redis.call('PERSIST',KEYS[1]);redis.call('LPUSH',KEYS[1],'script');return redis.call('BLESS','GET',KEYS[1])",1,'list')
        q('EVAL',"redis.call('BLESS','SET',KEYS[1],'NO-EVICT');redis.call('DEL',KEYS[1]);redis.call('SET',KEYS[1],'new');return redis.call('BLESS','GET',KEYS[1])",1,'watched')
        q('EVAL_RO',"return redis.call('BLESS','GET',KEYS[1])",1,'list')
        # A reference Lua readonly error contains its dynamic SHA/source decoration;
        # this probe checks the stable error identity separately.
        readonly=c.request('EVAL_RO',"return redis.call('BLESS','SET',KEYS[1],'NO-EVICT')",1,'list')
        rows.append((['EVAL_RO','write denied'],readonly[0]=='-' and 'Write commands are not allowed' in readonly[1]))
        for source_flag,dest_flag in [(True,False),(False,True),(True,True)]:
            q('SET','source','s');q('SET','dest','d')
            q('BLESS','SET' if source_flag else 'CLEAR','source','NO-EVICT');q('BLESS','SET' if dest_flag else 'CLEAR','dest','NO-EVICT')
            q('COPY','source','dest','REPLACE');q('BLESS','GET','dest');q('RENAME','source','dest');q('BLESS','GET','dest')
        q('COPY','dest','copied','DB',1);q('MOVE','dest',2)
        q('SELECT',1);q('BLESS','GET','copied');q('SELECT',2);q('BLESS','GET','dest');q('SELECT',0)
        q('SWAPDB',1,2);q('SELECT',1);q('BLESS','GET','dest');q('SELECT',2);q('BLESS','GET','copied');q('SELECT',0)
        q('SET','restore-source','s');q('BLESS','SET','restore-source','NO-EVICT');dumped=c.request('DUMP','restore-source');assert dumped[0]=='$'
        q('SET','restore-target','d');q('BLESS','SET','restore-target','NO-EVICT');q('RESTORE','restore-target',0,bytes_of(dumped),'REPLACE');q('BLESS','GET','restore-target')
        for i in range(150):
            c.request('SET',f'scan:{i}',i)
            if i%3==0:c.request('BLESS','SET',f'scan:{i}','NO-EVICT')
        for count in (1,7,1024):rows.append((['BLESS SCAN',count],scan(c,count)))
        q('MULTI');q('BLESS','SCAN',0,'NO-EVICT');result=q('EXEC')
        # This single SCAN page is allowed to vary in cursor/order, so replace
        # only its value with a structural check while retaining all other replies.
        rows[-1]=(rows[-1][0],result[0]=='*' and result[1][0][0]=='*')
        q('COMMAND','GETKEYS','BLESS','SET','list','NO-EVICT');q('COMMAND','GETKEYS','BLESS','GET','list')
        snapshot=state(c)
    return rows,snapshot


def main():
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('--redis-server',required=True);p.add_argument('--nazo-server',required=True);p.add_argument('--output',required=True,type=Path);args=p.parse_args()
    checks=differences=0;receipts=[]
    for protocol in (2,3):
        with reference(args,'bare') as port:expected,expected_state=exercise(port,protocol)
        for mode in (None,'write-group','sync-group'):
            with TemporaryDirectory() as temporary:
                with server(args.nazo_server,Path(temporary),mode) as port:actual,actual_state=exercise(port,protocol)
                if mode:
                    with server(args.nazo_server,Path(temporary),mode) as port,closing(Connection(port,protocol)) as c:
                        reopened=state(c);checks+=1;differences+=actual_state!=reopened
                        if actual_state!=reopened:print(json.dumps(dict(case='durable flags',protocol=protocol,mode=mode,expected=actual_state,actual=reopened)),flush=True)
            assert len(expected)==len(actual),(len(expected),len(actual))
            for i,(a,b) in enumerate(zip(expected,actual)):
                checks+=1
                if a!=b:
                    differences+=1;print(json.dumps(dict(protocol=protocol,mode=mode,index=i,reference=a,candidate=b),default=lambda value:value.hex() if isinstance(value,bytes) else value),flush=True)
            checks+=1;differences+=actual_state!=expected_state
            receipts.append(dict(protocol=protocol,mode=mode or 'memory',checks=len(actual),reference_sha256=hashlib.sha256(repr(expected).encode()).hexdigest(),candidate_sha256=hashlib.sha256(repr(actual).encode()).hexdigest()))
    summary=dict(checks=checks,differences=differences,receipts=receipts);args.output.write_text(json.dumps(summary,indent=2)+'\n');print(json.dumps(dict(checks=checks,differences=differences)));raise SystemExit(bool(differences))
if __name__=='__main__':main()
