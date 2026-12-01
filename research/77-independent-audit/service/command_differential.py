"""Run ordered RESP2 contract cases without timing performance. Use pinned server_harness.py."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import socket
import subprocess
import sys
import tempfile

parser = argparse.ArgumentParser(description=__doc__)
for field in ('server', 'redis', 'valkey', 'helpers'):
    parser.add_argument('--' + field, type=Path, required=True)
args = parser.parse_args()
sys.path.insert(0, str(args.helpers))
from server_harness import frame, server

# Each row specifies an independent expectation for the default, single-use option grammar.
# The same ordered session is replayed in each process.
rows = [
    ('ping', ['PiNg'], '+PONG'), ('ping-echo', ['PING', 'abc'], '$616263'),
    ('echo', ['Echo', ''], '$'), ('select', ['SELECT', '0'], '+OK'),
    ('client', ['CLIENT', 'SETINFO', 'LIB-NAME', 'v42'], '+OK'),
    ('set', ['SET', b'k\x00\xff', b'\xff\x00'], '+OK'),
    ('get', ['GET', b'k\x00\xff'], '$ff00'),
    ('strlen', ['STRLEN', b'k\x00\xff'], ':2'),
    ('del', ['DEL', b'k\x00\xff'], ':1'),
    ('missing', ['GET', b'k\x00\xff'], 'nil'),
    ('set-nx', ['SET','k','a','NX'], '+OK'),
    ('set-nx-get-failed',['SET','k','b','GET','NX'], '$61'),
    ('xx-get', ['SET','k','b','XX','GET'], '$61'),
    ('getset', ['GETSET','k','c'], '$62'), ('getdel',['GETDEL','k'], '$63'),
    ('set-xx-missing',['SET','k','v','XX'],'nil'),
    ('setex',['SETEX','t','600','v'],'+OK'), ('persistent1',['PERSIST','t'],':1'),
    ('persistent2',['PERSIST','t'],':0'), ('persistent-ttl',['TTL','t'],':-1'),
    ('getex',['GETEX','t','PX','600000'],'$76'),
    ('keep',['SET','t','z','KEEPTTL'],'+OK'), ('keep-ttl',['PERSIST','t'],':1'),
    ('getex-exat',['GETEX','t','EXAT','2147483647'],'$7a'),
    ('gt-equal',['EXPIREAT','t','2147483647','GT'],':0'),
    ('lt-equal',['PEXPIREAT','t','2147483647000','LT'],':0'),
    ('gt',['PEXPIREAT','t','2147483647001','XX','GT'],':1'),
    ('lt',['PEXPIREAT','t','2147483647000','XX','LT'],':1'),
    ('expire-nx-no',['EXPIRE','t','10','NX'],':0'),
    ('getex-persist',['GETEX','t','PERSIST'],'$7a'),
    ('expire-nx-yes',['PEXPIRE','t','600000','NX'],':1'),
    ('psetex',['PSETEX','u','600000','v'],'+OK'),
    ('exists',['EXISTS','t','x','u','t'],':3'),
    ('expire-past',['EXPIREAT','t','1'],':1'),
    ('expired',['PTTL','t'],':-2'),
    ('incr',['INCR','i'],':1'), ('decr',['DECR','i'],':0'),
    ('incrby',['INCRBY','i','-2'],':-2'), ('decrby',['DECRBY','i','-4'],':2'),
    ('overflow',['INCRBY','i','9223372036854775807'],'err'),
    ('overflow-atomic',['GET','i'],'$32'),
    ('past-set',['SET','u','w','PXAT','1'],'+OK'), ('past-empty',['GET','u'],'nil'),
    ('invalid-flag-combination',['EXPIRE','i','10','GT','LT'],'err'),
    ('invalid-expiry-keeps-value',['GET','i'],'$32'),
]
# These characterize compatibility at the perimeter, with independent tag-by-tag comparisons.
edges = [
    ('getex-miss-bad-number', ['GETEX', 'absent', 'PX', 'bad']),
    ('getex-miss-zero', ['GETEX', 'absent', 'PX', '0']),
    ('same-px-twice', ['SET', 'repeat', 'ok', 'PX', '600000', 'PX', '1200000']),
    ('same-px-state', ['GET', 'repeat']),
    ('non-duplicate-next-command', ['SET', 'single', 'ok', 'PX', '600000']),
    ('getex-repeat-persist', ['GETEX','single','PERSIST','PERSIST']),
    ('getex-repeat-state', ['PERSIST','single']),
    ('quit', ['QUIT']),
]

def parse(stream):
    line = stream.readline()
    assert line.endswith(b'\r\n'), line
    if line[:1] == b'$':
        length = int(line[1:-2])
        if length == -1:
            return 'nil'
        data = stream.read(length)
        assert len(data) == length and stream.read(2) == b'\r\n'
        return '$' + data.hex()
    return line[:-2].decode()

for tag, executable, sync in [('nazo-memory', args.server, False),('nazo-sync',args.server,True),
                             ('redis-memory',args.redis,False),('valkey-memory',args.valkey,False)]:
    executable = executable.resolve()
    with tempfile.TemporaryDirectory() as db:
        kind = tag.partition('-')[0]
        with server(kind, executable, min(os.sched_getaffinity(0)), directory=db,sync=sync) as (addr,proc):
            with socket.create_connection(addr,3) as peer, peer.makefile('rb') as stream:
                payload = b''.join(frame(*[x.encode() if isinstance(x,str) else x for x in row[1]])
                                    for row in rows+edges)
                # Fragment the first request then write one ordered pipeline including QUIT.
                peer.sendall(payload[:3])
                peer.sendall(payload[3:])
                observed = {}
                differences = {}
                for row in rows+edges:
                    value = parse(stream)
                    observed[row[0]] = value
                    if len(row) == 3 and ('err' if value.startswith('-') else value) != row[2]:
                        differences[row[0]] = {'expect':row[2],'actual':value}
                assert stream.read(1) == b''
        print(json.dumps({'arm':tag,'elf':hashlib.sha256(executable.read_bytes()).hexdigest(),
                          'version':subprocess.check_output([str(executable),'--version'],text=True).strip() if kind!='nazo' else 'ce961375',
                          'ordinary':len(rows),'ordinary_failures':differences,'edge_count':len(edges),
                          'observed':observed},ensure_ascii=False),flush=True)
        assert not differences, differences
