"""Count real libc calls on the original binaries, no timing qualification."""
import os,sys,struct
from pathlib import Path
from tempfile import TemporaryFile
os.chdir('j1/tcp')
s=Path('run.py').read_text().split("if __name__=='__main__':")[0]
s=s.replace('fds=()','''f=ctx.enter_context(TemporaryFile())
        f.truncate(4096)
        fds=(f.fileno(),)
        env.update(LD_PRELOAD=str(P('../libhru.so').resolve()),H_PROFILE_FD=str(f.fileno()))''').replace(
"st=sched()", "os.pwrite(f.fileno(),bytes(4096),0);st=sched()").replace(
"end=memory(s.pid)", "counts=struct.unpack('10Q',os.pread(f.fileno(),80,0));end=memory(s.pid)").replace("steal_ticks=steal", "steal_ticks=steal,events=counts")
exec(s)
for i in (0,1,2,3,4,5,6):
    op,p,n,size,blocks=panel[i]
    for arm in sys.argv[1:]:
        run(arm,(op,p,n,size,max(2,blocks//4)),0)
