"""Three released executables, rotated in each cell; exact scheduled arrival traces."""
import argparse, csv, fcntl, gzip, hashlib, json, os, platform, resource, statistics, struct, subprocess, tempfile, time
from pathlib import Path

p=argparse.ArgumentParser(description=__doc__)
p.add_argument("bin",type=Path)
p.add_argument("work",type=Path)
p.add_argument("output",type=Path)
p.add_argument("--reps",type=int,default=4)
a=p.parse_args()
a.bin=a.bin.resolve()
a.work.mkdir(exist_ok=True,parents=True)
a.output.mkdir(exist_ok=True,parents=True)
arms=["production","encoder","local"]
cells=[("read-only",8000),("mixed",3408),("mixed",8000)]
def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()
def quant(values,q):
    return sorted(values)[(len(values)*q+999)//1000-1]
def run():
    manifest=dict(elf={k:digest(a.bin/k) for k in arms},affinity=sorted(os.sched_getaffinity(0)),
                  filesystem=subprocess.check_output(["stat","-f","-c","%T",a.work],text=True).strip(),
                  kernel=platform.uname()._asdict(),rust="1.100.0",reps=a.reps,ops=4096,
                  cpu_quota=(Path("/sys/fs/cgroup/cpu.max").read_text().strip() if Path("/sys/fs/cgroup/cpu.max").exists() else None),cases=cells)
    (a.output/"method.json").write_text(json.dumps(manifest,indent=2)+"\n")
    with (a.output/"performance.csv").open("w",newline="") as table, gzip.open(a.output/"open-events.bin.gz","wb") as trace, (a.output/"checkpoint-windows.csv").open("w",newline="") as spans:
        sw=csv.writer(spans); sw.writerow(["case","rate","rep","arm","checkpoint","start_ns","end_ns"])
        writer=None
        # Each row consumes exactly 4,096 little-endian (sent,begin,end) u64 triples, in scheduled order.
        for rep in range(a.reps):
            for ci,(case,rate) in enumerate(cells):
                shift=(rep+ci)%len(arms)
                ordered=arms[shift:]+arms[:shift]
                if rep%2: ordered=ordered[::-1]
                for arm in ordered:
                    with tempfile.TemporaryDirectory(dir=a.work) as root:
                        root=Path(root); phase=root/"phase.csv"; db=root/"db"
                        load_start=os.getloadavg()[0]; start=time.monotonic_ns()
                        pr=subprocess.Popen([a.bin/arm,db,case,phase],env=dict(os.environ,S49_RATE=str(rate)),stderr=subprocess.PIPE)
                        _,status,usage=os.wait4(pr.pid,0)
                        pr.returncode=os.waitstatus_to_exitcode(status)
                        elapsed=time.monotonic_ns()-start
                        assert pr.returncode==0,(case,arm,pr.stderr.read())
                        raw=phase.with_suffix(".events").read_bytes()
                        times=list(struct.iter_unpack("<QQQ",raw))
                        assert len(times)==4096
                        trace.write(raw)
                        period=10**9//rate
                        row=dict(case=case,rate=rate,rep=rep+1,arm=arm,completed=len(times),
                            on_time=sum(e<=len(times)*period for s,b,e in times),
                            drain_ns=max(e for _,_,e in times),process_wall_ns=elapsed,
                            process_cpu_ns=round((usage.ru_utime+usage.ru_stime)*1e9),
                            host_loadavg_1m_start=load_start,host_loadavg_1m_end=os.getloadavg()[0],peak_rss_kib=usage.ru_maxrss,process_fs_output_blocks=usage.ru_oublock)
                        wcpu,mcpu=map(int,phase.with_suffix(".roles").read_text().split())
                        row.update(worker_cpu_ns=wcpu,maintenance_cpu_ns=mcpu)
                        windows=list(csv.DictReader(phase.with_suffix(".spans.csv").open()))
                        assert len(windows)==6
                        cuts=[(int(w["start_ns"]),int(w["end_ns"])) for w in windows]
                        row["sent_in_checkpoint"]=sum(any(x<=s<y for x,y in cuts) for s,b,e in times)
                        for no,(x,y) in enumerate(cuts): sw.writerow([case,rate,rep+1,arm,no,x,y])
                        for k,seq in {"response":[e-i*period for i,(_,_,e) in enumerate(times)],
                                      "sender":[s-i*period for i,(s,_,_) in enumerate(times)],
                                      "queue":[b-s for s,b,_ in times],
                                      "api":[e-b for s,b,e in times],
                                      "read_api":[e-b for i,(_,b,e) in enumerate(times) if case=="read-only" or i%13],
                                      "write_api":[e-b for i,(_,b,e) in enumerate(times) if case=="mixed" and i%13==0]}.items():
                            for q in (950,990,999): row[f"{k}_p{q}_ns"]=quant(seq,q) if seq else ""
                        stages=list(csv.DictReader(phase.open()))
                        for name in ["seed","checkpoint","reopen","verify","open_window"]:
                            block=[r for r in stages if r["phase"]==name]
                            row[name+"_wall_ns"]=sum(int(r["wall_ns"]) for r in block)
                            row[name+"_cpu_ns"]=sum(int(r["cpu_ns"]) for r in block)
                        row["final_wal_bytes"]=(db/"state.wal").stat().st_size
                        row["final_alloc_bytes"]=(db/"state.wal").stat().st_blocks*512
                        if writer is None:
                            writer=csv.DictWriter(table,fieldnames=list(row)); writer.writeheader()
                        writer.writerow(row); table.flush(); spans.flush()
with open("/tmp/nazo-state-round5-timing.lock","a") as lock:
    fcntl.flock(lock,fcntl.LOCK_EX)
    run()
