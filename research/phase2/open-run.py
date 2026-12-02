"""Reuse the #75 bounded producer/FIFO client against unchanged production servers."""
import fcntl,itertools,json,os,subprocess,tempfile,time
from pathlib import Path
from run import ROOT,HERE,environment,launch,sha

def memory(pid):
    try:
        x=Path(f'/proc/{pid}/smaps_rollup').read_text()
        return [next(int(l.split()[1]) for l in x.splitlines() if l.startswith(k)) for k in ['Rss:','Pss:']]
    except (OSError,StopIteration):return [0,0]

def main():
    out=Path('/root/phase2-network-open');out.mkdir(exist_ok=False)
    lock=open('/tmp/nazo-phase2-93.lock','w');fcntl.flock(lock,fcntl.LOCK_EX)
    cpus=sorted(os.sched_getaffinity(0));(out/'environment.json').write_text(json.dumps(environment(),indent=2))
    os.sched_setaffinity(0,{cpus[-1]})
    exe=HERE/'harness/target/release/phase2-open';orders=list(itertools.permutations(['nazo-wire','redis','valkey']))
    cells=[('read',60000),('read',160000),('read',260000),('mix',160000)]
    plan={'elf':sha(exe),'driver':sha(__file__),'cpus':cpus,'server':cpus[4],'producer':cpus[5],'workers':cpus[:4],
      'cells':cells,'duration_ms':2500,'rounds':6,'queue_per_worker':8192,'orders':orders,'initial_queue':'empty; no warmup carryover',
      'scope':'full producer CPU charged; fixed scheduled demand, drop on full, drain all admitted; 1ms first-event threshold'}
    (out/'plan.json').write_text(json.dumps(plan,indent=2))
    with (out/'rounds.jsonl').open('x',buffering=1) as log:
        for rep in range(6):
            for cid,(work,rate) in enumerate(cells):
                for arm in orders[(rep+cid)%6]:
                    with tempfile.TemporaryDirectory(dir=out) as tmp:
                        server,slog,port,receipt=launch(arm,'memory',cpus,Path(tmp))
                        cmd=[str(exe),f'127.0.0.1:{port}',str(server.pid),work,'64',str(rate),'2500',str(cpus[5]),','.join(map(str,cpus[:4])),str(938100+rep)]
                        peaks=[0,0];components=[[0,0],[0,0]]
                        try:
                            with tempfile.TemporaryFile() as stdout,tempfile.TemporaryFile() as stderr:
                                p=subprocess.Popen(cmd,stdout=stdout,stderr=stderr);begin=time.monotonic()
                                while p.poll() is None:
                                    a,b=memory(p.pid),memory(server.pid)
                                    for j,x in enumerate([a,b]): components[j]=[max(x[i],components[j][i]) for i in range(2)]
                                    peaks=[max(peaks[i],a[i]+b[i]) for i in range(2)]
                                    if time.monotonic()-begin>35:p.kill();p.wait();raise RuntimeError('open client timeout')
                                    time.sleep(.025)
                                stdout.seek(0);stderr.seek(0)
                                row={'repeat':rep,'arm':arm,'cell':[work,rate],'command':cmd,'launch':receipt,'exit':p.returncode,'peak_rss_kib':peaks[0],'peak_pss_kib':peaks[1],'component_peak_client_server_kib':components}
                                if p.returncode:row['error']=stderr.read().decode()[-3000:]
                                else:
                                    r=json.loads(stdout.read());assert r['completed']+r['dropped']==rate*2500//1000 and r['errors']==0 and r['oracle_keys']==8192
                                    row['result']=r
                                log.write(json.dumps(row)+'\n');print(rep,arm,work,rate,p.returncode,flush=True)
                                if p.returncode:raise RuntimeError(row['error'])
                        finally:
                            server.terminate();server.wait(timeout=5);slog.close()
if __name__=='__main__':main()
