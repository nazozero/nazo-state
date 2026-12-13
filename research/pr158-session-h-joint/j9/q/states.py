"""Check store output and diagnostic switches in a separate process before timing."""
import json,os,subprocess
from memory_wire import connect
from observe_wire import counts
from measure import arms
for name in arms:
    with subprocess.Popen(['tcp/bin/meter','127.0.0.1:0','128'],env=dict(os.environ,H158_OBS=name),stdout=subprocess.PIPE,text=True) as proc:
        try:
            addr=proc.stdout.readline().strip()
            with connect(addr) as q:
                assert q('SET',b'a\0b',b'\x00v\xff')==b'+OK'
                for i in range(13):assert q('GET',b'a\0b')==b'\x00v\xff'
                assert q('MGET',b'a\0b',b'z')==[b'\x00v\xff',None]
                info=counts(q)
                n=info.get('get',[0])[0]
                h=q('LATENCY','HISTOGRAM','GET')
                samples=h[1][h[1].index(b'calls')+1] if isinstance(h,list) and h else 0
                row=dict(arm=name,get=n,hist=samples,disabled_reply=str(h)[:64] if isinstance(h,bytes) else None)
                print(json.dumps(row),flush=True)
                assert (n,samples)==(13 if name in ('all','dup','noCPU','noHist','flag') else 0,13 if name in ('all','dup','noCPU') else 0),row
        finally:
            proc.terminate()
            proc.wait(timeout=5)
