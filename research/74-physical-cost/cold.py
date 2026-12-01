from pathlib import Path
import ctypes,fcntl,hashlib,json,os,subprocess,time
D=Path(__file__).resolve().parent
root=D/'cold';root.mkdir(exist_ok=False)
exe=D/'target/release/bench74'
os.sched_setaffinity(0,{255})
libc=ctypes.CDLL(None,use_errno=True)
libc.mmap.restype=ctypes.c_void_p
libc.mmap.argtypes=[ctypes.c_void_p,ctypes.c_size_t,ctypes.c_int,ctypes.c_int,ctypes.c_int,ctypes.c_long]
libc.mincore.argtypes=[ctypes.c_void_p,ctypes.c_size_t,ctypes.POINTER(ctypes.c_ubyte)]
libc.munmap.argtypes=[ctypes.c_void_p,ctypes.c_size_t]
PAGE=os.sysconf('SC_PAGE_SIZE')
def pagecache(file,evict):
    fd=os.open(file,os.O_RDONLY)
    try:
        size=os.fstat(fd).st_size
        if evict:os.posix_fadvise(fd,0,0,os.POSIX_FADV_DONTNEED)
        if size==0:return [0,0]
        ptr=libc.mmap(None,size,1,2,fd,0)
        assert ptr!=ctypes.c_void_p(-1).value
        n=(size+PAGE-1)//PAGE
        try:
            pages=(ctypes.c_ubyte*n)()
            assert libc.mincore(ptr,size,pages)==0
            return [n,sum(1 for x in pages if x&1)]
        finally:assert libc.munmap(ptr,size)==0
    finally:os.close(fd)
def resident(path,evict):
    rows=[pagecache(p,evict) for p in path.rglob('*') if p.is_file()]
    return list(map(sum,zip(*rows)))
def wrapped(args):
    with subprocess.Popen(args,stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True) as p:
        rss=[];pss=[]
        while p.poll() is None:
            try:
                a={}
                for l in Path(f'/proc/{p.pid}/smaps_rollup').read_text().splitlines()[1:]:
                    k,_,v=l.partition(':')
                    if k in ('Rss','Pss'):a[k]=int(v.split()[0])
                if 'Rss'in a:rss.append(a['Rss'])
                if 'Pss'in a:pss.append(a['Pss'])
            except (ProcessLookupError,FileNotFoundError,PermissionError):pass
            time.sleep(.005)
        out,err=p.communicate(timeout=10)
        assert p.returncode==0,err
        return json.loads(out),[max(rss,default=None),max(pss,default=None),len(pss)]
with (D/'cold.jsonl').open('x') as out,open('/tmp/nazo-state-round5-timing.lock','a') as lk:
    for rep in range(3):
        for e in (('shadow','af3') if rep%2==0 else ('af3','shadow')):
            x=root/f'{e}-{rep}';x.mkdir()
            def argv(mode):
                return [str(exe),mode,e,str(x),'256','4096','4','8192','0','-','0','3',str(0x7400+rep),'254,256,258,260','253']
            fcntl.flock(lk,fcntl.LOCK_EX)
            t=json.loads(subprocess.check_output(argv('run'),timeout=50))
            assert t['verified_keys']==256
            seed=json.dumps(t['versions'],separators=(',',':'))
            before=resident(x,False)
            warm,wm=wrapped(argv('read')+[seed])
            after=resident(x,True)
            cold,cm=wrapped(argv('read')+[seed])
            fcntl.flock(lk,fcntl.LOCK_UN)
            assert warm['verified_keys']==cold['verified_keys']==256
            j={'site':2,'engine':e,'rep':rep,'writes':8192,'init_ops':1024,'pages_before':before,
               'pages_after_fadvise':after,'warm':warm,'cold':cold,'warm_sampled_rss_pss':wm,'cold_sampled_rss_pss':cm,
               'cold_qualified_zero_resident':after[1]==0,'elf':hashlib.file_digest(exe.open('rb'),'sha256').hexdigest(),'errors':0}
            out.write(json.dumps(j,separators=(',',':'))+'\n');out.flush()
            print('COLD',e,rep,before,after,round(warm['open_ns']/1e6,3),round(cold['open_ns']/1e6,3),flush=True)
print('COLD_DONE',flush=True)

