"""Call counts only. Injected syscall time is never compared."""
import os,sys,struct,tempfile,subprocess as sp,pathlib,json
events='--events' in sys.argv
for name in (('main','latest','joined','stack') if events else ('main','pr','combo')):
    for op in ('get','set','mget','mix','ping','miss'):
        with tempfile.TemporaryFile() as f:
            f.truncate(4096)
            counts=lambda:struct.unpack('9Q' if events else '3Q',os.pread(f.fileno(),72 if events else 24,0))
            s=sp.Popen(['bin/'+name,'127.0.0.1:0','128'],stdout=sp.PIPE,text=True,env=dict(os.environ,LD_PRELOAD=str(pathlib.Path('libevents.so' if events else 'libclock.so').absolute()),H_PROFILE_FD=str(f.fileno())),pass_fds=(f.fileno(),),preexec_fn=lambda:os.sched_setaffinity(0,{32,34,36,38}))
            try:
                addr=s.stdout.readline().strip()
                with sp.Popen(['./client',addr,op,'16','4','1600','64'],stdin=sp.PIPE,stdout=sp.PIPE,text=True,preexec_fn=lambda:os.sched_setaffinity(0,{40,42,44,46})) as c:
                    assert c.stdout.readline().strip()=='ready'
                    a=counts()
                    c.stdin.write('go\n');c.stdin.flush()
                    assert int(c.stdout.readline())>0
                    b=counts()
                    c.communicate('check\n',timeout=8)
                    assert c.returncode==0
                    print(json.dumps(dict(arm=name,op=op,work=102400,calls=[y-x for x,y in zip(a,b)])),flush=True)
            finally:
                s.terminate()
                s.wait(timeout=5)
