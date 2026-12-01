#!/usr/bin/env python3
"""One equal-work resource ledger per scheduler on the pinned study ELF."""
import argparse
import contextlib
import fcntl
import hashlib
import json
import os
from pathlib import Path
import select
import socket
import subprocess
import sys
import time

from observe import snapshot, transport

IDLE = 500
RATE = 12000
MS = 12000
KEYS = 8192


def load_study(src):
    sys.path.insert(0, str(Path(src).resolve() / "round77"))
    import study
    return study


def holder(src, host, port, cpu):
    os.sched_setaffinity(0, {cpu})
    study = load_study(src)
    with contextlib.ExitStack() as stack:
        for _ in range(IDLE):
            conn = stack.enter_context(study.connection((host, port)))
            if study.command(conn, b"PING") != b"+PONG\r\n":
                raise ValueError("idle connection PING")
        print(IDLE, flush=True)
        start = time.process_time_ns()
        if sys.stdin.buffer.readline() != b"close\n":
            raise ValueError("holder close signal")
        blocked_window_cpu = time.process_time_ns() - start
    # Before/after CPUTIME is a bracket around the whole driver process,
    # including its setup and oracle, outside the 500 connect/close calls.
    print(json.dumps({"idle_verified": IDLE, "bracket_cpu_ns": blocked_window_cpu}), flush=True)


def reap(proc, expected):
    _, raw, ru = os.wait4(proc.pid, 0)
    proc.returncode = os.waitstatus_to_exitcode(raw)
    if proc.returncode != expected:
        raise RuntimeError(f"unexpected exit {proc.returncode} for {proc.args}")
    return {"exit": proc.returncode, "user_s": ru.ru_utime, "sys_s": ru.ru_stime,
            "maxrss_KiB": ru.ru_maxrss, "nvcsw": ru.ru_nvcsw, "nivcsw": ru.ru_nivcsw}


