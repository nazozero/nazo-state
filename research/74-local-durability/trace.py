from pathlib import Path
import ctypes,errno,fcntl,json,os,re,shutil,subprocess,sys,tempfile
D=Path(__file__).resolve().parent
site=int(sys.argv[1]);root=Path(sys.argv[2]).resolve()
cores,aux={1:("362,364,366,368","361"),2:("254,256,258,260","253")}[site]
p=subprocess.run(['findmnt','-T',str(root),'-n','-o','FSTYPE,MAJ:MIN'],check=True,capture_output=True,text=True)
rows={'site':site,'uname':os.uname().release,'fstype':p.stdout.strip(),'affinity_count':len(os.sched_getaffinity(0)),
      'cpu_quota_us':Path('/sys/fs/cgroup/cpu/cpu.cfs_quota_us').read_text().strip(),
      'cpu_period_us':Path('/sys/fs/cgroup/cpu/cpu.cfs_period_us').read_text().strip(),
      'tracing_events':Path('/sys/kernel/tracing/events').exists()}
libc=ctypes.CDLL(None,use_errno=True)
class Perf(ctypes.Structure):
    _fields_=[('typ',ctypes.c_uint32),('size',ctypes.c_uint32),('config',ctypes.c_uint64),
               ('period',ctypes.c_uint64),('sample',ctypes.c_uint64),('read',ctypes.c_uint64),('flags',ctypes.c_uint64),
               ('reservation',ctypes.c_uint64*9)]
attr=Perf(0,ctypes.sizeof(Perf),0,0,0,0,(1<<5)|(1<<6))
fd=libc.syscall(298,ctypes.byref(attr),0,-1,-1,0)
if fd>=0: os.close(fd)
rows['hardware_cycles']=('open' if fd>=0 else errno.errorcode.get(ctypes.get_errno()))
(D/'env.json').write_text(json.dumps(rows,sort_keys=True)+'\n')
if shutil.which('strace') is None:
    print('TRACE_UNAVAILABLE: strace is absent; use ioprobe.py')
    sys.exit(0)
def elapsed(x):
    m=re.search(' <([0-9.]+)>$',x)
    return int(float(m[1])*1e9) if m else 0
samples=[]
with open('/tmp/nazo-state-round5-timing.lock','a') as lock,tempfile.TemporaryDirectory(dir=root,prefix='nazo74-trace-') as p:
    fcntl.flock(lock,fcntl.LOCK_EX)
    for arm in ['af3','local4']:
        path=Path(p)/arm
        t=Path(p)/(arm+'.strace')
        # Trace applies only to this tiny diagnostic, never to ranking runs.
        args=[str(D/'target/release/bench74'),'run',arm,str(path),'32','4096','4','128','0','','0','0','880',cores,aux]
        r=subprocess.run(['strace','-f','-y','-q','-T','-e','trace=fdatasync,fsync,pwrite64,rename,renameat,renameat2,fallocate',
                          '-o',str(t),*args],text=True,capture_output=True,timeout=30)
        if r.returncode:
            samples.append(dict(arm=arm,rc=r.returncode,stderr_tail=r.stderr[-300:]))
            continue
        v=json.loads(r.stdout)
        events=t.read_text().splitlines()
        sync=[x for x in events if 'fdatasync(' in x and str(path) in x]
        found={'candidate_pwrite':sum('pwrite64(' in x and str(path) in x for x in events),
               'path_fsync':sum('fsync(' in x and str(path) in x for x in events),
               'path_fdatasync_entry_total':len(sync),
               'trace_write_path':str(path.name),
               'trace_sum_inline_sync_ns':sum(map(elapsed,sync)),
               'fixed_ops':128,'initial_ops':32}
        if arm=='local4':
            found.update(data_fdatasync=sum('/data-' in x for x in sync),
                         witness_fdatasync=sum('/witness-' in x for x in sync),
                         actual_write_batches=v['after']['batches']-v['before']['batches'])
        samples.append(dict(arm=arm,**found))
(D/'trace.json').write_text(json.dumps(samples,sort_keys=True)+'\n')
print('TRACE_DONE')
