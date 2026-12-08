"""Same executable A/A and parking on fixed open-loop monotonic arrival times."""
import hashlib
import itertools
import json
import os
from pathlib import Path
import platform
import statistics
import subprocess as sp
import tempfile
from unittest.mock import patch

import psutil
import run
from single_owner_wait import BASE


HERE = Path(__file__).resolve().parent
PANELS = [(2000, 1000, 1), (250, 8000, 1), (125, 16000, 16)]
ARMS = ("current", "park", "repeat")


def build(tmp):
    tree = tmp / "src"
    sp.run(["git", "clone", "-q", "--shared", "--no-checkout", run.ROOT, tree], check=True)
    sp.run(["git", "checkout", "-q", "--detach", BASE], cwd=tree, check=True)
    reactor = tree / "crates/nazo-state-server/src/reactor.rs"
    source = reactor.read_text()
    before = "let poll_after_io = !E::MAY_BLOCK && matches!(source, admission::Source::Listener(_));"
    assert source.count(before) == 1
    reactor.write_text(source.replace(before, before[:-1] +
                        ' && std::env::var_os("NAZO_RESEARCH_PARK").is_none();'))
    binary = run.build(tree, tmp / "target", "server", "fixed-arrival")
    client = tmp / "fixed-arrival-client"
    sp.run(["rustc", "--edition=2024", "-O", HERE / "fixed_arrival.rs", "-o", client], check=True)
    return binary, client


def measure(server, client, arm, panel):
    gap, slots, depth = panel
    with patch.dict(os.environ):
        if arm == "park":
            os.environ["NAZO_RESEARCH_PARK"] = "1"
        else:
            os.environ.pop("NAZO_RESEARCH_PARK", None)
        with run.launch(server, "steady-" + arm, limit=1) as (port, service):
            args = [client, f"127.0.0.1:{port}", str(gap), str(slots), str(depth)]
            with sp.Popen(args, stdout=sp.PIPE, stdin=sp.PIPE, text=True) as proc:
                try:
                    assert proc.stdout.readline().strip() == "READY"
                    peer = psutil.Process(proc.pid)
                    cpu = run.cpu_seconds(service), run.cpu_seconds(peer)
                    proc.stdin.write("go\n")
                    proc.stdin.flush()
                    assert proc.stdout.readline().strip() == "DONE"
                    used = run.cpu_seconds(service) - cpu[0], run.cpu_seconds(peer) - cpu[1]
                    proc.stdin.write("report\n")
                    proc.stdin.flush()
                    row = json.loads(proc.stdout.readline())
                    assert proc.wait(timeout=10) == 0
                finally:
                    if proc.poll() is None:
                        proc.kill()
            assert row["delivered"] + row["dropped"] == row["planned"] == slots * depth
            for who, seconds in zip(("server", "client"), used):
                row[f"{who}_cpu_ns_per_op"] = seconds * 1e9 / row["delivered"]
                row[f"{who}_cpu_seconds"] = seconds
            row["fixed_window_delivered_per_s"] = row["delivered"] * 1e6 / (slots * gap)
            return row


def main(tmp):
    server, client = build(tmp)
    run.record(ref=BASE, host=platform.platform(), cpus=os.cpu_count(),
               server_sha256=hashlib.sha256(server.read_bytes()).hexdigest(),
               client_sha256=hashlib.sha256(client.read_bytes()).hexdigest())
    rows = {}
    for block, order in enumerate(itertools.permutations(ARMS)):
        for panel in PANELS[block % 3:] + PANELS[:block % 3]:
            gap, _, depth = panel
            for arm in order:
                row = measure(server, client, arm, panel)
                run.record(round=block, arm=arm, gap_us=gap, depth=depth, **row)
                rows[block, panel, arm] = row
    for panel in PANELS:
        for arm in ("park", "repeat"):
            pairs = [(rows[b, panel, arm], rows[b, panel, "current"]) for b in range(6)]
            stats = {}
            for field in ("p99_rtt_ns", "p99_scheduled_delivered_ns", "p99_scheduled_all_ns",
                          "p99_send_late_ns", "server_cpu_ns_per_op", "client_cpu_ns_per_op"):
                ratios = [a[field] / b[field] for a, b in pairs if a[field] and b[field]]
                stats[field] = statistics.median(ratios) if len(ratios) == len(pairs) else None
            run.record(gap_us=panel[0], depth=panel[2], comparison=arm + "/current", median_paired=stats)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as stage: main(Path(stage))
