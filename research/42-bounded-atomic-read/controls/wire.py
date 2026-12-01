"""Check the ordered multiplicity/count result of the deployed parser and store."""
import argparse, hashlib, json, os, socket, sys, tempfile
from pathlib import Path

def main():
    parser=argparse.ArgumentParser()
    parser.add_argument('binary');parser.add_argument('harness')
    a=parser.parse_args()
    sys.path.insert(0,a.harness)
    from server_harness import frame,server
    exe=str(Path(a.binary).resolve())
    keys=[b'']+[b'prefix\x00\xff'+bytes([i]) for i in range(1,63)]
    present=set(keys[::2]); absent=keys[1]
    for sync in [False,True]:
        with tempfile.TemporaryDirectory() as d:
            with server('nazo',exe,min(os.sched_getaffinity(0)),sync=sync,directory=d) as (addr,_):
                with socket.create_connection(addr) as conn,conn.makefile('rb') as inp:
                    for k in keys[::2]:
                        conn.sendall(frame(b'SET',k,b''));assert inp.readline()==b'+OK\r\n'
                    wal=Path(d)/'state.wal'
                    before=wal.read_bytes() if sync else None
                    count=0
                    for n in range(1,64):
                        for req in (keys[:n],list(reversed(keys[:n])),[keys[0]]*n,[absent]*n,
                                    [keys[(17*i+1)%min(7,n)] for i in range(n)]):
                            conn.sendall(frame(b'EXISTS',*req))
                            expected=f':{sum(k in present for k in req)}\r\n'.encode()
                            assert inp.readline()==expected
                            count+=1
                    if sync: assert wal.read_bytes()==before
                with socket.create_connection(addr) as conn,conn.makefile('rb') as inp:
                    conn.sendall(frame(b'EXISTS',*([keys[0]]*64)))
                    rejected=inp.readline()
                    assert rejected.startswith(b'-') and b'count' in rejected
            if sync:
                with server('nazo',exe,min(os.sched_getaffinity(0)),sync=True,directory=d) as (addr,_):
                    with socket.create_connection(addr) as conn,conn.makefile('rb') as inp:
                        conn.sendall(frame(b'EXISTS',*keys));assert inp.readline()==b':32\r\n'
            print(json.dumps(dict(mode='sync' if sync else 'memory',checked=count,
                oversize_reply=rejected.decode().strip(),reopen_count=32 if sync else None,
                equal_wal_sha256=hashlib.sha256(before).hexdigest() if sync else None,
                service_sha256=hashlib.sha256(Path(exe).read_bytes()).hexdigest())))
if __name__=='__main__': main()
