#!/usr/bin/env python3
"""New #75 isolation, scale and duration panels; not the round76 matrix."""
import argparse
from collections import deque
import contextlib
import fcntl
import hashlib
import json
import multiprocessing as mp
import os
from pathlib import Path
import select
import socket
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
from server_harness import frame, server

LOCK = "/tmp/nazo-state-round5-timing.lock"
NAZO = ("baseline", "candidate", "uncapped", "sliced", "poller", "epoller")


def read(inp):
    line = inp.readline()
    if not line.endswith(b"\r\n"):
        raise EOFError(repr(line[:80]))
    if line[:1] == b"$":
        n = int(line[1:-2])
        if n == -1:
            return None
        payload = inp.read(n + 2)
        assert len(payload) == n + 2 and payload[-2:] == b"\r\n"
        return payload[:-2]
    if line[:1] == b"*":
        return [read(inp) for _ in range(int(line[1:-2]))]
    if line[:1] == b":":
        return int(line[1:-2])
    return line


@contextlib.contextmanager
def connection(addr):
    with socket.create_connection(addr, 10) as s:
        s.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        with s.makefile("rb") as inp:
            yield s, inp


def command(conn, *args):
    s, inp = conn
    s.sendall(frame(*args))
    return read(inp)


def distribution(values):
    if not values:
        return {"count": 0}
    v = sorted(values)
    return {"count": len(v), "p50": v[len(v)//2],
            "p95": v[min(len(v)-1, int(len(v)*.95))],
            "p99": v[min(len(v)-1, int(len(v)*.99))],
            "p999": v[min(len(v)-1, int(len(v)*.999))] if len(v) >= 100000 else None,
            "max": v[-1]}


def resources(pid):
    text = Path(f"/proc/{pid}/smaps_rollup").read_text()
    return {k.rstrip(":"): int(v.split()[0]) for k, v in
            (line.split(":", 1) for line in text.splitlines() if line.startswith(("Rss:", "Pss:")))}


def ticks(pid):
    return sum(map(int, Path(f"/proc/{pid}/stat").read_text().rsplit(")", 1)[1].split()[11:13]))


def aggressor(addr, work, cpu, batch, epoch, duration, result):
    os.sched_setaffinity(0, {cpu})
    count = 0
    cpu0 = time.process_time_ns()
    with connection(addr) as conn:
        if work == "large":
            request, expected = frame(b"GET", b"large"), b"z" * 524288
        elif work == "hash":
            request, expected = frame(b"EXISTS", *[bytes([i+1])*16000 for i in range(63)]), 0
        else:
            request, expected = frame(b"SET", b"busy", b"updated"), b"+OK\r\n"
        time.sleep(max(0, epoch-time.monotonic()))
        while time.monotonic() < epoch + duration:
            conn[0].sendall(request*batch)
            for _ in range(batch):
                assert read(conn[1]) == expected
            count += batch
    result.send({"commands": count, "cpu_ns": time.process_time_ns()-cpu0,
                 "wall_ns": int((time.monotonic()-epoch)*1e9)})
    result.close()


def victim(addr, epoch, duration, cpu, rate=2000):
    """Open arrivals, FIFO cap128. Explicit generator lateness and wire time.
    One select event loop sends due requests independently of pending replies.
    A bounded queue refuses arrivals, not silently rescheduling them."""
    os.sched_setaffinity(0, {cpu})
    request = frame(b"GET", b"victim")
    expected = b"$64\r\n" + b"v"*64 + b"\r\n"
    pending, samples, rx = deque(), [], bytearray()
    offered = int(duration*rate)
    index = dropped = 0
    start = int(epoch*1e9)
    c0 = time.process_time_ns()
    with socket.create_connection(addr, 10) as s:
        s.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        s.setblocking(False)
        while index < offered or pending:
            now = time.monotonic_ns()
            assert now < start + int((duration+15)*1e9), "probe drain timed out"
            while index < offered and now >= start + index*1000000000//rate:
                due = start + index*1000000000//rate
                index += 1
                if len(pending) >= 128:
                    dropped += 1
                    continue
                try:
                    n = s.send(request)
                except BlockingIOError:
                    dropped += 1
                    continue
                assert n == len(request), "small probe partially sent"
                pending.append((due, time.monotonic_ns()))
            next_due = start+index*1000000000//rate
            wait = max(0, min(.005, (next_due-time.monotonic_ns())/1e9)) if index < offered else .005
            if select.select([s], [], [], wait)[0]:
                part = s.recv(65536)
                assert part, "probe disconnected"
                rx.extend(part)
                done = time.monotonic_ns()
                while len(rx) >= len(expected):
                    assert rx[:len(expected)] == expected
                    del rx[:len(expected)]
                    due, sent = pending.popleft()
                    samples.append((due, sent, done))
        assert not rx and len(samples)+dropped == offered
    return {"offered": offered, "dropped": dropped, "completed": len(samples),
            "before_cutoff": sum(c <= start+int(duration*1e9) for a,b,c in samples),
            "generator_ns": distribution([b-a for a,b,c in samples]),
            "tcp_ns": distribution([c-b for a,b,c in samples]),
            "e2e_ns": distribution([c-a for a,b,c in samples]),
            "probe_cpu_ns": time.process_time_ns()-c0,
            "worst": sorted(samples, key=lambda x:x[2]-x[0], reverse=True)[:8]}, samples


def isolated(args, arm, case, rep, delay):
    binary = getattr(args, arm)
    sync = case.startswith("sync")
    batch = 64 if case.endswith("64") else 1
    work = case if case in ("large", "hash") else "write"
    with tempfile.TemporaryDirectory(prefix="nazo77-probe-") as tmp:
        root = Path(tmp)
        gate, log = root/"gate", root/"sync.csv"
        env = os.environ.copy()
        env.update(NAZO77_TURN_US="0" if arm == "uncapped" else "250")
        env["NAZO77_REACTOR"] = "poll" if arm == "poller" else "epoll"
        if args.trace:
            env["NAZO77_TRACE"] = "1"
        if sync and arm in NAZO and args.preload:
            env.update(LD_PRELOAD=str(args.preload), NAZO77_SYNC_GATE=str(gate),
                              NAZO77_SYNC_LOG=str(log), NAZO77_SYNC_DELAY_US=str(delay))
        service_log = root/"service.log"
        with server("nazo" if arm in NAZO else arm, binary,
                    args.server_core, 512, sync=sync, env=env, log_path=service_log) as (addr, proc):
            with connection(addr) as conn:
                assert command(conn, b"SET", b"victim", b"v"*64) == b"+OK\r\n"
                if case == "large":
                    assert command(conn, b"SET", b"large", b"z"*524288) == b"+OK\r\n"
                if case.startswith("expiry"):
                    # Real network setup, common absolute TTL; no internal engine fixture.
                    at = int(time.time()*1000)+12000
                    for i in range(0, 65536, 64):
                        commands = []
                        for j in range(i, i+64):
                            tail = [b"PXAT", str(at).encode()] if case == "expiry" else []
                            commands.append(frame(b"SET", f"ttl:{j}".encode(), b"x"*256, *tail))
                        conn[0].sendall(b"".join(commands))
                        for _ in commands:
                            assert read(conn[1]) == b"+OK\r\n"
                    if case == "expiry":
                        time.sleep(max(0, (at-int(time.time()*1000))/1000-1))
            base = resources(proc.pid)
            before = ticks(proc.pid)
            epoch = time.monotonic()+.2
            parent, child = mp.Pipe(False)
            active = case not in ("idle", "expiry", "expiry_none")
            p = mp.Process(target=aggressor, args=(addr,work,args.aggressor,batch,epoch,args.seconds,child)) if active else None
            if p:
                p.start()
            gate.touch()
            data, samples = victim(addr, epoch, args.seconds, args.probe)
            if p:
                p.join(15)
                assert p.exitcode == 0, ("aggressor failed", p.exitcode)
                data["aggressor"] = parent.recv()
            gate.unlink()
            after = ticks(proc.pid)
            data.update(base_kib=base, final_kib=resources(proc.pid), server_ticks=after-before)
            if case == "expiry":
                with connection(addr) as conn:
                    assert command(conn, b"EXISTS", *[f"ttl:{i}".encode() for i in range(63)]) == 0
                data["expiry_abs_ms"] = at
            spans = [list(map(int, line.split(","))) for line in log.read_text().splitlines()] if log.exists() else []
            if spans:
                assert all(row[-1] == 0 for row in spans)
                data["sync"] = {"calls": len(spans), "real_ns": distribution([c-b for a,b,c,fd,rc in spans]),
                    "full_ns": distribution([c-a for a,b,c,fd,rc in spans]), "worst": sorted(spans,key=lambda x:x[2]-x[0],reverse=True)[:8]}
                # Timestamp intervals, not a conjecture about cache or host scheduling.
                cursor = 0
                overlapping = []
                for due,sent,done in samples:
                    while cursor < len(spans) and spans[cursor][2] < sent:
                        cursor += 1
                    overlap = cursor < len(spans) and spans[cursor][0] < done
                    if overlap:
                        overlapping.append(done-sent)
                data["sync_overlap_tcp_ns"] = distribution(overlapping)
            if args.trace:
                traces = [line.split(",") for line in service_log.read_text().splitlines() if line.startswith("span,")]
                data["trace"] = {kind: {"durations_ns": distribution([int(x[3]) for x in traces if x[1] == kind]),
                    "spans": [[int(x[2])-int(x[3]),int(x[2])] for x in traces if x[1] == kind]}
                    for kind in ("sweep", "command")}
                for kind, records in data["trace"].items():
                    exposed=[(sent,done) for due,sent,done in samples if any(sent < b and done > a for a,b in records["spans"])]
                    records["overlap_tcp_ns"]=distribution([b-a for a,b in exposed])
                    records["worst_overlapping_requests"]=sorted(exposed,key=lambda x:x[1]-x[0],reverse=True)[:8]
    return {"arm":arm,"case":case,"rep":rep,"delay_us":delay,"seconds":args.seconds,
            "errors":0, **data}


def scaled(args, arm, n, idle, seconds, rep):
    with server("nazo" if arm in NAZO else arm, getattr(args,arm),
                args.server_core, 512, env=os.environ|{"NAZO77_REACTOR":"poll" if arm == "poller" else "epoll"}) as (addr, proc), contextlib.ExitStack() as stack:
        for _ in range(idle):
            s, inp = stack.enter_context(connection(addr))
            s.sendall(frame(b"PING"))
            assert read(inp) == b"+PONG\r\n"
        cpus = ",".join(str(args.workers[i % len(args.workers)]) for i in range(n))
        cmd = [str(args.load),f"{addr[0]}:{addr[1]}",str(proc.pid),"mix","64",str(args.rate),str(seconds*1000),str(args.producer),cpus,str(0x7700+rep)]
        observations = []
        with subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE) as p:
            deadline = time.monotonic()+seconds+60
            while p.poll() is None:
                assert time.monotonic() < deadline, "load timeout"
                try:
                    observations.append({"mono":time.monotonic(),"server":resources(proc.pid),"client":resources(p.pid)})
                except (FileNotFoundError,ProcessLookupError):
                    pass
                time.sleep(.5)
            output, err = p.communicate()
            assert p.returncode == 0, err[-2000:]
        data = json.loads(output)
        assert data["errors"] == 0 and data["oracle_keys"] == 8192
        assert data["offered"] == data["completed"]+data["dropped"] == args.rate*seconds
    # Keep bounded ten-second resource samples, plus actual measured maxima.
    return {"arm":arm,"active":n,"idle":idle,"seconds":seconds,"rep":rep,"rate":args.rate,
            "peak_kib":{side:{k:max(x[side][k] for x in observations) for k in ("Rss","Pss")} for side in ("server","client")},
            "resource_samples":observations[::20]+observations[-1:],**data}


