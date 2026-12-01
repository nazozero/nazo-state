#!/usr/bin/env python3
import argparse, concurrent.futures, contextlib, fcntl, hashlib, importlib.util, json, os, socket, tempfile, threading, time
from pathlib import Path
spec=importlib.util.spec_from_file_location('s78',Path(__file__).with_name('study78.py'))
s=importlib.util.module_from_spec(spec);spec.loader.exec_module(s);r=s.r

def controlled(args,arm,rep,fail):
    with tempfile.TemporaryDirectory(prefix='nazo78-gate-') as tmp:
        root=Path(tmp);gate=root/'gate';release=root/'release';entered=root/'entered';log=root/'sync.csv'
        env=s.env_for(arm,args)|dict(LD_PRELOAD=str(args.preload),NAZO78_GATE=str(gate),NAZO78_RELEASE=str(release),NAZO78_ENTERED=str(entered),NAZO78_LOG=str(log),NAZO78_FAIL_AT=str(fail))
        with r.server('nazo',args.candidate,args.core,512,directory=root/'db',sync=True,env=env) as (addr,proc):
            with r.connection(addr) as c:
                for i in range(32):assert r.command(c,b'SET',f'cold:{i}'.encode(),b'v')==b'+OK\r\n'
            results={};errors=[]
            def client(name,commands):
                try:
                    with r.connection(addr) as c:
                        start=time.monotonic_ns();c[0].sendall(b''.join(r.frame(*cmd) for cmd in commands))
                        replies=[]
                        for _ in commands:
                            try:reply=r.read(c[1])
                            except EOFError:break
                            replies.append([repr(reply),time.monotonic_ns()])
                        results[name]=dict(start=start,replies=replies)
                except BaseException as e:errors.append((name,repr(e)))
            gate.touch()
            first=threading.Thread(target=client,args=('writer',[(b'SET',b'busy',b'1'),(b'INCR',b'busy'),(b'GET',b'busy')]))
            first.start();deadline=time.monotonic()+5
            while not entered.exists():
                assert time.monotonic()<deadline;time.sleep(.001)
            other=[threading.Thread(target=client,args=('same',[(b'GET',b'busy')]))]
            other += [threading.Thread(target=client,args=(f'cold:{i}',[(b'GET',f'cold:{i}'.encode())])) for i in range(32)]
            other += [threading.Thread(target=client,args=('ping',[(b'PING',)]))]
            writers=[threading.Thread(target=client,args=(f'write:{i}',[(b'SET',f'independent:{i}'.encode(),b'ok'),(b'SET',f'after:{i}'.encode(),b'later')])) for i in range(3)]
            if args.saturate:
                for t in writers:t.start()
                time.sleep(.02)
            other += writers
            for t in other:
                if not args.saturate or t not in writers:t.start()
            time.sleep(.25)
            cutoff=time.monotonic_ns()
            before=list(results)
            assert 'writer' not in before and 'same' not in before
            release.touch()
            for t in [first,*other]:t.join(15);assert not t.is_alive()
            assert not errors,errors
            gate.unlink()
            spans=[list(map(int,line.split(','))) for line in log.read_text().splitlines()]
            first_end=next(x[3] for x in spans if x[0]==1)
            assert all(stamp>=first_end for name,row in results.items() if name=='writer' or name.startswith('write:') for reply,stamp in row['replies'])
            if not fail:
                assert [a for a,b in results['writer']['replies']]==["b'+OK\\r\\n'","2","b'2'"]
                assert results['same']['replies'][0][0] in ("b'1'","b'2'")
            else:assert any('MISCONF' in reply for row in results.values() for reply,t in row['replies'])
        # Restart the actual core journal. Check each acknowledged key. An
        # unacknowledged complete record is allowed to survive a failed batch.
        with r.server('nazo',args.candidate,args.core,512,directory=root/'db',sync=True) as (addr,proc),r.connection(addr) as c:
            for i in range(3):
                replies=results[f'write:{i}']['replies']
                if replies and replies[0][0]=="b'+OK\\r\\n'":assert r.command(c,b'GET',f'independent:{i}'.encode())==b'ok'
                if len(replies)>1 and replies[1][0]=="b'+OK\\r\\n'":assert r.command(c,b'GET',f'after:{i}'.encode())==b'later'
                if replies and 'MISCONF' in replies[0][0]:assert r.command(c,b'GET',f'after:{i}'.encode()) is None
            recovered=repr(r.command(c,b'GET',b'busy'))
        return dict(panel='gate',arm=arm,rep=rep,fail_at=fail,saturated_first=args.saturate,held_until_ns=cutoff,before_release=before,
            independent_reads_before_release=sum(x.startswith('cold:') for x in before),results=results,sync=spans,recovered_busy=recovered,correct=True)

