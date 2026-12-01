from pathlib import Path
import fcntl,json,subprocess,tempfile
from run import SITE,ROOT,D,LOCK,cmd,env

with open(LOCK,'a') as lock,open(D/'faults.jsonl','x') as out:
    fcntl.flock(lock,fcntl.LOCK_EX)
    for mode in ('vector','dsync'):
        for action in ('pre-eio','short-header','short-payload','short-eio','post-eio','post-kill','corrupt-complete'):
            with tempfile.TemporaryDirectory(dir=ROOT,prefix='nazo-commit-fault-') as p:
                wal=Path(p)/'lane-0'/'state.wal'
                args=lambda op:cmd(p,method=op,workers=1,size=64)
                assert subprocess.check_output(args('seed'),env=env(mode),text=True).strip()=='ack 1'
                previous=wal.read_bytes()
                if action=='corrupt-complete':
                    assert subprocess.check_output(args('update'),env=env(mode),text=True).strip()=='ack 2'
                    b=bytearray(wal.read_bytes());b[-5]^=1;wal.write_bytes(b)
                    trial=None
                else:
                    e=env(mode)|{'LD_PRELOAD':str(D/'probe.so'),'NAZO_VECTOR_FAULT':action}
                    trial=subprocess.run(args('update'),env=e,text=True,capture_output=True,timeout=10)
                    assert trial.returncode and 'ack 2' not in trial.stdout,(action,trial)
                    if action=='post-kill':assert trial.returncode==-9
                    elif action in ('short-header','short-payload'):assert 'partially written vectored' in trial.stderr,trial.stderr
                    else:assert 'Input/output error' in trial.stderr,trial.stderr
                    now=wal.read_bytes()
                    if action=='short-header': assert now.startswith(previous) and len(now)==len(previous)+7
                    elif action in ('short-payload','short-eio'): assert now.startswith(previous) and len(now)==len(previous)+27
                before=wal.read_bytes()
                text=subprocess.check_output(args('inspect'),env=env(mode),text=True).strip()
                if action=='corrupt-complete':
                    assert text.startswith('InvalidData:') and wal.read_bytes()==before
                elif action.startswith('post'):assert text=='recovered 2'
                else:assert text=='recovered 1' and wal.read_bytes()==previous
                out.write(json.dumps(dict(site=SITE,mode=mode,action=action,result=text,wal_bytes=len(before),rc=trial.returncode if trial else 0))+'\n')
                out.flush()
print('FAULT_DONE')
