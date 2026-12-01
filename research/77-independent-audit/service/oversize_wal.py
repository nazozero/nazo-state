"""Seed through native Rust, reject oversized replies through RESP, compare WAL bytes after each."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import socket
import subprocess
import sys
import tempfile
p=argparse.ArgumentParser(description=__doc__)
for name in ('server','fixture','helpers'):
    p.add_argument('--'+name,required=True,type=Path)
a=p.parse_args()
sys.path.insert(0,str(a.helpers))
from server_harness import frame,server
with tempfile.TemporaryDirectory() as name:
    db=Path(name)
    wal=db/'state.wal'
    subprocess.run([a.fixture,'seed',db],check=True)
    before=wal.read_bytes()
    checked=[]
    with server('nazo',a.server,min(os.sched_getaffinity(0)),directory=db,sync=True) as (addr,proc):
        with socket.create_connection(addr,4) as sock,sock.makefile('rb') as inp:
            for cmd in ['GET big','GETDEL big','GETSET big new','SET big new GET','SET big new GET PXAT 1',
                        'GETEX big','GETEX big PERSIST','GETEX big PXAT 1','GETEX big PX 600000']:
                sock.sendall(frame(*cmd.encode().split())+frame(b'STRLEN',b'big'))
                assert inp.readline()==b'-ERR value exceeds service limit\r\n',cmd
                assert inp.readline()==b':524289\r\n'
                assert wal.read_bytes()==before,cmd
                checked.append(cmd)
            proc.kill()
            assert proc.wait()==-9
    subprocess.run([a.fixture,'check',db],check=True)
    assert wal.read_bytes()==before
    print(json.dumps({'elf':hashlib.sha256(a.server.read_bytes()).hexdigest(),
                      'fixture_elf':hashlib.sha256(a.fixture.read_bytes()).hexdigest(),
                      'unchanged_wal_sha256':hashlib.sha256(before).hexdigest(),
                      'unchanged_wal_bytes':len(before),'reopened_value_len':524289,
                      'reopened_exact_wall_ms':2147483647123,'commands':checked}))