def semantic(args):
    with r.server('nazo',args.candidate,args.core,512,sync=True) as (addr,proc):
        # True half-close keeps all complete pipelined commands and replies.
        with r.connection(addr) as c:
            c[0].sendall(r.frame(b'INCR',b'half')*64);c[0].shutdown(socket.SHUT_WR)
            assert [r.read(c[1]) for _ in range(64)]==list(range(1,65));assert c[1].read(1)==b''
        # Non-overlapping successful same-key replies must be strictly increasing
        # per connection; the global result permutation is checked by batch panel.
        with r.connection(addr) as c:
            assert r.command(c,b'SET',b'ttl',b'v')==b'+OK\r\n'
        failures=[]
        with r.connection(addr) as bad,r.connection(addr) as control:
            bad[0].sendall(b'*3\r\n$3\r\nSET\r\n$3\r\nbad\r\n$524289\r\n'+r.frame(b'SET',b'after-protocol',b'bad'))
            assert r.read(bad[1]).startswith(b'-ERR Protocol')
            assert bad[1].read(1)==b''
            assert r.command(control,b'GET',b'after-protocol') is None
        for wave in range(24):
            barrier=threading.Barrier(5);out=[]
            def ttl(i):
                try:
                    with r.connection(addr) as c:
                        barrier.wait();out.append(r.command(c,b'PEXPIRE',b'ttl',b'60000',b'NX'))
                except BaseException as e:failures.append(repr(e))
            with r.connection(addr) as c:r.command(c,b'PERSIST',b'ttl')
            threads=[threading.Thread(target=ttl,args=(i,)) for i in range(4)]
            for t in threads:t.start()
            barrier.wait()
            for t in threads:t.join()
            assert sorted(out)==[0,0,0,1]
        assert not failures
        # EXISTS repeats the same key: one command must observe either 0 or 63,
        # never a mixture caused by a concurrent service write between its reads.
        seen=[]
        def toggle():
            try:
                with r.connection(addr) as c:
                    for _ in range(128):
                        assert r.command(c,b'SET',b'exists-atomic',b'1')==b'+OK\r\n'
                        assert r.command(c,b'DEL',b'exists-atomic')==1
            except BaseException as e:failures.append(repr(e))
        writer=threading.Thread(target=toggle);writer.start()
        with r.connection(addr) as c:
            for _ in range(1024):seen.append(r.command(c,b'EXISTS',*([b'exists-atomic']*63)))
        writer.join();assert not failures;assert set(seen)<=set((0,63))
        # The original client and backpressure checks now run through Sync.
        import importlib.util
        spec=importlib.util.spec_from_file_location('check77',Path(__file__).resolve().parent.parent/'round77/check.py')
        c77=importlib.util.module_from_spec(spec);spec.loader.exec_module(c77)
        compat=c77.compatibility(addr,True)
        watch=c77.rejected_watch(addr,proc.pid)
        churn=c77.churn(addr,proc.pid)
        boundary=c77.boundary(addr,proc.pid)
        return dict(panel='semantic',half_close_ordered=64,conditional_nx_waves=24,exists_atomic_reads=len(seen),exists_returns=sorted(set(seen)),compat=compat,watch=watch,churn=churn,boundary=boundary,correct=True)

def main():
    p=argparse.ArgumentParser()
    p.add_argument('--candidate',type=Path,required=True);p.add_argument('--preload',type=Path,required=True)
    p.add_argument('--core',type=int,required=True);p.add_argument('--client',type=int,required=True)
    p.add_argument('--output',type=Path,required=True);p.add_argument('--panel',choices=['gate','semantic'],required=True)
    p.add_argument('--rounds',type=int,default=3);p.add_argument('--arms',default='inline,one,pool')
    p.add_argument('--saturate',action='store_true')
    args=p.parse_args();os.sched_setaffinity(0,{args.client})
    with open(r.LOCK,'a') as lock,args.output.open('x') as out:
        fcntl.flock(lock,fcntl.LOCK_EX)
        if args.panel=='semantic':print(json.dumps(semantic(args)|dict(binary_sha256=hashlib.sha256(args.candidate.read_bytes()).hexdigest())),file=out,flush=True)
        else:
            for rep in range(args.rounds):
                for arm in args.arms.split(','):
                    for fail in (0,2):
                        row=controlled(args,arm,rep,fail);print(json.dumps(row),file=out,flush=True)
                        print(arm,rep,fail,row['independent_reads_before_release'],flush=True)
if __name__=='__main__':main()
