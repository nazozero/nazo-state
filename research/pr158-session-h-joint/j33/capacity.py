"""Public INFO/MEMORY and maxmemory over real RESP. Count transitions, never infer PSS."""
import json,subprocess as sp
from memory_wire import connect
def stats(call):
    raw=call('MEMORY','STATS')
    row=dict(zip(raw[::2],raw[1::2]))
    info={k:int(v) for k,v in (line.split(b':',1) for line in call('INFO','memory').splitlines() if b':' in line) if k in (b'used_memory',b'used_memory_dataset',b'used_memory_peak')}
    assert row[b'total.allocated']==info[b'used_memory']
    assert row[b'dataset.bytes']==info[b'used_memory_dataset']
    assert row[b'peak.allocated']==info[b'used_memory_peak']
    return [row[k] for k in (b'keys.count',b'dataset.bytes',b'total.allocated',b'peak.allocated')]
for a in ('anchor','local'):
    with sp.Popen(['tcp/bin/'+a,'127.0.0.1:0','128'],stdout=sp.PIPE,text=True) as s:
        try:
            addr=s.stdout.readline().strip()
            with connect(addr) as q:
                init=stats(q)
                assert init[:2]==[0,0]
                key=b'\0a\xff'
                assert q('CONFIG','SET','maxmemory-policy','noeviction','maxmemory',1<<28)==b'+OK'
                assert q('SET',key,b'')==b'+OK'
                k=stats(q)[1]
                n=0
                for length in (0,15,16,17,20,21,23,24,36,37,49,50,51,52,63,64,65,66,67,80,81,82,96,98,99,106,107,127,4096,16384,65,64,2,0):
                    v=bytes([length%251])*length
                    assert q('SET',key,v)==b'+OK'
                    assert q('GET',key)==v
                    obs=stats(q)
                    assert obs[:2]==[1,k+length] and obs[1]<=obs[2]<=obs[3],(a,length,k,obs)
                    n+=1
                assert q('SET',key,b'held')==b'+OK'
                assert q('CONFIG','SET','maxmemory',1)==b'+OK'
                before=stats(q)
                assert q('SET',key,b'+bad').startswith(b'-OOM')
                assert q('GET',key)==b'held'
                assert stats(q)[:2]==before[:2]
                assert q('CONFIG','SET','maxmemory',0)==b'+OK'
                assert q('GETDEL',key)==b'held'
                final=stats(q)
                assert final[:2]==init[:2]
                print(json.dumps(dict(arm=a,initial=init,final=final,transitions=n,charged_key=k,oom_rejected=True)))
        finally:
            s.terminate()
            s.wait(5)
