"""python3 run.py <directory with built production, encoder, local, build.json> <db parent> <output>"""
import csv
import fcntl
import gzip
import hashlib
import json
import os
from pathlib import Path
import platform
import statistics
import struct
import subprocess
import sys
import tempfile
import time

build, work, out = [Path(p).resolve() for p in sys.argv[1:]]
out.mkdir(exist_ok=True, parents=True)
work.mkdir(exist_ok=True, parents=True)
traces = out/"traces"
traces.mkdir(exist_ok=True)
N = 4096
PERIOD = 125000
ARMS = ["production", "encoder", "local"]
CASES = ["no-checkpoint", "ttl-mixed"]
REPS = 3
def pctl(values, q):
    return sorted(values)[(len(values)*q+999)//1000 - 1]
def sha(data):
    return hashlib.sha256(data).hexdigest()
def readcsv(path):
    with path.open() as fp:
        return list(csv.DictReader(fp))
def putrows(path, rows):
    with path.open("w", newline="") as fp:
        wr = csv.DictWriter(fp, list(rows[0]))
        wr.writeheader()
        wr.writerows(rows)
def run():
    rows, phases, windows, receipts = [], [], [], []
    elf = json.loads((build/"build.json").read_text())
    for arm in ARMS:
        assert hashlib.sha256((build/arm).read_bytes()).hexdigest() == elf["arms"][arm]["elf"]
    method = {"affinity":sorted(os.sched_getaffinity(0)), "fs":subprocess.check_output(["stat","-f","-c","%T",work],text=True).strip(), "mount":subprocess.check_output(["findmnt","-n","-o","FSTYPE","-T",work],text=True).strip(),
              "kernel":platform.uname()._asdict(),"ops":N,"rate":8000,"reps":REPS,"cases":CASES,"arms":ARMS,
              "time_lock":"/tmp/nazo-state-round5-timing.lock","recovery_keys_verified_each_process":32768+8,
              "cpu_quota":None,"trace":"per process, schedule-index order, little-endian (sent_ns, begin_ns, end_ns); due_ns=index*125000"}
    for p in [Path("/sys/fs/cgroup/cpu.max"), Path("/sys/fs/cgroup/cpu/cpu.cfs_quota_us")]:
        if p.exists(): method["cpu_quota"]=p.read_text().strip(); break
    (out/"method.json").write_text(json.dumps(method, indent=2)+"\n")
    (out/"build.json").write_bytes((build/"build.json").read_bytes())
    for rep in range(REPS):
        for ci, case in enumerate(CASES):
            shift = (rep+ci) % 3
            for order, arm in enumerate(ARMS[shift:]+ARMS[:shift],start=1):
                with tempfile.TemporaryDirectory(dir=work) as d:
                    root = Path(d)
                    pre = root/"phase.csv"
                    db = root/"db"
                    ld0 = os.getloadavg()[0]
                    wall_start = time.monotonic_ns()
                    pr = subprocess.Popen([build/arm,db,"mixed",pre],stderr=subprocess.PIPE,env=dict(os.environ,S49_RATE="8000",S49_EXTRA=case))
                    _, status, usage = os.wait4(pr.pid,0)
                    pr.returncode = os.waitstatus_to_exitcode(status)
                    wall = time.monotonic_ns()-wall_start
                    if pr.returncode:
                        raise RuntimeError((case,arm,pr.returncode,pr.stderr.read()))
                    raw = pre.with_suffix(".events").read_bytes()
                    stm = list(struct.iter_unpack("<QQQ",raw))
                    assert len(stm)==N and all(i*PERIOD<=s<=b<=e for i,(s,b,e) in enumerate(stm))
                    compressed = gzip.compress(raw, compresslevel=5, mtime=0)
                    ident = dict(case=case, round=rep+1, arm=arm)
                    stem = f"{case}-{rep+1}-{arm}.bin.gz"
                    names = []
                    if len(compressed)<=90_000:
                        (traces/stem).write_bytes(compressed); names.append(stem)
                    else:
                        for j in range(0,len(compressed),90_000):
                            name = f"{stem}.part{j//90_000:02}"
                            names.append(name)
                            (traces/name).write_bytes(compressed[j:j+90_000])
                    receipts.append({**ident,"parts":names,"raw_sha256":sha(raw),"gzip_sha256":sha(compressed),"gzip_bytes":len(compressed)})
                    stage = readcsv(pre)
                    w = readcsv(pre.with_suffix(".spans.csv"))
                    assert len(w)==(6 if case=="ttl-mixed" else 0)
                    phases.extend({**ident, **r} for r in stage)
                    windows.extend({**ident, **r} for r in w)
                    spans = [(int(r["start_ns"]),int(r["end_ns"])) for r in w]
                    during = lambda stamp: any(a<=stamp<b for a,b in spans)
                    row = {**ident, "order_in_cell":order,"n":N,"writes":sum(i%13==0 for i in range(N)),
                        "on_time":sum(e<=N*PERIOD for _,_,e in stm),"drain_ns":max(e for _,_,e in stm),
                        "sent_during_checkpoint":sum(during(s) for s,_,_ in stm),
                        "writes_sent_during_checkpoint":sum(during(s) for i,(s,_,_) in enumerate(stm) if i%13==0),
                        "writes_started_during_checkpoint":sum(during(b) for i,(_,b,_) in enumerate(stm) if i%13==0),
                        "writes_api_intersect_checkpoint":sum(any(b<z and e>a for a,z in spans) for i,(_,b,e) in enumerate(stm) if i%13==0),
                        "loadavg_start":ld0,"loadavg_end":os.getloadavg()[0],"process_wall_ns":wall,
                        "process_cpu_ns":round((usage.ru_utime+usage.ru_stime)*1e9),"peak_rss_kib":usage.ru_maxrss,
                        "process_fs_output_blocks":usage.ru_oublock,"end_wal_len":(db/"state.wal").stat().st_size,
                        "end_wal_alloc":(db/"state.wal").stat().st_blocks*512}
                    role = list(map(int,pre.with_suffix(".thread_cpu").read_text().split()))
                    assert len(role)==6
                    for name,time_ns in zip(["generator","worker0","worker1","worker2","worker3","maintenance"],role):
                        row[name+"_cpu_ns"]=time_ns
                    for phase in ["init","seed","open_window","checkpoint","reopen","verify"]:
                        group = [r for r in stage if r["phase"]==phase]
                        for attr in ["wall_ns","cpu_ns"]:
                            row[phase+"_"+attr]=sum(int(r[attr]) for r in group)
                    for k, seq in {"response":[e-i*PERIOD for i,(_,_,e) in enumerate(stm)],
                                   "sender":[s-i*PERIOD for i,(s,_,_) in enumerate(stm)],
                                   "queue":[b-s for s,b,_ in stm],"api":[e-b for _,b,e in stm],
                                   "read_response":[e-i*PERIOD for i,(_,_,e) in enumerate(stm) if i%13],
                                   "write_response":[e-i*PERIOD for i,(_,_,e) in enumerate(stm) if i%13==0],
                                   "read_api":[e-b for i,(_,b,e) in enumerate(stm) if i%13],
                                   "write_api":[e-b for i,(_,b,e) in enumerate(stm) if i%13==0]}.items():
                        for q in [950,990,999]:
                            row[f"{k}_p{q}_ns"]=pctl(seq,q)
                    rows.append(row)
                    putrows(out/"panel.csv",rows)
                    putrows(out/"phases.csv",phases)
                    if windows: putrows(out/"windows.csv",windows)
                    (out/"trace-manifest.json").write_text(json.dumps(receipts, indent=2)+"\n")
with open("/tmp/nazo-state-round5-timing.lock","a") as lock:
    fcntl.flock(lock,fcntl.LOCK_EX)
    # Match the guest CPU set recorded in the original 54-process panel.
    required=set(range(6))
    if not required.issubset(os.sched_getaffinity(0)):
        raise RuntimeError("reference guest CPUs 0..5 unavailable")
    os.sched_setaffinity(0,required)
    run()
