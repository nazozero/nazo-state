"""Time the first reply after a quiet interval separately from the rest of its burst."""
from pathlib import Path
from itertools import permutations
import json
import os
import statistics
import subprocess as sp
import tempfile
import time

from native_policy import policy
import run
from single_owner_wait import BASE
from unittest.mock import patch


def window(server,arm,gap):
    with patch.dict(os.environ):
        os.environ["NAZO_WAIT_BURST"]=arm
        with run.launch(server,"burst-"+arm,limit=1) as (port,proc),run.connect(port) as s:
            packet=run.frame(b"PING");reply=b"+PONG\r\n"
            s.sendall(packet);run.expect(s,reply)
            cpu=run.cpu_seconds(proc)
            start=time.perf_counter_ns()
            previous=start;first=[];rest=[];gaps=[]
            for _ in range(512):
                if gap: time.sleep(gap/1e6)
                for i in range(16):
                    t=time.perf_counter_ns()
                    if i==0:gaps.append(t-previous)
                    s.sendall(packet);run.expect(s,reply)
                    previous=time.perf_counter_ns()
                    (first if i==0 else rest).append(previous-t)
            wall=previous-start
            used=run.cpu_seconds(proc)-cpu
            def p99(a): return sorted(a)[(99*len(a)+99)//100-1]
            return dict(count=len(first)+len(rest),wall_ns=wall,p99_first=p99(first),p99_rest=p99(rest),
                        gap_ns=statistics.median(gaps),rss=proc.memory_info().rss,
                        **run.cpu_result(used,len(first)+len(rest)))


def main(tmp):
    tree=tmp/"src"
    sp.run(["git","clone","-q","--shared","--no-checkout",run.ROOT,tree],check=True)
    sp.run(["git","checkout","-q","--detach",BASE],cwd=tree,check=True)
    p="crates/nazo-state-server/src/reactor.rs"
    policy(tree,p,"    let mut had_io = false;",'''    let policy = std::env::var("NAZO_WAIT_BURST").unwrap_or_default();
    let active_poll = policy != "park";
    let probe_idle = policy != "skip";
    let mut had_io = false;''')
    policy(tree,p,"if poll_after_io && had_io && timeout > 0", "if active_poll && poll_after_io && had_io && timeout > 0")
    policy(tree,p,"                32\n            };","                if probe_idle { 32 } else { 0 }\n            };")
    server=run.build(tree,tmp/"build","server","burst")
    rows={}
    # All four policies, including two labels for the same code, occupy every position twice.
    labels=("current","skip","park","repeat")
    orders=((0,1,3,2),(1,2,0,3),(2,3,1,0),(3,0,2,1))
    for block in range(8):
        for gap in (0,250,2000):
            for i in orders[block%4]:
                a=labels[i];row=window(server,a,gap)
                rows[block,gap,a]=row
                run.record(version=a,round=block,gap=gap,**row)
    for gap in (0,250,2000):
        for a in labels[1:]:
            stats={}
            for f in ("wall_ns","p99_first","p99_rest","cpu_ns_per_op","rss"):
                v=[rows[b,gap,a][f]/rows[b,gap,"current"][f] for b in range(8)
                   if rows[b,gap,a][f] and rows[b,gap,"current"][f]]
                stats[f]=statistics.median(v) if v else None
            run.record(gap=gap,arm=a,costs=stats)


if __name__=="__main__":
    with tempfile.TemporaryDirectory() as tmp: main(Path(tmp))
