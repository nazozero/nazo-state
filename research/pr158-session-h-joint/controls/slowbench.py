"""Reuse the same TCP timer, and account for SLOWLOG reads/reset after full retention."""
from pathlib import Path
import sys,os,random,re,time
from memory_wire import connect
from observe_wire import counts

def init(addr,ctx):
    global q
    q=ctx.enter_context(connect(addr))
    assert q('CONFIG','SET','slowlog-log-slower-than',-1,'slowlog-max-len',128,
             'slowlog-entry-max-string-len',64,'slowlog-entry-max-argc',4)==b'+OK'
def start(threshold):
    assert q('CONFIG','RESETSTAT')==b'+OK'
    assert q('SLOWLOG','RESET')==b'+OK'
    assert q('CONFIG','SET','slowlog-log-slower-than',threshold)==b'+OK'
def drain(pid,work,op,size,threshold,total,ns):
    assert q('CONFIG','SET','slowlog-log-slower-than',-1)==b'+OK'
    expected=128 if threshold==0 else 0
    assert q('SLOWLOG','LEN')==expected
    assert counts(q)[op]==[work,0,0]
    cpu0=snap(pid);t=time.monotonic_ns()
    rows=q('SLOWLOG','GET',-1)
    read=time.monotonic_ns()-t;cpu1=snap(pid)
    t=time.monotonic_ns()
    assert q('SLOWLOG','RESET')==b'+OK'
    reset=time.monotonic_ns()-t;cpu2=snap(pid)
    assert q('SLOWLOG','LEN')==0 and len(rows)==expected
    assert len({z[0] for z in rows})==expected
    for z in rows:
        a=z[3]
        assert len(z)==8 and 0<=z[7]<=z[2] and z[4].startswith(b'127.0.0.1:')
        assert a[0]==op.upper().encode() and z[6]=={'mget':5,'get':2,'set':3}[op],a
        assert re.fullmatch(rb'u\d{3}:key:\d{6}',a[1])
        if op=='mget':assert len(a)==4 and a[3]==b'... (2 more arguments)'
        if op=='set':
            k=a[1];i=int(k[-6:]);idx=int(k[1:4])
            tail=b'... (%d more bytes)'%(size-64) if size>64 else b''
            assert a[2] in [bytes((j*73+i*17+g*31+idx)&255 for j in range(min(size,64)))+tail for g in range(2)]
    return dict(threshold=threshold,read_ns=read,reset_ns=reset,read_cpu_ns=cpu1-cpu0,
                reset_cpu_ns=cpu2-cpu1,rows=len(rows),cpu_incl=round((total+cpu2-cpu0)/work,3),
                qps_incl=round(work*1e9/(ns+read+reset)))
def patch(src,old,new):
    assert src.count(old)==1
    return src.replace(old,new)
if __name__=='__main__':
    dest,arms,suite=sys.argv[1:]
    os.chdir(dest)
    src=Path('run.py').read_text().split("if __name__==")[0]
    src=patch(src,'st=sched()','start(threshold);st=sched()')
    src=patch(src,'end=memory(s.pid)','end=memory(s.pid);log=drain(s.pid,work,op,size,threshold,cpu,elapsed)')
    src=patch(src,'steal_ticks=steal','steal_ticks=steal,**log')
    exec(compile(src,'run+slowlog','exec'),globals())
    arms=arms.split(',')
    cells=[('get',16,16,64,12),('set',16,16,4096,4),('mget',16,16,64,6)]
    rng=random.Random(65515817)
    for r in range(1 if suite=='check' else 6):
        if not r%2:
            order={(i,h):rng.sample(arms,len(arms)) for i in range(len(cells)) for h in (-1,0)}
        for i,threshold in rng.sample(list(order),len(order)):
            seq=order[i,threshold]
            for arm in seq[::-1] if r%2 else seq:
                run(arm,cells[i],r,setup=init)
