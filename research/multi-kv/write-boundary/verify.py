#!/usr/bin/env python3
import hashlib
import json
import os
from pathlib import Path
import selectors
import signal
import subprocess
import sys
import zlib

exe, injector, dst = map(lambda x: Path(x).resolve(), sys.argv[1:])
dst.mkdir(exist_ok=False)
receipt = {'schema':'write-boundary-witness-v1', 'elf_sha256':hashlib.sha256(exe.read_bytes()).hexdigest(),
           'probe_sha256':hashlib.sha256(injector.read_bytes()).hexdigest(), 'cases':[]}

def run(*args, preload=False):
    env = os.environ.copy()
    if preload: env['LD_PRELOAD'] = str(injector)
    return subprocess.run([str(exe), *map(str,args)], env=env, text=True, capture_output=True, timeout=10, check=True)

def frames(path):
    data = (path/'state.wal').read_bytes()
    assert data[:8] == b'NZSTATE1'
    i=8; values=[]
    while len(data)-i>=20:
        length,inv,checksum = (int.from_bytes(data[a:b],'little') for a,b in ((i,i+8),(i+8,i+16),(i+16,i+20)))
        assert length ^ inv == (1<<64)-1
        chunk=data[i+20:i+20+length]
        if len(chunk)<length:break
        assert zlib.crc32(chunk)==checksum
        values.append(length)
        i+=20+length
    return {'complete_frames':len(values),'payload_lengths':values,'incomplete_tail_bytes':len(data)-i,'file_bytes':len(data)}

for op in ('mset','del'):
    for fault in ('loop-fault','cut','atomic-fault','loop-beyond','atomic-beyond'):
        path=dst/(op+'-'+fault)
        run('seed',path)
        prior=frames(path)
        assert prior['complete_frames']==2
        if fault=='cut':
            with subprocess.Popen([str(exe),'cut',str(path),op],stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True) as child:
                with selectors.DefaultSelector() as selector:
                    selector.register(child.stdout,selectors.EVENT_READ)
                    ready=selector.select(timeout=10)
                    if not ready:
                        child.kill()
                        raise RuntimeError('cut marker missing')
                    witness=child.stdout.readline().strip()
                assert witness=='BETWEEN_KEYS'
                child.kill()
                assert child.wait(timeout=10)==-signal.SIGKILL
            outcome='SIGKILL before next key / no command ACK'
            stats=None
        else:
            proc=run(fault,path,op,preload=True)
            outcome=proc.stdout.strip()
            stats=json.loads(proc.stderr)
        before=frames(path)
        got=run('read',path).stdout.splitlines()
        after=frames(path)
        old=['old-a','old-b']
        new=['new-a','new-b'] if op=='mset' else ['-','-']
        if fault in ('loop-fault','cut'):
            assert got==[new[0],old[1]]
            assert before['complete_frames']==after['complete_frames']==3
            assert before['incomplete_tail_bytes']==after['incomplete_tail_bytes']==0
            if stats:
                assert outcome=='ERR 28'
                assert list(stats.values())==[3,1,1]
        elif fault=='atomic-fault':
            assert got==old and outcome=='ERR 28'
            assert before['complete_frames']==after['complete_frames']==2
            assert before['incomplete_tail_bytes']==20 and after['incomplete_tail_bytes']==0
            assert list(stats.values())==[2,1,0]
        else:
            assert got==new and outcome=='OK'
            expected=1 if fault=='atomic-beyond' else 2
            assert before['complete_frames']==after['complete_frames']==2+expected
            assert before['incomplete_tail_bytes']==after['incomplete_tail_bytes']==0
            assert list(stats.values())==[2*expected,0,expected]
        receipt['cases'].append(dict(op=op,fault=fault,outcome=outcome,probe=stats,
                                     after_write=before,after_reopen=after,recovered=got))
dup=dst/'duplicate-case'
assert run('duplicates',dup).stdout.strip()=='duplicate=false-admission'
receipt['duplicate_callback_suppressed_in_memory_and_sync']=True
receipt['expired_delete_evidence']=[]
for mode in ('expired-keep','expired-delete'):
    path=dst/mode
    resident=int(run(mode,path).stdout)
    stats=frames(path)
    old_logs=1 if mode=='expired-keep' else 2
    assert resident==2-old_logs
    assert stats['complete_frames']==old_logs and stats['incomplete_tail_bytes']==0
    assert run('read',path).stdout.splitlines()==['-','-']
    receipt['expired_delete_evidence'].append(dict(mode=mode,reply_count=0,resident=resident,wal=stats))

(dst/'result.json').write_text(json.dumps(receipt,indent=2)+'\n')
print('passed',len(receipt['cases']),'failure/positive paths plus duplicate admission')

