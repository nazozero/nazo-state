"""Observe actual post-ACK counters before any readback. No timing from this control."""
import os,json,socket,re,subprocess as sp,sys
from wirecheck import read
def check(arm,op,force):
    s=sp.Popen(['bin/'+arm,'127.0.0.1:0','128'],stdout=sp.PIPE,text=True,preexec_fn=lambda:os.sched_setaffinity(0,{32,34,36,38}))
    try:
        addr=s.stdout.readline().strip()
        host,port=addr.split(':')
        with socket.create_connection((host,int(port)),timeout=5) as ctl,ctl.makefile('rb') as f:
            def send(q):
                ctl.sendall(q+b'\r\n')
                v=read(f)
                assert not isinstance(v,bytes) or not v.startswith(b'-'),v
                return v
            with sp.Popen(['./client',addr,op,'16','16','2560','64'],stdin=sp.PIPE,stdout=sp.PIPE,text=True,preexec_fn=lambda:os.sched_setaffinity(0,set(range(40,56)))) as c:
                assert c.stdout.readline().strip()=='ready'
                if force: assert send(b'CONFIG SET slowlog-log-slower-than 0')==b'+OK'
                assert send(b'SLOWLOG RESET')==b'+OK'
                assert send(b'CONFIG RESETSTAT')==b'+OK'
                c.stdin.write('go\n');c.stdin.flush()
                assert int(c.stdout.readline())>0
                n=send(b'SLOWLOG LEN')
                stats=send(b'INFO COMMANDSTATS').lower()
                calls={k.decode():int(v) for k,v in re.findall(rb'cmdstat_(mget|set|get|ping):calls=(\d+)',stats)}
                assert sum(calls.values())==655360,calls
                assert not force or n==b':128'
                c.communicate('check\n',timeout=10)
                assert c.returncode==0
                print(json.dumps(dict(arm=arm,op=op,forced=force,slowlen=int(n[1:]),calls=calls)),flush=True)
    finally:
        s.terminate()
        s.wait(timeout=5)
for arm in ('latest','joined'):
    for op in ('get','set','mget','ping','mix'):
        check(arm,op,False)
    check(arm,'get',True)
