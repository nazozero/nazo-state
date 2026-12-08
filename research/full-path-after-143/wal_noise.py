"""Counterbalanced normal-entry controls. Both baseline arms use the identical ELF;
every arm gets a fresh process, a fresh store salt and an independent WAL directory.
"""
import concurrent.futures
import csv
import hashlib
import itertools
from pathlib import Path
import shutil
import tempfile
import threading
import time

def random_tcp(server,req,exe,reader,path,keys_per_client,per_client=512):
    seed=server(exe,path,"write");seed.close()
    srv=server(exe,path,"sync")
    n=4
    barrier=threading.Barrier(n)
    def client(i):
        s,f=srv.peer()
        s.sendall(req(b"PING"));assert f.readline()==b"+PONG\r\n"
        state=301+i;last={};rows=[]
        barrier.wait()
        try:
            for j in range(per_client):
                state=(state*1664525+1013904223)&0xffffffff
                k=bytes([i,(state>>16)%keys_per_client])
                prefix=j.to_bytes(4,"big")+k
                value=prefix+bytes([j%256])*(16384-len(prefix))
                command=req(b"SET",k,value)
                t=time.monotonic_ns();s.sendall(command);assert f.readline()==b"+OK\r\n"
                rows.append((t,time.monotonic_ns()));last[k]=value
        finally:
            f.close();s.close()
        return last,rows
    try:
        with concurrent.futures.ThreadPoolExecutor(n) as pool:
            results=list(pool.map(client,range(n)))
        rows=[row for last,record in results for row in record]
    finally:
        srv.close()
    srv=server(reader,path,"write")
    try:
        s,f=srv.peer()
        for last,_ in results:
            for k,value in last.items():
                s.sendall(req(b"GET",k));assert f.readline()==b"$16384\r\n"
                assert f.read(16384)==value and f.read(2)==b"\r\n"
        f.close();s.close()
    finally:
        srv.close()
    lat=sorted(b-a for a,b in rows)
    return len(rows)*1e9/(max(b for a,b in rows)-min(a for a,b in rows)),lat[(99*len(rows)+99)//100-1]/1000

def compare(root,out,win,bins,cores,server,req):
    exes={**bins,"X":{}}
    for name,exe in bins["A"].items():
        x=root/("X-"+name)
        shutil.copy(exe,x)
        assert hashlib.sha256(Path(exe).read_bytes()).digest()==hashlib.sha256(x.read_bytes()).digest()
        exes["X"][name]=str(x)
    with (out/"wal-controls.csv").open("w",newline="") as f:
        w=csv.writer(f);w.writerow("round order arm path keys_per_client calls fdatasync rate p99_us cpu_ns_process_per_op wal_bytes".split())
        panels=["native","tcp-fixed","tcp-random"]
        for i,order in enumerate(itertools.permutations("AXB")):
            for kind in panels[::1 if i%2==0 else -1]:
                for arm in order:
                    if kind=="native":
                        # 4 independently routed shards, one public borrowed put and one independent frame per call.
                        actual=win.run(exes[arm]["groups"],root,str(root/"flush_trace.so"),cores,"distinct",4,16384,512)
                        syncs,rate,p99,cpu,_,wal,_=actual
                        row=[1,2048,syncs,rate,p99,cpu,wal]
                    else:
                        keys=1 if kind=="tcp-fixed" else 64
                        with tempfile.TemporaryDirectory(dir=root) as temp:
                            d=Path(temp)
                            rate,p99=random_tcp(server,req,exes[arm]["nazo-state-server"],
                                exes["A" if arm=="B" else "B"]["nazo-state-server"],d,keys)
                            row=[keys,2048,"",rate,p99,"",(d/"state.wal").stat().st_size]
                    w.writerow([i,"".join(order),arm,kind,*row]);f.flush()
