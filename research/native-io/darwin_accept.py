"""Measure the Darwin listener's EVFILT_READ backlog on the real dispatcher."""
from concurrent.futures import ThreadPoolExecutor
import hashlib
import itertools
import json
import os
from pathlib import Path
import socket
import statistics
import subprocess
import tempfile
import threading
import time
from unittest.mock import patch

import run

BASE = "9adddd0c39ce608e2e2b90dc70ddbcd242be2580"


def replace(path, before, after):
    data = path.read_text()
    if data.count(before) != 1:
        raise RuntimeError(f"source context changed: {path}")
    path.write_text(data.replace(before, after))


def build(tmp):
    tree = tmp / "tree"
    subprocess.run(["git", "clone", "-q", "--shared", "--no-checkout", str(run.ROOT), str(tree)], check=True)
    subprocess.run(["git", "checkout", "-q", "--detach", BASE], cwd=tree, check=True)
    source = tree / "crates/nazo-state-server/src"
    replace(source / "native_io/darwin.rs", "    pub(crate) fn events(&self)",
            """    pub(crate) fn accept_quota(&self, n: usize) -> usize {
        self.events[..n].iter().find(|e| e.udata.is_null() && e.filter == libc::EVFILT_READ
            && e.flags & libc::EV_ERROR == 0).map_or(1, |e| e.data.clamp(1, 16) as usize)
    }

    pub(crate) fn events(&self)""")
    replace(source / "admission.rs", """        let next_socket = || loop {
            let count = accept_poll.wait(-1)?;""", """        let (mut left, mut waits, mut accepts) = (0, 0usize, 0usize);
        let quota = std::env::var_os("NAZO_STUDY_BACKLOG").is_some();
        let count_calls = std::env::var_os("NAZO_STUDY_COUNT").is_some();
        let next_socket = || loop {
            if left == 0 {
            let count = accept_poll.wait(-1)?;
            if count_calls { waits += 1; }
            left = if quota { accept_poll.accept_quota(count) } else { 1 };""")
    replace(source / "admission.rs", """            match listener.accept() {
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => continue,
                result => break result.map(|(s, _)| s),
            }""", """            }
            left -= 1;
            match listener.accept() {
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => { left = 0; continue },
                Ok((s, _)) => {
                    if count_calls {
                        accepts += 1;
                        if accepts % 256 == 0 { eprintln!("ACCEPT_COUNTS {accepts} {waits}"); }
                    }
                    break Ok(s)
                },
                Err(e) => break Err(e),
            }""")
    return run.build(tree, tmp / "target", "server", "backlog")


def churn(binary, arm, clients, count_calls=False):
    with patch.dict(os.environ):
        for key, active in (("NAZO_STUDY_BACKLOG", arm == "quota"), ("NAZO_STUDY_COUNT", count_calls)):
            if active:
                os.environ[key] = "1"
            else:
                os.environ.pop(key, None)
        label = f"accept-{arm}-{clients}" + ("-count" if count_calls else "")
        with run.launch(binary, label, limit=128) as (port, server):
            def connect_ping():
                with socket.create_connection(("127.0.0.1", port), timeout=5) as sock:
                    sock.sendall(b"*1\r\n$4\r\nPING\r\n*1\r\n$4\r\nQUIT\r\n")
                    run.expect(sock, b"+PONG\r\n+OK\r\n")
                    if sock.recv(1) != b"":
                        raise RuntimeError("server did not close after QUIT")

            # Only the first connection of each measured thread is synchronized.
            batches = 2048 // clients
            started = threading.Barrier(clients + 1)
            def client():
                samples = []
                started.wait(10)
                for _ in range(batches):
                    t = time.perf_counter_ns()
                    connect_ping()
                    samples.append(time.perf_counter_ns() - t)
                return samples

            for _ in range(32):
                connect_ping()
            with ThreadPoolExecutor(max_workers=clients) as pool:
                jobs = [pool.submit(client) for _ in range(clients)]
                before = run.cpu_seconds(server)
                t = time.perf_counter_ns()
                started.wait(10)
                samples = sorted(value for job in jobs for value in job.result())
                wall = time.perf_counter_ns() - t
                cpu = run.cpu_seconds(server) - before
            n = len(samples)
            if count_calls:
                tail = [l for l in (run.OUT / f"{label}-service.log").read_text().splitlines()
                        if l.startswith("ACCEPT_COUNTS ")][-1]
                _, accepts, waits = tail.split()
                return dict(accepts=int(accepts), waits=int(waits))
            return dict(count=n, ops=n * 1e9 / wall, p99_ns=samples[(99*n+99)//100-1],
                        rss_bytes=server.memory_info().rss, **run.cpu_result(cpu, n))


def main():
    with tempfile.TemporaryDirectory() as tmp:
        binary = build(Path(tmp))
        run.record(accept_binary=hashlib.sha256(binary.read_bytes()).hexdigest(), revision=BASE)
        order = list(itertools.permutations(("one", "quota", "repeat")))
        rows = {}
        for round_id, arms in enumerate(order):
            for clients in (1, 16):
                for arm in arms:
                    row = churn(binary, arm, clients)
                    rows[round_id, clients, arm] = row
                    run.record(round=round_id, clients=clients, arm=arm, **row)
        for clients in (1, 16):
            for arm in ("one", "quota"):
                run.record(clients=clients, arm=arm, counter=churn(binary, arm, clients, True))
            for arm in ("repeat", "quota"):
                ratios = {}
                for field in ("ops", "p99_ns", "cpu_ns_per_op", "rss_bytes"):
                    pairs = [(rows[i, clients, arm][field], rows[i, clients, "one"][field]) for i in range(len(order))]
                    values = [a/b for a,b in pairs if a and b]
                    ratios[field] = statistics.median(values) if values else None
                run.record(clients=clients, comparison=f"{arm}/one", median_paired=ratios)


if __name__ == "__main__":
    main()
