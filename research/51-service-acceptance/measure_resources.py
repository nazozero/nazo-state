#!/usr/bin/env python3
"""Bounded legitimate RESP GET streams, with fixed KV cardinality and full reply verification."""
import argparse
import contextlib
import fcntl
import hashlib
import json
import multiprocessing as mp
import os
from pathlib import Path
import socket
import sys
import time

import observe


def load_study(directory):
    sys.path.insert(0, str(Path(directory).resolve()))
    import study
    return study


def client_worker(pipe, addr, core, role, study_dir, readers, requests):
    study = load_study(study_dir)
    os.sched_setaffinity(0, {core})
    with contextlib.ExitStack() as stack:
        held = []
        control = stack.enter_context(study.connection(addr)) if role == "readers" else None
        payload = b"z" * 524288 if role == "readers" else None
        pipe.send("ready")
        while True:
            cmd = pipe.recv()
            start = time.process_time_ns()
            data = {}
            if cmd == "exit":
                return
            if cmd == "seed":
                assert study.command(control, b"SET", b"large", payload) == b"+OK\r\n"
                assert study.command(control, b"SET", b"victim", b"v" * 64) == b"+OK\r\n"
            elif cmd == "fill":
                assert not held
                for _ in range(readers):
                    sock = socket.socket()
                    sock.settimeout(8)
                    sock.setsockopt(socket.SOL_SOCKET, socket.SO_RCVBUF, 8192)
                    sock.connect(addr)
                    inp = sock.makefile("rb")
                    held.append((sock, inp))
                    sock.sendall(study.frame(b"GET", b"large") * requests)
            elif cmd == "drain":
                verified = 0
                for sock, inp in held:
                    for _ in range(requests):
                        assert study.read(inp) == payload
                        verified += 1
                    inp.close()
                    sock.close()
                held.clear()
                data["large_replies_verified"] = verified
            elif cmd == "delete":
                for key in (b"large", b"victim"):
                    assert study.command(control, b"DEL", key) == 1
                assert study.command(control, b"EXISTS", b"large", b"victim") == 0
                stack.close()
            elif isinstance(cmd, tuple) and cmd[0] == "probe":
                epoch = time.monotonic() + 0.08
                data, samples = study.victim(addr, epoch, cmd[1], core, cmd[2])
                end_ns = max((sample[2] for sample in samples), default=int(epoch * 1e9))
                elapsed_ns = max(0, end_ns - int(epoch * 1e9))
                data["last_reply_after_epoch_ns"] = elapsed_ns
                data["goodput_by_cutoff_ops_s"] = data["before_cutoff"] / cmd[1]
                data["goodput_with_drain_ops_s"] = data["completed"] / max(cmd[1], elapsed_ns / 1e9)
                del samples
            else:
                raise ValueError(cmd)
            data["worker_cpu_ns"] = time.process_time_ns() - start
            pipe.send(data)


def receive(conn, timeout=16):
    if not conn.poll(timeout):
        raise TimeoutError("worker control deadline")
    return conn.recv()


def rpc(conn, cmd):
    conn.send(cmd)
    return receive(conn)


