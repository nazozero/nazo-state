"""Compare three real Linux TCP servers, rotating trial order on one host."""
import argparse
import csv
import hashlib
import json
import os
import platform
import re
import socket
import subprocess
import tempfile
import time
from pathlib import Path
from statistics import median

SMAPS_HEADER = re.compile(r"^[0-9a-f]+-[0-9a-f]+\s+\S+\s+\S+\s+(\S+)\s+(\d+)\s*(.*)$")


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def memory(pid, binary):
    sums = {"server": 0, "anon": 0, "other": 0}
    stat = binary.stat()
    for line in Path(f"/proc/{pid}/smaps").read_text().splitlines():
        if match := SMAPS_HEADER.match(line):
            device, inode, _ = match.groups()
            major, minor = [int(x, 16) for x in device.split(":")]
            if int(inode) == stat.st_ino and os.makedev(major, minor) == stat.st_dev:
                kind = "server"
            elif int(inode) == 0:
                kind = "anon"
            else:
                kind = "other"
        elif line.startswith("Pss:"):
            sums[kind] += int(line.split()[1])
    rollup = Path(f"/proc/{pid}/smaps_rollup").read_text().splitlines()
    sums["pss"] = int(next(row.split()[1] for row in rollup if row.startswith("Pss:")))
    return sums


def cpu_ticks(pid):
    # utime and stime are process tick counts, including former worker threads.
    fields = Path(f"/proc/{pid}/stat").read_text().rsplit(")", 1)[1].split()
    return int(fields[11]) + int(fields[12])


