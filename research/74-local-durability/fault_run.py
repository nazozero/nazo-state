from pathlib import Path
import fcntl,json,os,subprocess,sys,tempfile
D=Path(__file__).resolve().parent
site=int(sys.argv[1]); root=Path(sys.argv[2]).resolve()
spec={
 1: ('data fdatasync injection before syscall', 0, 'recovered 1'),
 2: ('data fdatasync successful then EIO', 0, 'recovered 1'),
 3: ('witness pwrite prefix then EIO', 0, 'InvalidData'),
 4: ('witness fdatasync successful then EIO', 0, 'recovered 2'),
 5: ('killed after data fdatasync', -9, 'recovered 1'),
 6: ('killed after full witness write before fdatasync', -9, 'recovered 2'),
 7: ('killed after witness fdatasync', -9, 'recovered 2'),
 8: ('killed after short witness prefix forced durable', -9, 'InvalidData'),
 20: ('killed before checkpoint rename', -9, 'recovered 1'),
 21: ('killed after checkpoint rename before directory fsync', -9, 'recovered 1'),
 22: ('checkpoint directory fsync EIO', 0, 'recovered 1'),
 23: ('killed after checkpoint directory fsync', -9, 'recovered 1'),
}
exe=D/'target/release/fault74'
with open('/tmp/nazo-state-round5-timing.lock','a') as l, open(D/'faults.jsonl','x') as out:
    fcntl.flock(l,fcntl.LOCK_EX)
    for m,(name,rc,expected) in spec.items():
        with tempfile.TemporaryDirectory(dir=root,prefix='nazo74-fault-') as temp:
            r=subprocess.run([exe,'once',temp,str(m)],env=os.environ|{'LD_PRELOAD':str(D/'fault.so')},text=True,capture_output=True,timeout=10)
            assert (r.returncode,r.stdout.splitlines()[0])==(rc,'ack 1'), (m,r)
            if rc==0:assert 'eio poisoned' in r.stdout,(m,r)
            observed=[]
            for phase in ['first','reclaim','after-reclaim'] if expected!='InvalidData' else ['first']:
                a=[exe,'read',temp]+(['reclaim'] if phase=='reclaim' else [])
                recv=subprocess.check_output(a,text=True,timeout=10).strip()
                assert expected in recv,(m,expected,recv)
                observed.append(recv)
            out.write(json.dumps(dict(site=site,case=name,mode=m,rc=r.returncode,observed=observed,acked=1))+'\n')
            out.flush()
print('FAULTS_DONE',site)