def reap(pid):
    _, status, ru = os.wait4(pid, 0)
    return {"exit": os.waitstatus_to_exitcode(status), "user_s": ru.ru_utime,
            "system_s": ru.ru_stime, "maxrss_KiB": ru.ru_maxrss,
            "minor_faults": ru.ru_minflt, "major_faults": ru.ru_majflt,
            "nvcsw": ru.ru_nvcsw, "nivcsw": ru.ru_nivcsw}


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--candidate", required=True)
    p.add_argument("--output", required=True)
    p.add_argument("--study-dir", default="u51-input/round77")
    p.add_argument("--cores", default="1,2,3,4", help="server,readers,probe,observer")
    p.add_argument("--readers", default=8, type=int)
    p.add_argument("--requests", default=16, type=int)
    p.add_argument("--cycles", default=2, type=int)
    p.add_argument("--probe-seconds", default=2, type=int)
    p.add_argument("--probe-rate", default=2000, type=int)
    p.add_argument("--time-wait-seconds", default=75, type=int)
    a = p.parse_args()
    if not (1 <= a.readers <= 16 and 1 <= a.requests <= 32 and
            1 <= a.cycles <= 4 and 1 <= a.probe_seconds <= 4 and 1 <= a.probe_rate <= 20000):
        p.error("experiment exceeds its bounded envelope")
    sc, rc, vc, oc = (int(x) for x in a.cores.split(","))
    assert len({sc, rc, vc, oc}) == 4
    study = load_study(a.study_dir)
    ctx = mp.get_context("fork")
    os.sched_setaffinity(0, {oc})
    started = time.monotonic()
    proc_start = time.process_time_ns()
    with open(a.output, "x", encoding="utf-8") as out:
        def log(phase, detail):
            print(json.dumps({"elapsed_s": time.monotonic() - started, "phase": phase,
                              "data": detail}, separators=(",", ":")), file=out, flush=True)
        log("configuration", vars(a) | {"binary_sha256": hashlib.sha256(Path(a.candidate).read_bytes()).hexdigest(),
                                       "kv_live_value_B": 524288 + 64, "cold_value_B": 524288,
                                       "requested_SO_RCVBUF": 8192})
        with study.server("nazo", a.candidate, sc, 32) as (addr, server):
            pool = []
            roles = {"server": server.pid}
            sockets = {}
            counts = {"verified_large_get": 0, "completed_normal_get": 0, "seed_del_exists": 5,
                      "startup_ping": 1}
            cpu_s = {}
            try:
                for role, core in [("readers", rc), ("probe", vc)]:
                    parent, child = ctx.Pipe()
                    proc = ctx.Process(target=client_worker, args=(child, addr, core, role, a.study_dir, a.readers, a.requests))
                    proc.start()
                    child.close()
                    pool.append((proc, parent))
                    roles[role] = proc.pid
                    sockets[role] = parent
                    assert receive(parent) == "ready"
                def snap(label):
                    log(label, observe.snapshot(roles, addr[1]))
                def probe(label):
                    sockets["probe"].send(("probe", a.probe_seconds, a.probe_rate))
                    time.sleep(0.08 + 0.5 * a.probe_seconds)
                    snap(label + "_sample")
                    result = receive(sockets["probe"])
                    counts["completed_normal_get"] += result["completed"]
                    log(label, result)
                snap("empty")
                log("seed", rpc(sockets["readers"], "seed"))
                probe("normal_before")
                for i in range(a.cycles):
                    label = "cycle_" + str(i + 1)
                    snap(label + "_before")
                    log(label + "_fill", rpc(sockets["readers"], "fill"))
                    probe(label + "_normal_with_stalled")
                    snap(label + "_before_drain")
                    result = rpc(sockets["readers"], "drain")
                    counts["verified_large_get"] += result["large_replies_verified"]
                    log(label + "_drain", result)
                    snap(label + "_after_drain")
                    probe(label + "_normal_recovered")
                log("delete", rpc(sockets["readers"], "delete"))
                for _, conn in pool:
                    conn.send("exit")
                for role, (proc, _) in zip(("readers", "probe"), pool):
                    usage = reap(proc.pid)
                    cpu_s[role] = usage["user_s"] + usage["system_s"]
                    proc._popen.returncode = usage["exit"]  # preserve status for multiprocessing.cleanup
                    log(role + "_lifetime", usage)
                    assert usage["exit"] == 0
                    del roles[role]
                snap("closed_clients")
                # TIME_WAIT sockets may outlive both application FD sets.
                deadline = time.monotonic() + a.time_wait_seconds
                while True:
                    residual_counts = observe.transport(addr[1])
                    remaining = sum(v for k, v in residual_counts.items() if "_state_" in k and "_0a_" not in k)
                    if remaining == 0 or time.monotonic() >= deadline:
                        log("post_close_residual_tcp", {"count": remaining, "detail": residual_counts})
                        break
                    time.sleep(min(1, max(0, deadline - time.monotonic())))
                snap("same_server_before_exit")
                server.terminate()
                usage = reap(server.pid)
                cpu_s["server"] = usage["user_s"] + usage["system_s"]
                server.returncode = usage["exit"]
                log("server_lifetime_including_teardown", usage)
                assert counts['verified_large_get'] == a.cycles * a.readers * a.requests
                total = sum(counts.values())
                log("lifetime_accounting", {"completed_count": counts, "all_completed": total,
                    "cpu_ns_per_completed": {role: cpu * 1e9 / total for role, cpu in cpu_s.items()},
                    "server_plus_load_cpu_ns_per_completed": sum(cpu_s.values()) * 1e9 / total,
                    "startup_ping_client": "observer, reported separately"})
                snap_end = observe.snapshot({}, addr[1])
                log("all_exited", snap_end)
            finally:
                for proc, conn in pool:
                    if proc.is_alive():
                        proc.terminate()
                    proc.join(2)
                    conn.close()
        log("observer_lifetime", {"cpu_ns": time.process_time_ns() - proc_start})


if __name__ == "__main__":
    with open("/tmp/nazo-state-round5-timing.lock", "a") as timing_lock:
        fcntl.flock(timing_lock, fcntl.LOCK_EX)
        main()
