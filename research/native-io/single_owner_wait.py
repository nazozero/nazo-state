"""Measure the single Memory reactor's speculative readiness polls on native hosts."""
import argparse
import hashlib
import itertools
import json
import os
import platform
import shutil
import statistics
import subprocess
import tempfile
import time
from pathlib import Path
from unittest.mock import patch

import run


# The same service executable runs all three arms. The setting is read once per owner.
ARMS = ("spin", "park", "spin-repeat")
ORDERS = list(itertools.permutations(ARMS))
# Depth, post-reply pause target in microseconds, batches.
PANELS = ((1, 0, 16_000), (16, 0, 8_000), (1, 250, 4_096), (1, 2_000, 2_048))
BASE = "9adddd0c39ce608e2e2b90dc70ddbcd242be2580"


def build(tmp, rev):
    tree = tmp / "source"
    subprocess.run(["git", "clone", "-q", "--shared", "--no-checkout", str(run.ROOT), str(tree)], check=True)
    subprocess.run(["git", "checkout", "-q", "--detach", rev], cwd=tree, check=True)
    reactor = tree / "crates/nazo-state-server/src/reactor.rs"
    source = reactor.read_text(encoding="utf8")
    before = "let poll_after_io = !E::MAY_BLOCK && matches!(source, admission::Source::Listener(_));"
    if source.count(before) != 1:
        raise ValueError("single-owner polling condition changed; inspect the measured revision")
    reactor.write_text(source.replace(before, before[:-1] +
                       ' && std::env::var_os("NAZO_RESEARCH_PARK").is_none();'), encoding="utf8")
    shutil.copyfile(run.ROOT / "research/native-io/probe.rs", tree / "examples/io_probe.rs")
    target = tmp / "build"
    binary = run.build(tree, target, "server", "single-owner")
    probe = run.build(tree, target, "embedded", "single-client")
    return binary, probe


def exchange(sock, request, expected):
    sock.sendall(request)
    run.expect(sock, expected)


def measure(binary, probe, arm, depth, pause_us, batches):
    with patch.dict(os.environ), run.contextlib.ExitStack() as stack:
        if arm == "park":
            os.environ["NAZO_RESEARCH_PARK"] = "1"
        else:
            os.environ.pop("NAZO_RESEARCH_PARK", None)
        port, server = stack.enter_context(run.launch(binary, arm, limit=1))
        if depth == 1 and not pause_us:
            row = run.metered_probe([str(probe), "tcp-single", f"127.0.0.1:{port}", str(batches), "24"], server)
            return dict(row, client="rust", batches=batches)
        sock = stack.enter_context(run.connect(port))
        value = b"v" * 24
        exchange(sock, run.frame(b"SET", b"k", value), b"+OK\r\n")
        packet = run.frame(b"GET", b"k") * depth
        expected = (b"$24\r\n" + value + b"\r\n") * depth
        for _ in range(64):
            exchange(sock, packet, expected)
        samples = []
        gaps = []
        cpu = run.cpu_seconds(server)
        start = previous = time.perf_counter_ns()
        for _ in range(batches):
            if pause_us:
                time.sleep(pause_us / 1_000_000)
            sent = time.perf_counter_ns()
            exchange(sock, packet, expected)
            received = time.perf_counter_ns()
            gaps.append(sent - previous)
            samples.append(received - sent)
            previous = received
        wall = previous - start
        cpu = run.cpu_seconds(server) - cpu
        rss = server.memory_info().rss
        samples.sort()
        gaps.sort()
        p99_index = (len(samples) * 99 + 99) // 100 - 1
        return dict(client="python", batches=batches, count=batches * depth, samples=batches,
                    p99_ns=samples[p99_index], p50_gap_ns=statistics.median(gaps),
                    p99_gap_ns=gaps[p99_index], wall_ns=wall, rss_after_bytes=rss,
                    **run.cpu_result(cpu, batches * depth))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--ref", default=BASE)
    parser.add_argument("--output", type=Path, default=run.OUT / "single-owner-wait.jsonl")
    args = parser.parse_args()
    rev = subprocess.check_output(["git", "rev-parse", args.ref], cwd=run.ROOT, text=True).strip()
    args.output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as tmp, args.output.open("w", encoding="utf8") as result:
        def record(**row):
            data = json.dumps(row, sort_keys=True)
            print(data, flush=True)
            print(data, file=result, flush=True)

        binary, probe = build(Path(tmp), rev)
        record(revision=rev, platform=platform.platform(), machine=platform.machine(), cpus=os.cpu_count(),
               server_sha256=hashlib.sha256(binary.read_bytes()).hexdigest(),
               client_sha256=hashlib.sha256(probe.read_bytes()).hexdigest())
        rows = {}
        for round_id, order in enumerate(ORDERS):
            offset = round_id % len(PANELS)
            for depth, pause_us, batches in PANELS[offset:] + PANELS[:offset]:
                for slot, arm in enumerate(order):
                    row = measure(binary, probe, arm, depth, pause_us, batches)
                    rows[depth, pause_us, round_id, arm] = row
                    record(round=round_id, slot=slot, arm=arm, depth=depth, pause_us=pause_us, **row)
        for depth, pause_us, _ in PANELS:
            for arm in ("park", "spin-repeat"):
                pairs = [(rows[depth, pause_us, r, arm], rows[depth, pause_us, r, "spin"]) for r in range(len(ORDERS))]
                medians = {}
                for field in ("wall_ns", "p99_ns", "cpu_ns_per_op", "rss_after_bytes"):
                    name = "throughput" if field == "wall_ns" else field
                    ratios = [b[field] / a[field] if field == "wall_ns" else a[field] / b[field]
                              for a, b in pairs if a[field] and b[field]]
                    medians[name] = statistics.median(ratios) if ratios else None
                record(depth=depth, pause_us=pause_us, comparison=f"{arm}/spin", median_paired=medians)


if __name__ == "__main__":
    main()
