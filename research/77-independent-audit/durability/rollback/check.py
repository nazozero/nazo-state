"""Apply an offset to CLOCK_REALTIME only in a freshly launched child."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import socket
import subprocess
import tempfile
import time

p=argparse.ArgumentParser(description=__doc__)
for name in ('probe','shim','server','storage'):
    p.add_argument(name,type=Path)
a=p.parse_args()
digest=lambda f:hashlib.file_digest(f.open('rb'),'sha256').hexdigest()
def service_state(data,env):
    with subprocess.Popen([a.server,'127.0.0.1:0','2',data],env=env,stdout=subprocess.DEVNULL) as proc:
        try:
            for attempt in range(150):
                assert proc.poll() is None
                sockets=set()
                for fd in Path(f'/proc/{proc.pid}/fd').iterdir():
                    try:
                        link=os.readlink(fd)
                    except FileNotFoundError:
                        continue
                    if link.startswith('socket:['):
                        sockets.add(link[8:-1])
                matches=[row.split() for row in Path('/proc/net/tcp').read_text().splitlines()[1:]
                         if row.split()[3]=='0A' and row.split()[9] in sockets]
                if matches:
                    break
                time.sleep(.01)
            assert len(matches)==1
            port=int(matches[0][1].split(':')[1],16)
            with socket.create_connection(('127.0.0.1',port),timeout=3) as conn:
                with conn.makefile('rb') as stream:
                    conn.sendall(b'*2\r\n$3\r\nGET\r\n$1\r\nk\r\n*2\r\n$4\r\nPTTL\r\n$1\r\nk\r\n')
                    header=stream.readline()
                    assert header in (b'$1\r\n',b'$-1\r\n')
                    visible=(header==b'$1\r\n')
                    assert not visible or stream.read(3)==b'v\r\n'
                    ttl=stream.readline()
                    assert ttl.startswith(b':')
                    return visible,int(ttl[1:]),digest(Path(f'/proc/{proc.pid}/exe'))
        finally:
            proc.terminate()
            proc.wait(timeout=5)

rows=[]
for seed in ('seed','seed-checkpoint'):
    with tempfile.TemporaryDirectory(dir=a.storage) as tmp:
        data=Path(tmp)
        first=subprocess.check_output([a.probe,seed,data],text=True).strip()
        wal=next(x for x in data.iterdir() if x.is_file() and x.stat().st_size>0)
        bound=digest(wal)
        for offset in (0,-3600):
            env=dict(os.environ,LD_PRELOAD=str(a.shim),V77_REALTIME_OFFSET=str(offset))
            res=subprocess.check_output([a.probe,'query',data],env=env,text=True).strip()
            fields=dict(part.split('=') for part in res.split())
            expect=offset!=0 and seed=='seed'
            assert fields['visible']==str(expect).lower() and int(fields['resident'])==int(expect)
            assert abs(int(time.time())+offset-int(fields['effective_wall_s']))<=3
            v,pttl,elf=service_state(data,env)
            assert v==expect and (3500000<pttl<=3600200 if expect else pttl==-2)
            assert digest(wal)==bound and elf==digest(a.server)
            rows.append(dict(seed=seed,pre_close=first,wall_offset_seconds=offset,child=res,wire_get_present=v,wire_pttl_ms=pttl,service_sha256=elf,wal_sha256=bound))
print(json.dumps(dict(probe_sha256=digest(a.probe),shim_sha256=digest(a.shim),rows=rows),indent=2))
