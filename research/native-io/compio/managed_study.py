"""Bounded Compio-managed receive buffers, compared on the same full-runtime executable."""
import itertools
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import time

from compare import BASE, COMPIO, HERE, digest, env, git, run


def build(tmp, upstream):
    tree = tmp / "source"
    subprocess.run(["git", "clone", "-q", "--shared", "--no-checkout", run.ROOT, tree], check=True)
    git(tree, "checkout", "-q", "--detach", BASE)
    subprocess.run([sys.executable, HERE / "full/apply.py", tree, upstream], check=True)
    src = tree / "crates/nazo-state-server/src"
    module = src / "compio_full.rs"
    contents = module.read_text()
    changes = {
        "mod owners;": 'mod owners;\n#[path = "compio_managed.rs"]\nmod managed;',
        "    loop {\n        if !peer.buffered": "    let mut reader = managed::Reader::new();\n    loop {\n        if !peer.buffered",
        "recv(peer, size).await?": "reader.receive(peer, size).await?",
        "recv(peer, cap.min(available)).await.is_err()": "reader.receive(peer, cap.min(available)).await.is_err()",
        "        peer.execute(db, |_| None)?;": "        peer.execute(db, |_| None)?;\n        reader.release(peer);",
        "    let mut driver = ProactorBuilder::new();": """    let mut driver = ProactorBuilder::new();
    let slots = std::env::var("NAZO_POOL_SLOTS").unwrap_or_else(|_| "8".into())
        .parse::<std::num::NonZeroU16>().map_err(io::Error::other)?;
    driver.buffer_pool_size(slots).buffer_pool_buffer_len(RECEIVE);""",
    }
    for before, after in changes.items():
        if contents.count(before) != 1:
            raise ValueError(f"unexpected runtime source at {before}")
        contents = contents.replace(before, after)
    module.write_text(contents)
    shutil.copyfile(HERE / "compio_managed.rs", src / "compio_managed.rs")
    shutil.copyfile(HERE.parent / "probe.rs", tree / "examples/io_probe.rs")
    target = tmp / "target"
    subprocess.run(["cargo", "build", "--release", "-p", "nazo-state-server", "--target-dir", target], cwd=tree, check=True)
    binary = target / "release" / ("nazo-state-server" + run.EXE)
    return binary, run.build(tree, target, "embedded", "managed-client")


def exhaust(binary):
    name = "managed-one-slot"
    path = run.OUT / f"{name}-service.log"
    offset = path.stat().st_size if path.exists() else 0
    rx = re.compile(r"pool-read copied=(\d+) managed=(\d+) busy=(\d+)")
    payload = bytes(range(256)) * 128
    packet = run.frame(b"SET", b"holder", payload)
    with env(NAZO_COMPIO_MANAGED="1", NAZO_POOL_SLOTS="1", NAZO_POOL_HOLD_TEST="1", NAZO_POOL_TRACE="1"):
        with run.launch(binary, name) as (port, _):
            # Allow the readiness peer to finish terminal close before claiming the only slot.
            with run.connect(port) as holder:
                holder.sendall(packet)
                run.expect(holder, b"+OK\r\n")
                with run.connect(port) as other:
                    wire = run.frame(b"SET", b"other", payload) + run.frame(b"GET", b"other")
                    for i in range(0, len(wire), 997):
                        other.sendall(wire[i:i + 997])
                    run.expect(other, b"+OK\r\n$32768\r\n" + payload + b"\r\n")
                # This connection's managed buffer is still retained.
                holder.sendall(run.frame(b"PING"))
                run.expect(holder, b"+PONG\r\n")
            deadline = time.monotonic() + 5
            while time.monotonic() < deadline:
                with path.open("rb") as log:
                    log.seek(offset)
                    observed = [tuple(map(int, v)) for v in rx.findall(log.read().decode(errors="replace"))]
                if any(busy and copied >= len(wire) for copied, _, busy in observed) and any(
                        managed and copied >= len(packet) for copied, managed, _ in observed):
                    break
                time.sleep(.02)
            else:
                raise RuntimeError(f"pool exhaustion did not exercise both paths: {observed}")
            with run.connect(port) as recovered:
                recovered.sendall(packet)
                run.expect(recovered, b"+OK\r\n")
    run.record(version=name, bounded_slots=1, fallback_verified=True,
               per_connection_copied_managed_busy=observed)


def upload_panel(binary, name, block):
    payloads = [run.frame(b"SET", b"upload", bytes([v])*65536) for v in (1, 2)]
    with run.launch(binary, name) as (port, proc), run.connect(port) as sock:
        for i in range(20):
            sock.sendall(payloads[i % 2])
            run.expect(sock, b"+OK\r\n")
        batches = 2048
        lat = []
        before = run.cpu_seconds(proc)
        start = time.perf_counter_ns()
        for i in range(batches):
            sent = time.perf_counter_ns()
            sock.sendall(payloads[i % 2])
            run.expect(sock, b"+OK\r\n")
            lat.append(time.perf_counter_ns() - sent)
        wall = time.perf_counter_ns() - start
        cpu = run.cpu_seconds(proc) - before
        lat.sort()
        run.record(version=name, mode="upload64k", round=block, count=batches, wall_ns=wall,
                   p99_ns=lat[(batches*99+99)//100-1], rss_after_bytes=proc.memory_info().rss,
                   **run.cpu_result(cpu, batches))


if __name__ == "__main__":
    upstream = Path(sys.argv[1]).resolve()
    assert git(upstream, "rev-parse", "HEAD") == COMPIO
    with tempfile.TemporaryDirectory() as stage:
        tmp = Path(stage)
        binary, probe = build(tmp, upstream)
        run.record(compio=COMPIO, managed_executable=digest(binary), platform=sys.platform)
        with env(NAZO_COMPIO_TIMER="lazy", NAZO_COMPIO_OWNERS="1"):
            exhaust(binary)
            for name in ("owned", "managed"):
                with env(NAZO_COMPIO_MANAGED="1" if name == "managed" else None):
                    run.controls(binary, name, tmp)
                    run.wal_control(binary, name, tmp, "sync")
                    run.idle_connections(binary, name)
            for block in range(6):
                for name in (("owned", "managed") if block % 2 == 0 else ("managed", "owned")):
                    with env(NAZO_COMPIO_MANAGED="1" if name == "managed" else None):
                        run.bench(binary, name, probe, block)
                        upload_panel(binary, name, block)
