#!/usr/bin/env python3
"""Linux x86_64 observer. Spawn within the workload PID and network namespaces."""
import argparse
import collections
import ctypes
import json
import os
import platform
from pathlib import Path
import socket
import struct
import time

PROC = Path("/proc")
HZ = os.sysconf("SC_CLK_TCK")
UAPI_MEM = ("rmem_alloc_B", "rcvbuf_limit_B", "wmem_alloc_B", "sndbuf_limit_B",
            "fwd_alloc_B", "wmem_queued_B", "optmem_B", "backlog_B", "drops")
LIBC = ctypes.CDLL(None, use_errno=True)


def numbered(path):
    return {line.split(":")[0]: int(line.split()[1])
            for line in path.read_text().splitlines() if line.split()[0].endswith(":")}


def sockmem(pid, root, port):
    seen = set()
    alloc = collections.Counter()
    errors = collections.Counter()
    inventory = list((root / "fd").iterdir())
    pfd = os.pidfd_open(pid)
    try:
        for item in inventory:
            try:
                target = os.readlink(item)
                if not target.startswith("socket:[") or target in seen:
                    continue
                fd = LIBC.syscall(438, pfd, int(item.name), 0)
                if fd < 0:
                    raise OSError(ctypes.get_errno(), "pidfd_getfd")
                try:
                    if target != f"socket:[{os.fstat(fd).st_ino}]":
                        errors["fd_reused"] += 1
                        continue
                    with socket.socket(fileno=os.dup(fd)) as sock:
                        if sock.family not in (socket.AF_INET, socket.AF_INET6):
                            continue
                        if sock.getsockopt(socket.SOL_SOCKET, socket.SO_PROTOCOL) != socket.IPPROTO_TCP:
                            continue
                        local_port = sock.getsockname()[1]
                        try:
                            peer_port = sock.getpeername()[1]
                        except OSError:
                            peer_port = None
                        if port not in (local_port, peer_port):
                            continue
                        data = sock.getsockopt(socket.SOL_SOCKET, 55, 36)  # SO_MEMINFO
                        alloc.update(dict(zip(UAPI_MEM, struct.unpack("=9I", data))))
                        seen.add(target)
                finally:
                    os.close(fd)
            except OSError as exc:
                errors[f"errno_{exc.errno}"] += 1
    finally:
        os.close(pfd)
    return {"fd_count": len(inventory), "tcp_fd_socket_count": len(seen),
            "socket_components_sum": dict(alloc), "fd_scan_errors": dict(errors)}


def process(pid, port):
    root = PROC / str(pid)
    result = {"pid": pid}
    try:
        fields = (root / "stat").read_text().rsplit(")", 1)[1].split()
        result.update(start_ticks=int(fields[19]), utime_ticks=int(fields[11]),
                      stime_ticks=int(fields[12]), minor_faults=int(fields[7]),
                      major_faults=int(fields[9]), threads=int(fields[17]), state=fields[0])
        if fields[0] == "Z":
            return result
    except (OSError, IndexError, ValueError) as exc:
        result["stat_error"] = str(exc)
    try:
        smaps = numbered(root / "smaps_rollup")
        result.update(rss_KiB=smaps["Rss"], pss_KiB=smaps["Pss"])
    except (OSError, KeyError, ValueError) as exc:
        result["smaps_error"] = str(exc)
    try:
        result["io"] = numbered(root / "io")
    except (OSError, ValueError) as exc:
        result["io_error"] = str(exc)
    try:
        result["fd_count"] = len(list((root / "fd").iterdir()))
        result.update(sockmem(pid, root, port))
    except (OSError, AttributeError) as exc:
        result["sockmem_error"] = str(exc)
    return result


def transport(port):
    totals = collections.Counter()
    for table in ("tcp", "tcp6"):
        path = PROC / "net" / table
        if not path.exists():
            continue
        for line in path.read_text().splitlines()[1:]:
            fields = line.split()
            local = int(fields[1].split(":")[1], 16)
            peer = int(fields[2].split(":")[1], 16)
            if port not in (local, peer):
                continue
            side = "server" if local == port else "client"
            state = int(fields[3], 16)
            totals[f"{side}_state_{state:02x}_count"] += 1
            if state != 10:  # LISTEN: queue depth has different units.
                tx, rx = (int(x, 16) for x in fields[4].split(":"))
                totals[f"{side}_tx_queue_B"] += tx
                totals[f"{side}_rx_queue_B"] += rx
    return dict(totals)


def snapshot(roles, port):
    start = time.monotonic_ns()
    result = {"mono_start_ns": start, "unix_ns": time.time_ns(),
              "cpu_hz": HZ, "observer_cpu_ns": time.process_time_ns(),
              "processes": {role: process(pid, port) for role, pid in roles.items()}}
    result["tcp_by_service_port"] = transport(port)
    result["sockstat_context"] = (PROC / "net/sockstat").read_text().strip().splitlines()
    result["guest_cpu_ticks"] = (PROC / "stat").read_text().splitlines()[0]
    result["mono_end_ns"] = time.monotonic_ns()
    return result


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--port", type=int, required=True)
    ap.add_argument("--pid", action="append", required=True, metavar="ROLE=PID")
    ap.add_argument("--duration", type=float, required=True)
    ap.add_argument("--interval", default=10, type=float)
    ap.add_argument("--output", required=True)
    args = ap.parse_args()
    if platform.machine() != "x86_64" or args.interval <= 0 or args.duration < 0:
        ap.error("x86_64, a positive interval and nonnegative duration are required")
    roles = dict((name, int(pid)) for name, pid in (item.rsplit("=", 1) for item in args.pid))
    identities = {}
    deadline = time.monotonic() + args.duration
    tick = time.monotonic()
    with open(args.output, "x", encoding="utf-8") as out:
        while True:
            data = snapshot(roles, args.port)
            for role, proc in data["processes"].items():
                if "start_ticks" in proc and identities.setdefault(role, proc["start_ticks"]) != proc["start_ticks"]:
                    data["processes"][role] = {"error": "PID reused"}
            print(json.dumps(data, separators=(",", ":")), file=out, flush=True)
            if tick >= deadline:
                break
            tick = min(tick + args.interval, deadline)
            time.sleep(max(0, tick - time.monotonic()))


if __name__ == "__main__":
    main()