def arm_run(args, arm, cores, study, outfile):
    # Only three workload processes. The parent is an external observer.
    os.sched_setaffinity(0, {cores[3]})
    begin = time.monotonic()
    observer_cpu = time.process_time_ns()
    def emit(phase, data):
        row = {"arm": arm, "phase": phase, "elapsed_s": time.monotonic() - begin, "data": data}
        print(json.dumps(row, separators=(",", ":")), file=outfile, flush=True)
    env = dict(os.environ, NAZO77_REACTOR=arm)
    with study.server("nazo", args.bin / "study", cores[0], 512, env=env) as (addr, srv):
        host, port = addr
        roles = {"service": srv.pid}
        def sample(label):
            s = snapshot(roles, port)
            emit(label, s)
            return s
        sample("listener")
        command = [sys.executable, "-B", str(Path(__file__).resolve()), "--holder",
                   str(args.src), host, str(port), str(cores[3])]
        with subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE) as h:
            roles["idle_holder"] = h.pid
            try:
                if not select.select([h.stdout], [], [], 30)[0] or h.stdout.readline().strip() != str(IDLE).encode():
                    raise ValueError("idle setup incomplete")
                sample("idle_ready")
                worker_cpus = ",".join(str(cores[2 + i % 2]) for i in range(4))
                run = [str(args.bin / "load"), f"{host}:{port}", str(srv.pid), "mix", "64",
                       str(RATE), str(MS), str(cores[1]), worker_cpus, str(0x7700)]
                with subprocess.Popen(run, stdout=subprocess.PIPE) as load:
                    roles["driver"] = load.pid
                    try:
                        time.sleep(4)
                        live = sample("mixed_t4")
                        time.sleep(4)
                        sample("mixed_t8")
                        # Popen.poll()/communicate() would reap and lose the per-PID wait4 receipt.
                        if not select.select([load.stdout], [], [], 55)[0]:
                            raise TimeoutError("driver timed out")
                        raw_line = load.stdout.readline()
                        driver_usage = reap(load, 0)
                        output = json.loads(raw_line)
                        if (output["offered"] != RATE * MS // 1000 or
                            output["completed"] + output["dropped"] != output["offered"] or
                            output["oracle_keys"] != KEYS or output["errors"] != 0 or
                            output["commands_per_job"] != 1):
                            raise ValueError("driver counts or oracle invalid")
                        emit("driver", output)
                    finally:
                        if load.returncode is None:
                            load.kill()
                del roles["driver"]
                h.stdin.write(b"close\n")
                h.stdin.flush()
                if not select.select([h.stdout], [], [], 30)[0]:
                    raise TimeoutError("holder did not close")
                holder_done = json.loads(h.stdout.readline())
                holder_usage = reap(h, 0)
                if holder_done["idle_verified"] != IDLE:
                    raise ValueError("idle connection count")
                emit("holder", holder_done)
            finally:
                if h.returncode is None:
                    h.kill()
        del roles["idle_holder"]
        initial_close = sample("loads_exited")
        start_recovery = time.monotonic()
        while True:
            state = transport(port)
            residual = sum(v for k,v in state.items() if "_state_" in k and "_0a_" not in k)
            if not residual or time.monotonic() - start_recovery >= 75:
                break
            time.sleep(1)
        final = sample("retired")
        srv.terminate()
        server_usage = reap(srv, -15)
    role_wait = {"service": server_usage, "driver": driver_usage, "idle_holder": holder_usage}
    useful = output["completed"]
    # 8192 seed SET, 8192 final GET, 500 idle PING, one readiness PING.
    all_count = useful + 2 * KEYS + holder_done["idle_verified"] + 1
    cpu_ns = {k: (v["user_s"] + v["sys_s"]) * 1e9 for k,v in role_wait.items()}
    cpu_ns["combined"] = sum(cpu_ns.values())
    emit("accounting", {"useful": useful, "all": all_count, "driver_seed": KEYS,
         "driver_oracle": KEYS, "readiness_ping": 1, "holder_ping": IDLE, "rusage": role_wait,
         "lifecycle_cpu_ns_per_useful": {k:v/useful for k,v in cpu_ns.items()},
         "lifecycle_cpu_ns_per_all": {k:v/all_count for k,v in cpu_ns.items()},
         "observer_cpu_ns": time.process_time_ns()-observer_cpu,
         "mixed_fd_inventory": {k:v.get("tcp_fd_socket_count") for k,v in live["processes"].items()},
         "initial_close_tcp": initial_close["tcp_by_service_port"], "residual_tcp": residual,
         "retired_tcp": final["tcp_by_service_port"], "retired_fd": final["processes"]["service"]["fd_count"],
         "post_service_exit_tcp": transport(port), "wait_after_loads_s": time.monotonic()-start_recovery})
    if residual or transport(port):
        raise ValueError("TCP endpoint recovery not complete")


def main():
    if sys.argv[1:2] == ["--holder"]:
        _, _, src, host, port, cpu = sys.argv
        holder(src, host, int(port), int(cpu))
        return
    p = argparse.ArgumentParser()
    p.add_argument("--src", type=Path, required=True)
    p.add_argument("--bin", type=Path, required=True)
    p.add_argument("--out", type=Path, required=True)
    args = p.parse_args()
    args.bin = args.bin.resolve()
    args.src = args.src.resolve()
    cores = sorted(os.sched_getaffinity(0))[:4]
    if len(cores) != 4:
        raise RuntimeError("four guest CPUs required")
    study = load_study(args.src)
    with open(study.LOCK, "a") as lock, args.out.open("x") as out:
        fcntl.flock(lock, fcntl.LOCK_EX)
        hashes = {name: hashlib.sha256((args.bin/name).read_bytes()).hexdigest() for name in ("study","load")}
        print(json.dumps({"phase":"manifest","cores":cores,"sha256":hashes,"fixed_commit":
              "49d1cd59afd024985e770cdaa101c49a762d3615","idle":IDLE,"rate":RATE,"ms":MS,
              "keys":KEYS,"hz":os.sysconf("SC_CLK_TCK")}), file=out, flush=True)
        for arm in ("poll", "epoll"):
            arm_run(args, arm, cores, study, out)


if __name__ == "__main__":
    main()