def main():
    p = argparse.ArgumentParser()
    for item in (*NAZO,"redis","valkey","load","preload"):
        p.add_argument("--"+item,type=Path)
    p.add_argument("--output",type=Path,required=True)
    p.add_argument("--server-core",type=int,required=True)
    p.add_argument("--probe",type=int,required=True)
    p.add_argument("--aggressor",type=int,required=True)
    p.add_argument("--producer",type=int,required=True)
    p.add_argument("--workers",type=lambda s:list(map(int,s.split(","))),required=True)
    p.add_argument("--panel",choices=("isolation","scale","long"),required=True)
    p.add_argument("--arms",default="baseline,redis,valkey")
    p.add_argument("--cases",default="idle,sync1,sync64,large,hash,expiry_none,expiry")
    p.add_argument("--seconds",type=int,default=5)
    p.add_argument("--rounds",type=int,default=3)
    p.add_argument("--delay-us",type=int,default=0)
    p.add_argument("--rate",type=int,default=40000)
    p.add_argument("--trace",action="store_true")
    args=p.parse_args()
    arms=args.arms.split(",")
    manifest={"argv":sys.argv,"kernel":os.uname().release,"affinity":sorted(os.sched_getaffinity(0)),
        "clock_ticks":os.sysconf("SC_CLK_TCK"),"elf_sha256":{a:hashlib.sha256(getattr(args,a).read_bytes()).hexdigest() for a in arms},
        "load_sha256":hashlib.sha256(args.load.read_bytes()).hexdigest() if args.load else None}
    args.output.with_suffix(".manifest.json").write_text(json.dumps(manifest,indent=2)+"\n")
    with args.output.open("x") as out,open(LOCK,"a") as lock:
        for rep in range(args.rounds):
            order=arms[rep%len(arms):]+arms[:rep%len(arms)]
            cases=args.cases.split(",") if args.panel=="isolation" else ([(4,0),(4,500),(64,384),(256,0)] if args.panel=="scale" else [(64,384)])
            for case in cases:
                fcntl.flock(lock,fcntl.LOCK_EX)
                for arm in order:
                    row = isolated(args,arm,case,rep,args.delay_us) if args.panel=="isolation" else scaled(args,arm,*case,args.seconds,rep)
                    print(json.dumps(row,separators=(",",":")),file=out,flush=True)
                    print(arm,case,rep,"drops",row["dropped"],flush=True)
                fcntl.flock(lock,fcntl.LOCK_UN)


if __name__=="__main__":
    main()
