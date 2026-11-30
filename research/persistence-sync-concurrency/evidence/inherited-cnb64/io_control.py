"""Isolate sync concurrency on the campaign filesystem, outside all engines."""
import contextlib,csv,hashlib,json,os,random,statistics,struct,sys,threading,time
from pathlib import Path
D=Path(__file__).resolve().parent
sys.path.insert(0,str(D/'source/acceptance'))
from accept import lock
out=D/'io-control';out.mkdir(exist_ok=True)
cpus=(144,146,148,150);n=1024
def trial(rep,size,overlap):
 label=f'r{rep}-{size}-'+('parallel' if overlap else 'serial');p=out/label;p.mkdir()
 payloads=[[struct.pack('<QQ',i,j)+bytes([(i*17+j)%256])*(size-16) for j in range(n)] for i in range(4)]
 files=[p/f'lane-{i}' for i in range(4)]
 fds=[os.open(path,os.O_CREAT|os.O_EXCL|os.O_WRONLY|os.O_APPEND,0o600) for path in files]
 for fd in fds:os.fsync(fd)
 parent=os.open(p,os.O_RDONLY|os.O_DIRECTORY);os.fsync(parent);os.close(parent)
 locks=[threading.Lock() for _ in cpus];ready=threading.Barrier(5);go=threading.Barrier(5);results={};errors=[]
 def worker(i):
  try:
   os.sched_setaffinity(0,{cpus[i]});l=locks[i if overlap else 0];total=0;durations=[]
   ready.wait();go.wait()
   for payload in payloads[i]:
    before=time.monotonic_ns()
    with l:
     assert os.write(fds[i],payload)==size
     begin=time.monotonic_ns();os.fdatasync(fds[i]);total+=time.monotonic_ns()-begin
    durations.append(time.monotonic_ns()-before)
   results[i]=(time.monotonic_ns(),total,durations)
  except BaseException as exc:errors.append(repr(exc))
 ts=[threading.Thread(target=worker,args=(i,)) for i in range(4)]
 for t in ts:t.start()
 ready.wait();cpu=time.process_time_ns();start=time.monotonic_ns();go.wait()
 for t in ts:t.join()
 charge=time.process_time_ns()-cpu;assert not errors and len(results)==4
 dt=max(v[0] for v in results.values())-start;synctime=sum(v[1] for v in results.values());dur=sorted(x for _,_,xs in results.values() for x in xs)
 for fd in fds:os.close(fd)
 for i,path in enumerate(files):
  assert path.read_bytes()==b''.join(payloads[i])
  path.unlink()
 os.fsync((fd:=os.open(p,os.O_RDONLY|os.O_DIRECTORY)));os.close(fd)
 r=dict(rep=rep,payload=size,mode='parallel' if overlap else 'serial',operations=n*4,wall_ns=dt,ops_s=n*4e9/dt,cpu_ns_op=charge/(n*4),mean_sync_in_flight=synctime/dt,p95_ns=dur[(len(dur)*95+99)//100-1],p99_ns=dur[(len(dur)*99+99)//100-1],p999_ns=None,checked_full_files=4)
 (p/'result.json').write_text(json.dumps(r));return r
rows=[];order=[(rep,size,overlap) for rep in range(5) for size in (64,4096) for overlap in (False,True)]
random.Random(0x64FD).shuffle(order)
for spec in order:
 with lock():rec=trial(*spec)
 rows.append(rec);print(spec,round(rec['ops_s']),flush=True)
with (out/'io.csv').open('x',newline='') as f:
 w=csv.DictWriter(f,fieldnames=list(rows[0]));w.writeheader();w.writerows(rows)
print('IO_CONTROL_FINISHED')

