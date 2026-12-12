"""Four clients, identical immutable A driver. Recheck the previous adverse TCP cells."""
import contextlib
import json
import os
import random
import signal
import subprocess as sp
import sys
import tempfile
import time
from collections import Counter
from pathlib import Path
from run import cpu, gate, C0

def measure(arm, op, r, scale):
    n = 4
    k = {'mixed50':32768, 'set':32768, 'push':3072}[op] // scale
    server = 'head' if arm=='aa' else arm
    with contextlib.ExitStack() as ctx:
        s = ctx.enter_context(sp.Popen([server+'/target-builtin/release/nazo-state-server',
               '127.0.0.1:0','128'],stdout=sp.PIPE,text=True,
               preexec_fn=lambda:os.sched_setaffinity(0,set(range(C0,C0+8,2)))))
        ctx.callback(lambda: s.terminate() if s.poll() is None else None)
        tmp = Path(ctx.enter_context(tempfile.TemporaryDirectory()))
        try:
            signal.alarm(45)
            addr = s.stdout.readline().strip()
            assert addr.startswith('127.0.0.1:')
            clients = []
            for i in range(n):
                env = dict(os.environ, OWNER=f'{i}:', KEYS='64', VALUE_BYTES='32', PIPELINE='16',
                           BATCH_LIMIT=str(k), MIN_BATCHES=str(k), HISTOGRAM=str(tmp/str(i)))
                c = ctx.enter_context(sp.Popen(['bin/native-head-builtin','tcp',addr.split(':')[1],op,'0'],
                         env=env,stdin=sp.PIPE,stdout=sp.PIPE,text=True,
                         preexec_fn=lambda:os.sched_setaffinity(0,{C0+8+i})))
                ctx.callback(lambda c=c: c.kill() if c.poll() is None else None)
                clients.append(c)
            for c in clients: assert json.loads(c.stdout.readline())==dict(phase='ready')
            cli = sum(cpu(c.pid) for c in clients)
            cpu0 = cpu(s.pid)
            start = time.monotonic_ns()
            for c in clients: gate(c)
            for c in clients: assert json.loads(c.stdout.readline())==dict(phase='measured')
            elapsed = time.monotonic_ns()-start
            server_cpu = cpu(s.pid)-cpu0
            cli = sum(cpu(c.pid) for c in clients)-cli
            mem = {line.split(':')[0]:int(line.split()[1])
                   for line in Path(f'/proc/{s.pid}/smaps_rollup').read_text().splitlines()
                   if line.startswith(('Pss:', 'Rss:', 'Pss_Anon:'))}
            for c in clients: gate(c)
            hist = Counter()
            req = work = 0
            for i,c in enumerate(clients):
                row = json.loads(c.communicate(timeout=10)[0])
                assert c.returncode==0 and row['batches']==k and row['final_state_verified']
                assert row['minimum_batches_met'] and not row['budget_stopped'] and not row['debug_assertions']
                work += row['commands']
                req += row['request_bytes']
                for ln in (tmp/str(i)).read_text().splitlines():
                    ns,num = map(int,ln.split())
                    hist[ns] += num
            assert sum(hist.values())==k*n and work==k*n*(32 if op=='push' else 16)
            def quant(q):
                target = (k*n*q+999)//1000
                for span in sorted(hist):
                    target -= hist[span]
                    if target<=0: return span
            assert s.poll() is None
            return dict(arm=arm,r=r,op=op,n=n,p=33 if op=='push' else 16,size=32,
                        work=work,ns=elapsed,cpu_ns=server_cpu,qps=round(1e9*work/elapsed),
                        cpu=round(server_cpu/work,3),cli=round(cli/work,3),cli_bytes=req,
                        p50=quant(500),p95=quant(950),p99=quant(990),p999=quant(999),
                        pss=mem['Pss'],rss=mem['Rss'],anon=mem.get('Pss_Anon'))
        finally:
            signal.alarm(0)

if __name__=='__main__':
    rng = random.Random(158655)
    arms = sys.argv[1].split(',')
    cells = ['set','mixed50','push']
    for r in range(int(sys.argv[2])):
        if r%2==0: order = {op:rng.sample(arms,len(arms)) for op in cells}
        for op in rng.sample(cells,len(cells)):
            for a in (order[op] if r%2==0 else order[op][::-1]):
                print(json.dumps(measure(a,op,r,int(sys.argv[3]))), flush=True)
