#!/usr/bin/env python3
"""Physical original-frame counterexample; grouped journal arm is deliberately NOT a valid service candidate."""
import argparse, hashlib, json, os, struct, subprocess, sys, tempfile, time, zlib
from pathlib import Path
sys.path.insert(0,str(Path(__file__).resolve().parent.parent/'round79'))
from regress79 import server,peer,command,batch,read,frame
def sha(b):return hashlib.sha256(b).hexdigest()
def frames(data):
    assert data[:8]==b'NZSTATE1';at=8;out=[]
    while at<len(data):
        n,inv,crc=struct.unpack('<QQI',data[at:at+20]);assert n==~inv&((1<<64)-1)
        payload=data[at+20:at+20+n];assert len(payload)==n and zlib.crc32(payload)==crc
        out.append(payload);at+=20+n
    return out
def readback(a,directory,keys):
    with server('nazo',a.binary,a.core,directory=directory,sync=True) as (addr,p),peer(addr) as c:
        return [repr(command(c,b'GET',k)) for k in keys]
def main():
    p=argparse.ArgumentParser()
    for name in ('binary','journal','preload','output'):p.add_argument('--'+name,type=Path,required=True)
    p.add_argument('--core',type=int,required=True);p.add_argument('--client',type=int,required=True)
    p.add_argument('--rounds',type=int,default=3);a=p.parse_args();os.sched_setaffinity(0,{a.client})
    with a.output.open('x') as out:
        def emit(row):print(json.dumps(row),file=out,flush=True)
        for rep in range(a.rounds):
            for case in ('same','independent'):
                cmds=[(b'INCR',b'x'),(b'INCR',b'x')] if case=='same' else [(b'SET',b'first',b'yes'),(b'SET',b'suffix',b'bad')]
                keys=[b'x'] if case=='same' else [b'first',b'suffix']
                with tempfile.TemporaryDirectory() as tmp:
                    root=Path(tmp)
                    with server('nazo',a.binary,a.core,directory=root/'source',sync=True) as (addr,proc),peer(addr) as c:
                        replies=batch(c,cmds)
                    original=(root/'source/state.wal').read_bytes();payloads=frames(original);assert len(payloads)==2
                    paths=[]
                    for i,data in enumerate(payloads):
                        path=root/f'frame-{i}';path.write_bytes(data);paths.append(path)
                    image_hashes={}
                    for mode in ('serial','group'):
                        for fail in (False,True):
                            dest=root/f'{mode}-{fail}';gate=root/'gate';gate.touch();log=root/f'{mode}-{fail}.csv'
                            env=os.environ|dict(LD_PRELOAD=str(a.preload),NAZO80_GATE=str(gate),NAZO80_LOG=str(log))
                            if fail:env['NAZO80_FAIL']='1'
                            r=subprocess.run([a.journal,dest,mode,*paths],env=env,capture_output=True,text=True,check=True)
                            disk=(dest/'state.wal').read_bytes();image_hashes[(mode,fail)]=sha(disk)
                            recovered=readback(a,dest,keys)
                            expected=["b'1'"] if case=='same' else ["b'yes'",'None']
                            expected_success=["b'2'"] if case=='same' else ["b'yes'","b'bad'"]
                            assert recovered==(expected if mode=='serial' and fail else expected_success)
                            assert ('Err' in r.stdout)==fail
                            spans=[list(map(int,l.split(','))) for l in log.read_text().splitlines()]
                            assert len(spans)==(2 if mode=='serial' and not fail else 1)
                            assert all(s[3]==0 and s[4]==(-1 if fail else 0) for s in spans)
                            emit(dict(panel='original_frames',rep=rep,case=case,mode=mode,fail_after_real_sync=fail,
                                original_payload_sha256=[sha(x) for x in payloads],wal_sha256=sha(disk),records=len(frames(disk)),
                                syncs=len(spans),sync_spans=spans,recovered=recovered,required_after_first_failure=expected,
                                respects_suffix_contract=(not fail or recovered==expected),tool_stdout=r.stdout.strip(),
                                scope='physical journal control; no service batching implementation'))
                    assert image_hashes[('group',False)]==image_hashes[('group',True)]==sha(original)
                    # Actual corrected service: same two commands were already in one sendall.
                    gate=root/'service-gate';log=root/'service.csv'
                    env=os.environ|dict(LD_PRELOAD=str(a.preload),NAZO80_GATE=str(gate),NAZO80_LOG=str(log),NAZO80_FAIL='1')
                    with server('nazo',a.binary,a.core,directory=root/'real',sync=True,env=env) as (addr,proc),peer(addr) as c:
                        gate.touch();c[0].sendall(b''.join(frame(*x) for x in cmds))
                        reply=read(c[1]);assert reply.startswith(b'-MISCONF');assert c[1].read(1)==b''
                        proc.kill();proc.wait()
                    recovered=readback(a,root/'real',keys);assert recovered==expected
                    emit(dict(panel='service_failure',rep=rep,case=case,reply=repr(reply),eof=True,recovered=recovered,
                        syncs=len(log.read_text().splitlines()),suffix_absent=True,correct=True))
            with tempfile.TemporaryDirectory() as tmp:
                root=Path(tmp);gate=root/'gate';log=root/'sync.csv'
                env=os.environ|dict(LD_PRELOAD=str(a.preload),NAZO80_GATE=str(gate),NAZO80_LOG=str(log),NAZO80_DELAY_US='50000')
                with server('nazo',a.binary,a.core,directory=root/'db',sync=True,env=env) as (addr,proc),peer(addr) as c:
                    gate.touch()
                    replies=batch(c,[(b'SET',b'ttl',b'v',b'PX',b'20'),(b'PERSIST',b'ttl'),(b'GET',b'ttl')])
                    assert replies==[b'+OK\r\n',0,None],replies
                recovered=readback(a,root/'db',[b'ttl']);assert recovered==['None']
                emit(dict(panel='ttl_boundary',rep=rep,ttl_ms=20,delay_before_real_sync_us=50000,replies=repr(replies),
                    syncs=len(log.read_text().splitlines()),recovered=recovered,correct=True))
    print('physical boundary controls complete')
if __name__=='__main__':main()

