#!/usr/bin/env python3
"""Run the two continuous Memory arms, holding the same guest CPU allocation."""
from datetime import datetime,timezone,timedelta
import fcntl
import hashlib
import json
from pathlib import Path
import subprocess
import time

WORK=Path("/work/sustained86")
OUT=WORK/"out"
ELF=WORK/"target/release/sustained-ttl"
LOCK="/tmp/nazo-state-round5-timing.lock"
SOURCE="63c27c6d0ec4bc9d240355889f85066121b46ede"
KEVY="577732ec11ada98a0ddb3c6d2d27e1cb7b9fb40e5a9648a16a4587ced58fc5a4"


def sha(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f,"sha256").hexdigest()


def write(path,row):
    with path.open("a") as f:
        print(json.dumps(row,separators=(",",":")),file=f)


def utc():
    return datetime.now(timezone.utc)


def status(pid):
    p=Path("/proc")/str(pid)
    try:
        raw=(p/"stat").read_text()
        v=raw[raw.rfind(")")+1:].split()
        rows=(p/"status").read_text().splitlines()
        def get(k):
            return next(r.split(":",1)[1].strip() for r in rows if r.startswith(k+":"))
        return dict(pid=pid,state=v[0],proc_start_ticks=int(v[19]),cpu_ticks=int(v[11])+int(v[12]),
                    cpus=get("Cpus_allowed_list"),vmrss=get("VmRSS"),threads=get("Threads"))
    except (FileNotFoundError,StopIteration):
        return None


def plan():
    with (WORK/"source.tar").open("rb") as f:
        assert subprocess.check_output(["git","get-tar-commit-id"],text=True,stdin=f).strip()==SOURCE
    upstream=list(Path("/usr/local/cargo/registry/cache").glob("*/kevy-embedded-7.0.0.crate"))
    assert len(upstream)==1 and sha(upstream[0])==KEVY
    paths=["source.tar","build.sh","run.py","sustained.rs","src/Cargo.lock","src/acceptance/Cargo.lock",
           "src/acceptance/closed/kevy_reference.rs","src/acceptance/closed/resources.rs",
           "src/src/store.rs","src/src/store/batch.rs"]
    return dict(registered_utc=utc().isoformat(),engine_source=SOURCE,official_kevy_source="e756b61f68c90f889757914eed4ebe608e1ea0dd",
                mode="Memory; no persistence; fixed paced bursts", comparison="one sequential process per arm; no statistically paired claim",
                inputs={p:sha(WORK/p) for p in paths},elf=sha(ELF),official_kevy_crate_sha256=sha(upstream[0]),
                cpus="4-8",external_observer_cpu=9,environment={"kernel":subprocess.check_output(["uname","-a"],text=True).strip(),
                   "topology":subprocess.check_output(["lscpu","-p=CPU,CORE,SOCKET,NODE"],text=True).strip(),
                   "cpu_max":Path("/sys/fs/cgroup/cpu.max").read_text().strip(),
                   "memory_max":Path("/sys/fs/cgroup/memory.max").read_text().strip(),
                   "clk_tck":subprocess.check_output(["getconf","CLK_TCK"],text=True).strip(),
                   "physical_isolation":"unverified host, sequential same guest cpus"},
                planned=dict(seconds=3600,callers=4,cycles=60,keys=208192,hot_ttl_keys=8192,hot_immortal_keys=256,
                    payload_bytes=64,shards=64,read_batches_per_caller_per_second=100,reads_per_batch=640,
                    per_minute_read_ops=15360000,read_ops=921600000,writes=491520,expirations=491520,
                    borrowed_checks="every present read full bytes; targeted absence outside boundary; full cohort probes",
                    sampled_latency="one uniformly selected read per 64 commands, independent of key selection; same observer in each arm",
                    maintenance="597 calls per cycle at 10Hz; pause at 45.0-45.2s for full logical absence oracle at 45.25s",
                    expiry="cohort deadline at each cycle 45s; same external absolute schedule, Kevy receives checked remaining duration",
                    refill="at cycle 53s, exact same cohort bytes, all keys verified; cutoff 54.5s"),
                commands={a:["taskset","-c","4-8",str(ELF),a,"60"] for a in ("nazo","kevy")})


def run():
    OUT.mkdir()
    p=plan()
    (OUT/"plan.json").write_text(json.dumps(p,indent=2)+"\n")
    with open(LOCK,"a") as lock:
        fcntl.flock(lock,fcntl.LOCK_EX)
        try:
            for arm,argv in p["commands"].items():
                assert sha(ELF)==p["elf"]
                fixture=subprocess.check_output(argv[:-1]+["fixture"],text=True,timeout=25)
                data=json.loads(fixture)
                assert data["removed"]==data["verified_hot_keys"]==8192
                write(OUT/"fixtures.jsonl",data)
                with (OUT/f"{arm}.jsonl").open("x") as out,(OUT/f"{arm}.stderr").open("x") as err:
                    invoked=utc()
                    job=subprocess.Popen(argv,stdout=out,stderr=err)
                    write(OUT/"progress.jsonl",dict(event="launch",arm=arm,utc=invoked.isoformat(),pid=job.pid,
                        estimated_end_utc=(invoked+timedelta(seconds=3604)).isoformat()))
                    position=0
                    minute=-1
                    mark=None
                    initial=status(job.pid)
                    rescue=time.monotonic()+3660
                    while job.poll() is None:
                        with (OUT/f"{arm}.jsonl").open() as f:
                            f.seek(position)
                            for line in f:
                                if not line.endswith("\n"):
                                    break
                                message=json.loads(line)
                                position+=len(line.encode())
                                if message["kind"]=="start":
                                    mark=message["epoch_ms"]
                                if message["kind"]=="minute":
                                    minute=message["cycle"]
                        observed=status(job.pid)
                        if initial is not None and observed is not None:
                            assert observed["proc_start_ticks"]==initial["proc_start_ticks"]
                        write(OUT/"progress.jsonl",dict(event="alive",arm=arm,utc=utc().isoformat(),last_cycle=minute,
                            process=observed,start_epoch_ms=mark,cgroup_cpu=Path("/sys/fs/cgroup/cpu.stat").read_text().strip()))
                        assert time.monotonic()<rescue,"process exceeded authorized window"
                        time.sleep(15)
                write(OUT/"progress.jsonl",dict(event="reaped",arm=arm,utc=utc().isoformat(),pid=job.pid,code=job.returncode,
                          stdout_sha256=sha(OUT/f"{arm}.jsonl"),stderr_sha256=sha(OUT/f"{arm}.stderr")))
                assert job.returncode==0, f"{arm} failed; preserved result and stderr"
        finally:
            fcntl.flock(lock,fcntl.LOCK_UN)


if __name__=="__main__":
    run()
