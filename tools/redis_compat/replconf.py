"""REPLCONF session parsing, ordered option errors and deliberately silent acknowledgements."""
from compat_support import compare_modes
from contextlib import closing
from matrix import reference
from streams import server
from wire import Connection, frame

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
            c.sock.sendall(frame(('REPLCONF', *args)))
            c.sock.sendall(frame(('PING',)))
            rows.append((('silent',*args),c.read()))
    with closing(Connection(port,version)) as c:
        rows.append((('QUIT','extra'),c.request('QUIT','extra')))
    return rows


def main():
    compare_modes(__doc__, reference, server, exercise)


if __name__=='__main__':main()
