"""Fixed-duration scheduler diagnostic, outside all windows. No engine selection."""
import multiprocessing as mp
import os, time

def probe(c):
    os.sched_setaffinity(0,[c])
    def read():
        with open('/proc/self/schedstat') as f: return list(map(int,f.read().split()))
    a=read()
    t=time.monotonic_ns()
    n=0
    while time.monotonic_ns()-t<300000000: n+=1
    b=read()
    print(c,n,*(y-x for x,y in zip(a,b)),flush=True)

if __name__=='__main__':
    ps=[mp.Process(target=probe,args=(i,)) for i in [30,32,34,36,38,40,42,44,168,170,172,174,176,178,180,182]]
    for p in ps:p.start()
    for p in ps:p.join()
