"""Reuse A f0afb579's unmodified driver with fixed batch caps, not a time race."""
import sys,os,signal,json,tempfile,struct,random,subprocess as sp
from pathlib import Path
from run import gate,cpu,C0
worksets={'get':131072,'set':131072,'mixed20':131072,'mixed50':131072,'nx_fail':131072,
          'queue8':16384,'queue8192':2048,'push':2048,'hash50':65536}
def run(arm,surface,op,r,scale,diag=False):
    n=max(100,int(worksets[op]*scale))
    actual='head-builtin' if arm=='aa' else arm
    b='bin/'+('native' if surface=='native' else 'commands')+'-'+actual
    env=dict(os.environ,VALUE_BYTES="32",KEYS="64",PIPELINE="16",BATCH_LIMIT=str(n),MIN_BATCHES=str(n))
    if surface=='request':env['COMMAND_API']='request'
    with tempfile.TemporaryFile() as fd, tempfile.TemporaryDirectory() as tmp:
        hist=Path(tmp)/'latency'
        env['HISTOGRAM']=str(hist)
        if diag:
            fd.truncate(4096)
            env.update(LD_PRELOAD=str(Path('libevents.so').resolve()),H_PROFILE_FD=str(fd.fileno()))
        with sp.Popen([b,'memory','-',op,'0'],stdin=sp.PIPE,stdout=sp.PIPE,stderr=sp.PIPE,text=True,
          preexec_fn=lambda:os.sched_setaffinity(0,{C0}),env=env,pass_fds=[fd.fileno()] if diag else []) as c:
            try:
                signal.alarm(50)
                assert json.loads(c.stdout.readline())==dict(phase='ready')
                if diag:os.pwrite(fd.fileno(),bytes(4096),0)
                ticks=cpu(c.pid)
                gate(c)
                assert json.loads(c.stdout.readline())==dict(phase='measured')
                ticks=cpu(c.pid)-ticks
                counts=struct.unpack('5Q',os.pread(fd.fileno(),40,0)) if diag else []
                mem={s.split(':')[0]:int(s.split()[1]) for s in Path(f'/proc/{c.pid}/smaps_rollup').read_text().splitlines()
                     if s.startswith(('Rss:', 'Pss:', 'Pss_Anon:'))}
                line,err=c.communicate('verify\n',timeout=20)
                assert c.returncode==0,err[:256]
                row=json.loads(line)
                assert row['final_state_verified'] and row['batches']==n and not row['budget_stopped']
                assert row['minimum_batches_met'] and not row['debug_assertions']
                bins = [tuple(map(int,line.split())) for line in hist.read_text().splitlines()]
                assert sum(v for _,v in bins)==n
                def percentile(p):
                    target = (p*n + 999)//1000
                    for ns,num in bins:
                        target-=num
                        if target<=0:return ns/1000
                    raise AssertionError('incomplete histogram')
                return dict(arm=arm,surface=surface,op=op,r=r,work=row['commands'],ns=round(row['seconds']*1e9),
                            qps=round(row['commands_per_second']),cpu=round(ticks/row['commands'],3),
                            pss=mem['Pss'],rss=mem['Rss'],anon=mem.get('Pss_Anon'),batches=n,
                            p50=row['p50_us'],p95=percentile(950),p99=row['p99_us'],p999=percentile(999),cli_bytes=row['request_bytes'],cpu_ns=ticks,**({'events':counts} if diag else {}))
            except BaseException:
                if c.poll() is None:c.kill()
                print(arm,surface,op,c.communicate()[1][:480],file=sys.stderr)
                raise
            finally:signal.alarm(0)

if __name__=='__main__':
    arms,surfs,rounds,scale,which=sys.argv[1:]
    arms=arms.split(',')
    rng=random.Random(158655)
    diag=scale=='events'
    scale=.25 if diag else float(scale)
    cases=[(s,op) for s in surfs.split(',') for op in (list(worksets) if which=='all' else which.split(','))]
    for r in range(int(rounds)):
        for s,op in rng.sample(cases,len(cases)):
            j=(r//2)%len(arms)
            order=arms[j:]+arms[:j]
            for arm in (order[::-1] if r%2 else order):
                print(json.dumps(run(arm,s,op,r,scale,diag),separators=(',',':')),flush=True)
