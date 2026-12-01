#!/usr/bin/env python3
"""Trace 64 KiB realloc callers in separate Sync diagnostic processes."""
import argparse
import os
from pathlib import Path
import socket
import subprocess
import sys
from service import templates, groups, exchange

p = argparse.ArgumentParser(description=__doc__)
for arg in ("binary","harness","trace-so","out"):
    p.add_argument("--"+arg, required=True)
a = p.parse_args()
sys.path.insert(0, str(Path(a.harness).resolve()))
from server_harness import server, frame
binary = Path(a.binary).resolve()
out = Path(a.out).resolve()
out.touch(exist_ok=False)
env = os.environ | {"LD_PRELOAD":str(Path(a.trace_so).resolve()), "F42_TRACE_FILE":str(out)}
os.sched_setaffinity(0, {6})
def note(s):
    with out.open("a") as f:
        print(s,file=f)

for round_ in (1, 2):
    with server("nazo",str(binary),5,sync=True,env=env) as (addr, _):
        with socket.create_connection(addr,8) as sock, sock.makefile("rb") as inp:
            sock.setsockopt(socket.IPPROTO_TCP,socket.TCP_NODELAY,1)
            for n in range(0,128,2):
                exchange(sock,inp,(frame(b"SET", f"k{n:03d}".encode(),b"v"),b"+OK\r\n"))
            for case in ("get1","exists1","two","eight","sixty_three"):
                batches = groups(templates(frame,case),32)
                note(f"round={round_} case={case} start_warmup")
                for cmd in batches:
                    exchange(sock,inp,cmd)
                note(f"round={round_} case={case} start_diagnostic")
                for i in range(3968 // 32):
                    exchange(sock,inp,batches[i % len(batches)])
                note(f"round={round_} case={case} end")
for line in out.read_text().splitlines():
    if line.startswith(str(binary)+" "):
        address = hex(int(line.split()[-1],16) - 1)
        result = subprocess.check_output(["addr2line","-f","-C","-e",str(binary),address],text=True).strip().replace("\n"," ")
        note(f"symbol {address} {result}")