def counters(port, total, cpus):
    # This hits the compact conditional read/modify/write path removed by the candidate.
    # Each 64-command pipeline increments each key once. Check all numeric replies.
    keys = [f"{i:08}".encode() for i in range(64)]
    request = b"".join(b"*2\r\n$4\r\nINCR\r\n$8\r\n" + k + b"\r\n" for k in keys)
    affinity = os.sched_getaffinity(0)
    os.sched_setaffinity(0, cpus)
    try:
        with socket.create_connection(("127.0.0.1", int(port)), timeout=30) as sock:
            with sock.makefile("rb") as stream:
                sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
                sock.sendall(request)
                assert stream.read(4 * 64) == b":1\r\n" * 64
                start = time.perf_counter_ns()
                for i in range(total // 64):
                    expected = f":{i + 2}\r\n".encode() * 64
                    sock.sendall(request)
                    if stream.read(len(expected)) != expected:
                        raise RuntimeError("counter reply mismatch")
                elapsed = time.perf_counter_ns() - start
    finally:
        os.sched_setaffinity(0, affinity)
    return {"ops": total, "elapsed_ns": elapsed}


def trial(args, name, binary, sha, case, round_id, client, server_cpus, client_cpus):
    mode = case.split("-")[0]
    with tempfile.TemporaryDirectory(dir=args.scratch) as work:
        cmd = ["taskset", "-c", ",".join(map(str, server_cpus)), binary, "127.0.0.1:0", "4"]
        if mode != "memory":
            cmd.extend([Path(work) / "state", mode])
        server = subprocess.Popen(cmd, stdout=subprocess.PIPE, text=True)
        try:
            port = server.stdout.readline().strip().rsplit(":", 1)[-1]
            if not port.isnumeric():
                raise RuntimeError("server did not report its port")
            row = dict(round=round_id, variant=name, sha256=sha, case=case)
            row.update({"idle_" + k: v for k, v in memory(server.pid, binary).items()})
            before = cpu_ticks(server.pid)
            if case.endswith("-counter"):
                result = counters(port, args.compact_ops, client_cpus)
            else:
                pattern = "same" if mode == "sync" else "changing"
                result = json.loads(subprocess.check_output(
                    [client, port, str(args.count), "shared", pattern], timeout=90))
            row["cpu_ticks"] = cpu_ticks(server.pid) - before
            row.update(result)
            row.update({"after_" + k: v for k, v in memory(server.pid, binary).items()})
            return row
        finally:
            server.terminate()
            server.wait(timeout=15)


def summarize(dest, rows):
    cases = list(dict.fromkeys(r["case"] for r in rows))
    with (dest / "summary.csv").open("w") as out:
        writer = csv.writer(out)
        writer.writerow(["case", "comparison", "metric", "pairs", "median_ratio",
                         "min_ratio", "max_ratio", "median_delta", "candidate_lower"])
        for case in cases:
            arm = {(r["round"], r["variant"]): r for r in rows if r["case"] == case}
            rounds = sorted({i for i, _ in arm})
            for a, b in [("prior", "main"), ("candidate", "main"), ("candidate", "prior")]:
                pairs = [(arm[i, a], arm[i, b]) for i in rounds]
                for m in ["elapsed_ns", "cpu_ticks", "p99_ns", "p999_ns", "idle_pss",
                          "after_server", "after_anon", "after_other", "after_pss"]:
                    if m not in pairs[0][0]:
                        continue
                    valid = [(x[m], y[m]) for x, y in pairs if y[m] != 0]
                    if not valid:
                        continue
                    ratios = [x / y for x, y in valid]
                    writer.writerow([case, a + "/" + b, m, len(valid), median(ratios),
                                     min(ratios), max(ratios), median(x-y for x, y in valid),
                                     sum(x < y for x, y in valid)])


def main():
    arg = argparse.ArgumentParser(description=__doc__)
    for arm in ["main", "prior", "candidate"]:
        arg.add_argument(arm, type=Path)
    arg.add_argument("output", type=Path)
    arg.add_argument("--scratch", type=Path, help="filesystem used for WAL files")
    arg.add_argument("--rounds", type=int, default=6)
    arg.add_argument("--count", type=int, default=256, help="timed hot SETs per client")
    arg.add_argument("--compact-ops", type=int, default=32768)
    args = arg.parse_args()
    if args.rounds < 1 or args.count < 1 or args.compact_ops < 64 or args.compact_ops % 64:
        arg.error("rounds and count must be positive and compact-ops a positive multiple of 64")
    args.output.mkdir(parents=True, exist_ok=True)
    args.scratch = args.scratch or args.output
    args.scratch.mkdir(parents=True, exist_ok=True)
    allowed = sorted(os.sched_getaffinity(0))
    servers = allowed[:max(2, min(4, len(allowed) // 2))]
    clients = (allowed[len(servers):] or allowed)[:4]
    arms = [(s, getattr(args, s).resolve()) for s in ["main", "prior", "candidate"]]
    identities = {s: digest(p) for s, p in arms}
    source = Path(__file__).resolve().parent.parent / "puts.cc"
    with tempfile.TemporaryDirectory() as temp:
        client_source = Path(temp) / "puts.cc"
        client = Path(temp) / "puts"
        code = source.read_text()
        old = "CPU_SET(4+i,&cpus);"
        if code.count(old) != 1:
            raise RuntimeError("changed client affinity implementation")
        cpu_list = ",".join(str(clients[i % len(clients)]) for i in range(4))
        client_source.write_text(code.replace(old, "const int ids[]={" + cpu_list + "}; CPU_SET(ids[i],&cpus);"))
        subprocess.run(["c++", "-std=c++20", "-O2", "-pthread", client_source, "-o", client], check=True)
        identity = {"elf": identities, "size": subprocess.check_output(
            ["size"] + [p for _, p in arms], text=True),
            "host": platform.uname()._asdict(), "allowed_cpus": allowed, "server_cpus": servers,
            "client_cpus": [clients[i % len(clients)] for i in range(4)],
            "clock_ticks_per_second": os.sysconf("SC_CLK_TCK"), "rounds": args.rounds,
            "timed_sets_per_client": args.count, "timed_counter_commands": args.compact_ops,
            "filesystem": subprocess.check_output(["stat", "-f", "-c", "%T", args.scratch], text=True).strip(),
            "original_client_sha256": digest(source), "client_sha256": digest(client),
            "adapted_client_source_sha256": digest(client_source), "driver_sha256": digest(Path(__file__))}
        (args.output / "identity.json").write_text(json.dumps(identity, indent=2) + "\n")
        rows = []
        with (args.output / "processes.jsonl").open("w") as raw:
            for i in range(args.rounds):
                order = arms[i % 3:] + arms[:i % 3]
                if i // 3 % 2:
                    order.reverse()
                for case in ["memory-set", "write-set", "sync-set", "memory-counter"]:
                    for name, binary in order:
                        row = trial(args, name, binary, identities[name], case, i, client, servers, clients)
                        raw.write(json.dumps(row) + "\n")
                        raw.flush()
                        rows.append(row)
        summarize(args.output, rows)


if __name__ == "__main__":
    main()
