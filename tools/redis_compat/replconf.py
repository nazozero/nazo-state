"""REPLCONF session parsing, ordered option errors and deliberately silent acknowledgements."""
import argparse
from contextlib import closing
import json
from pathlib import Path
from tempfile import TemporaryDirectory
from matrix import reference
from monitor import send
from streams import server
from wire import Connection

CASES=[(),('listening-port',),('listening-port','bad'),('listening-port','01'),('listening-port','+1'),('listening-port',-1),('listening-port',65536),('listening-port',9223372036854775808),('unknown','x'),('capa','unknown'),('capa','psync2'),('ip-address','127.0.0.2'),('ip-address','x'*255),('ip-address','x'*256),('compression','bad'),('compression',0),('compression',1),('rdb-only',-1),('rdb-only',2),('rdb-only','bad'),('rdb-only',1),('rdb-only',0),('rdb-no-compress',1),('rdb-no-compress',0),('rdb-no-checksum',1),('rdb-no-checksum',2),('rdb-no-checksum',0),('rdb-channel',1),('rdb-channel',0),('main-ch-client-id','bad'),('main-ch-client-id',-1),('rdb-filter-only','functions'),('rdb-filter-only','functions functions'),('rdb-filter-only','"functions"'),('rdb-filter-only',''),('rdb-filter-only','unknown'),('rdb-filter-only',"'unterminated"),('listening-port',7,'unknown','x')]
SILENT=[('ACK',0),('ACK','bad'),('GETACK','*'),('listening-port',0,'ACK',0,'unknown','x')]


def exercise(port,version):
    rows=[]
    with closing(Connection(port,version)) as c:
        for args in CASES:rows.append((args,c.request('REPLCONF',*args)))
        c.request('MULTI')
        for args in [(),('listening-port',0),('unknown','x')]:rows.append((('queued',*args),c.request('REPLCONF',*args)))
        rows.append((('EXEC',),c.request('EXEC')))
    for args in SILENT:
        with closing(Connection(port,version)) as c:
            send(c,'REPLCONF',*args);send(c,'PING')
            rows.append((('silent',*args),c.read()))
    with closing(Connection(port,version)) as c:
        rows.append((('QUIT','extra'),c.request('QUIT','extra')))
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
