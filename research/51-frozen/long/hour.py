#!/usr/bin/env python3
"""Continuous real TCP load and resource recovery on one frozen candidate process."""
import argparse
import contextlib
import fcntl
import hashlib
import json
import os
from pathlib import Path
import signal
import socket
import statistics
import subprocess
import sys
import time

from observe import snapshot

SECONDS = 3600
IDLE = 384
ACTIVE = 64
PING = b"*1\r\n$4\r\nPING\r\n"
PONG = b"+PONG\r\n"
LOCK = "/tmp/nazo-state-round5-timing.lock"


def write_json(path, value):
    with path.open("x") as out:
        json.dump(value, out, indent=2, sort_keys=True)
        out.write("\n")


def connect(addr):
    s = socket.create_connection(addr, timeout=1)
    s.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
    return s


def ping(sock):
    sock.sendall(PING)
    buf = bytearray()
    while len(buf) < len(PONG):
        part = sock.recv(len(PONG) - len(buf))
        if not part:
            raise EOFError("partial PONG")
        buf.extend(part)
    if buf != PONG:
        raise ValueError(f"invalid PING response {buf!r}")


def binary_sha(path):
    digest = hashlib.sha256()
    with path.open("rb") as inp:
        for block in iter(lambda: inp.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def children_cpu():
    u = os.times()
    return u.children_user + u.children_system


def stop(proc):
    if proc.poll() is None:
        proc.terminate()
        try:
            proc.wait(8)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait()


def digest_probe(entries):
    return {key: {"count": len(entries), "median_ns": int(statistics.median(values)),
                  "max_ns": max(values)} for key, values in
            ((k, [e[k] for e in entries]) for k in ("generator_ns", "tcp_ns", "e2e_ns"))
            if values}


def run(args):
    seconds = args.admission_seconds or SECONDS
    target = args.out
    target.parent.mkdir(parents=True, exist_ok=True)
    target.mkdir(exist_ok=False)
    cpus = list(map(int, args.workers.split(",")))
    allowed = os.sched_getaffinity(0)
    selected = [args.server_core, args.producer, *cpus]
    if not 1 <= len(cpus) <= 4 or len(set(selected)) != len(selected) or not set(selected) <= allowed:
        raise ValueError(f"need distinct server, producer, and 1–4 worker CPUs; available={sorted(allowed)}")
    if args.observer_core is not None:
        if args.observer_core not in allowed or args.observer_core in selected:
            raise ValueError("observer CPU must be allowed and outside the load CPUs")
        os.sched_setaffinity(0, {args.observer_core})
    contract = {
        "source": args.source, "mode": args.mode, "durable_dir": str(args.durable_dir) if args.durable_dir else None,
        "phase": "admission" if args.admission_seconds else "continuous_hour",
        "candidate_sha256": binary_sha(args.candidate), "load_sha256": binary_sha(args.load),
        "runner_sha256": binary_sha(Path(__file__)), "observation_sha256": binary_sha(Path(__file__).with_name("observe.py")),
        "argv": sys.argv, "allowed_cpus_before_pinning": sorted(allowed),
        "orchestrator_affinity": sorted(os.sched_getaffinity(0)),
        "observer_has_dedicated_cpu": args.observer_core is not None,
        "clock_ticks_per_second": os.sysconf("SC_CLK_TCK"), "seconds": seconds, "rate": args.rate,
        "active_load": ACTIVE, "idle_extra": IDLE, "additional_connections":
        "one driver setup/oracle control, one 1 Hz PING sentinel; localhost",
        "dataset": "8192 binary keys, 64-byte values, private per-client key slices, 80/20 GET/SET, seed 0x7700",
        "per_minute": "sentinel samples, process/resource deltas including observer, TCP inventory; main HDR emitted only at completion",
        "delivery_gate": "3600 s offered in the pinned Rust driver; zero dropped/errors, all completed, 8192-key oracle, cutoff >= 99.9%",
        "resource_gate": "listener-only server FD baseline recovered by +65s; port payload queues empty; median process PSS late (50-59min) minus warm (10-19min) <= max(5%,1MiB server / 8MiB load); no invalid or skipped sentinel",
        "latency_gate": "report P95/P99/P99.9 for the five original driver stages; no numerical SLA proposed without user target; no per-minute driver quantiles inferred from sentinel",
        "accounting": "separate full service/driver/observer process CPU; CPU charged as softirq outside these PIDs is not assigned; SO_MEMINFO components overlap and buffer limits are settings",
        "cpu_note": "server and client setup/cleanup, verification and the final 65s recovery are charged through full-lifecycle accounting; the main Rust measurement is reported separately",
    }
    write_json(target/"contract.json", contract)
    role = {"orchestrator": os.getpid()}
    small = []
    failures = []
    skipped = 0
    total_probes = 0
    summary = {}
    with open(LOCK, "a") as lock, (target/"samples.jsonl").open("x") as events:
        fcntl.flock(lock, fcntl.LOCK_EX)

        def emit(phase, **extra):
            print(json.dumps(dict(phase=phase, **extra), separators=(",", ":")), file=events, flush=True)

        def observe(phase, port, minute=None, **extra):
            data = snapshot(role, port)
            emit(phase, minute=minute, **extra, **data)
            return data

        with socket.socket() as reserve:
            reserve.bind(("127.0.0.1", 0))
            port = reserve.getsockname()[1]
        addr = ("127.0.0.1", port)
        before_self, before_children = time.process_time(), children_cpu()
        service_args = ["taskset", "-c", str(args.server_core), str(args.candidate), f"127.0.0.1:{port}", "512"]
        if args.mode == "sync":
            args.durable_dir.mkdir(parents=True, exist_ok=False)
            service_args.append(str(args.durable_dir))
        with (target/"service.log").open("xb") as log:
            svc = subprocess.Popen(service_args,
                                   stdin=subprocess.DEVNULL, stdout=log, stderr=log)
            role["server"] = svc.pid
            try:
                startup = time.monotonic() + 8
                while True:
                    try:
                        with connect(addr) as probe:
                            ping(probe)
                        break
                    except OSError:
                        if svc.poll() is not None or time.monotonic() >= startup:
                            raise
                        time.sleep(.03)
                time.sleep(.2)
                live_sha = binary_sha(Path(f"/proc/{svc.pid}/exe"))
                if live_sha != contract["candidate_sha256"]:
                    raise RuntimeError("running service hash differs from recorded file")
                emit("service_identity", executable_sha256=live_sha, argv=service_args, wall_time_ns=time.time_ns())
                baseline = observe("listener_baseline", port)
                with contextlib.ExitStack() as clients:
                    for _ in range(IDLE):
                        ping(clients.enter_context(connect(addr)))
                    sentinel = clients.enter_context(connect(addr))
                    ping(sentinel)
                    observe("idle_ready", port)
                    worker_list = ",".join(str(cpus[i % len(cpus)]) for i in range(ACTIVE))
                    command = [str(args.load), f"127.0.0.1:{port}", str(svc.pid), "mix", "64",
                               str(args.rate), str(seconds*1000), str(args.producer), worker_list, str(0x7700)]
                    usage0 = children_cpu()
                    with (target/"driver.json").open("xb") as stdout, (target/"driver.err").open("xb") as stderr:
                        origin = time.monotonic_ns()
                        load = subprocess.Popen(command, stdin=subprocess.DEVNULL, stdout=stdout, stderr=stderr)
                        role["load"] = load.pid
                        try:
                            window = []
                            due = origin + 1_000_000_000
                            next_window = 1
                            while load.poll() is None:
                                if svc.poll() is not None:
                                    raise RuntimeError("server exited during load")
                                if time.monotonic_ns() > origin+(seconds+300)*1_000_000_000:
                                    raise TimeoutError("full driver run did not finish within drain allowance")
                                time.sleep(max(0., (due-time.monotonic_ns())/1e9))
                                start = time.monotonic_ns()
                                try:
                                    ping(sentinel)
                                    end = time.monotonic_ns()
                                    window.append({"generator_ns": start-due, "tcp_ns": end-start, "e2e_ns": end-due})
                                    total_probes += 1
                                except (OSError, EOFError, ValueError) as exc:
                                    failures.append(str(exc))
                                    emit("sentinel_error", mono_ns=start, error=str(exc))
                                    sentinel.close()
                                    sentinel = clients.enter_context(connect(addr))
                                due += 1_000_000_000
                                while due <= time.monotonic_ns():
                                    skipped += 1
                                    due += 1_000_000_000
                                if time.monotonic_ns() >= origin+next_window*60_000_000_000:
                                    d = observe("minute", port, next_window, sentinel=digest_probe(window),
                                                sentinel_skipped_cumulative=skipped, sentinel_errors_cumulative=len(failures))
                                    small.append((next_window, d["processes"]))
                                    print(f"minute={next_window} sentinel_count={len(window)} "
                                          f"server_pss_KiB={d['processes']['server'].get('pss_KiB')}", flush=True)
                                    window = []
                                    next_window += 1
                            emit("sentinel_partial_window", values=digest_probe(window))
                            if load.returncode:
                                raise RuntimeError(f"driver exit {load.returncode}; see driver.err")
                        finally:
                            stop(load)
                            del role["load"]
                    load_cpu = children_cpu()-usage0
                    raw = json.loads((target/"driver.json").read_text())
                    observe("load_drained_oracle_complete", port)
                released = time.monotonic()
                for after in ((1,) if args.admission_seconds else (1, 12, 65)):
                    time.sleep(max(0., released+after-time.monotonic()))
                    post = observe(f"after_close_{after}s", port)
                # Probe after the terminal resource snapshot so its socket is not charged as residual.
                with connect(addr) as control:
                    ping(control)
                fd_before = baseline["processes"]["server"].get("fd_count")
                fd_after = post["processes"]["server"].get("fd_count")
                drift = {}
                for name, tolerance in (("server", 1024), ("load", 8192)):
                    avgs = []
                    for lo, hi in ((10,19),(50,59)):
                        values = [p[name]["pss_KiB"] for minute,p in small if lo<=minute<=hi and "pss_KiB" in p[name]]
                        avgs.append(statistics.median(values) if len(values)==10 else None)
                    first,last = avgs
                    drift[name] = dict(warm_KiB=first,late_KiB=last,pass_gate=(
                        first is not None and last is not None and last-first <= max(tolerance,.05*first)))
                queues = post["tcp_by_service_port"]
                delivery = (raw["offered"] == seconds*args.rate == raw["completed"] and
                            raw["wall_ns"] >= seconds*10**9 and
                            raw["errors"] == raw["dropped"] == 0 and raw["oracle_keys"] == 8192 and
                            raw["before_cutoff"] >= .999*raw["offered"])
                idle_recovered = (queues.get("server_state_0a_count") == 1 and fd_before is not None and fd_before == fd_after and
                                  all(queues.get(side+"_state_01_count", 0) == 0 for side in ("server","client"))
                                  and all(queues.get(side+"_"+way+"_queue_B", 0) == 0 for side in ("server","client") for way in ("tx","rx")))
                summary.update(delivery_gate=delivery, additional_cutoff_9999=(raw["before_cutoff"] >= .9999*raw["offered"]), baseline_server_fd=fd_before, recovery_server_fd=fd_after,
                               fd_queue_recovery_gate=idle_recovered, pss_drift=drift, sentinel_ok=total_probes,
                               sentinel_errors=failures, sentinel_skipped=skipped, load_process_lifecycle_cpu_s=load_cpu,
                               selected_rate=args.rate, server_port=port)
            finally:
                stop(svc)
        child_s = children_cpu()-before_children
        summary.update(orchestrator_lifecycle_cpu_s=time.process_time()-before_self,
                       service_lifecycle_cpu_s=child_s-summary["load_process_lifecycle_cpu_s"])
    write_json(target/"summary.json",summary)
    print(json.dumps(summary,indent=2), flush=True)
    if args.admission_seconds:
        return 0 if summary["delivery_gate"] else 1
    return 0 if (summary["delivery_gate"] and summary["fd_queue_recovery_gate"] and not failures and
                 not skipped and all(v["pass_gate"] for v in summary["pss_drift"].values())) else 1


def main():
    p = argparse.ArgumentParser(description=__doc__)
    for name in ("candidate","load","out"):
        p.add_argument("--"+name,type=Path,required=True)
    for name in ("server-core","producer"):
        p.add_argument("--"+name,type=int,required=True)
    p.add_argument("--workers",required=True)
    p.add_argument("--rate",type=int,default=40000)
    p.add_argument("--observer-core",type=int)
    p.add_argument("--source", required=True)
    p.add_argument("--mode", choices=("memory","sync"), required=True)
    p.add_argument("--durable-dir",type=Path)
    p.add_argument("--admission-seconds", type=int, choices=(5,30))
    args = p.parse_args()
    if (args.mode == "sync") != (args.durable_dir is not None):
        p.error("a unique new durable directory is required for Sync")
    if len(args.source) != 40 or any(c not in "0123456789abcdef" for c in args.source):
        p.error("supply the verified full frozen commit")
    args.candidate, args.load = args.candidate.resolve(), args.load.resolve()
    if args.rate <= 0:
        p.error("rate must be positive")
    # Keep process-global cleanup active on an ordinary SIGTERM.
    signal.signal(signal.SIGTERM, lambda signum, frame: sys.exit(128+signum))
    return run(args)


if __name__ == "__main__":
    sys.exit(main())
