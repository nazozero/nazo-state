import fcntl,json,os,signal,subprocess,tempfile,time
from pathlib import Path
from run import HERE,launch,sha
out=Path('/root/phase2-network-io');out.mkdir(exist_ok=False)
cpus=sorted(os.sched_getaffinity(0));os.sched_setaffinity(0,{cpus[-1]})
lock=open('/tmp/nazo-phase2-93.lock','w');fcntl.flock(lock,fcntl.LOCK_EX)
exe=HERE/'harness/target/release/phase2-interface'
with (out/'receipts.jsonl').open('x',buffering=1) as log:
 for mode in ['sync','write']:
  for arm in ['nazo-wire','redis','valkey']:
   with tempfile.TemporaryDirectory(dir=out) as tmp:
    server,slog,port,receipt=launch(arm,mode,cpus,Path(tmp))
    trace_path=out/f'{arm}-{mode}.txt'
    with (out/f'{arm}-{mode}-attach.txt').open('w') as err:
     trace=subprocess.Popen(['strace','-f','-c','-e','trace=read,write,writev,fdatasync,fsync,sendto,recvfrom,epoll_wait,epoll_ctl','-p',str(server.pid),'-o',str(trace_path)],stderr=err)
     time.sleep(.15)
     cmd=[str(exe),arm,'replace','4','1024','4096','1024','0','uniform','78191',','.join(map(str,cpus[:4])),'256',f'127.0.0.1:{port}',str(server.pid)]
     try:
      r=subprocess.run(cmd,capture_output=True,text=True,timeout=120)
      row={'mode':mode,'arm':arm,'elf':sha(exe),'launch':receipt,'command':cmd,'exit':r.returncode,'stderr':r.stderr[-1000:]}
      if r.returncode==0:row['result']=json.loads(r.stdout)
     finally:
      if trace.poll() is None:trace.send_signal(signal.SIGINT)
      trace.wait(timeout=8);server.terminate();server.wait(timeout=5);slog.close()
     row['trace_exit']=trace.returncode;log.write(json.dumps(row)+'\n')
