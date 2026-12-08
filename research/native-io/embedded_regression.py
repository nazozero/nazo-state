"""Same-executable controls and embedded-source ablation for the #149/#150 comparison."""
import argparse
import hashlib
import json
import os
import platform
import shutil
import statistics
import subprocess
import sys
import tempfile
import threading
from pathlib import Path

import psutil


ROOT = Path(__file__).resolve().parents[2]
BASE = "14851df222f968d3a28d2e65f2cdbf646b3de6f4"
HEAD = "9adddd0c39ce608e2e2b90dc70ddbcd242be2580"
# Each arm occupies every position once. All ordered neighbours occur once.
ORDERS = ((0, 1, 3, 2), (1, 2, 0, 3), (2, 3, 1, 0), (3, 0, 2, 1))
ARMS = ("base", "current", "current-repeat", "old-core")
MODES = {"memory": 33_554_432, "write": 8_192, "sync": 2_048}


def output(*args, cwd=None):
    return subprocess.check_output(args, cwd=cwd, text=True).strip()


def build(tmp, tree, label, revision, base):
    subprocess.run(["git", "checkout", "-q", "-f", "--detach", revision], cwd=tree, check=True)
    if label == "old-core":
        # Keep the suspect revision's workspace and lockfile. Its default Unix
        # embedded persistence contract is identical to the #149 library's.
        subprocess.run(["git", "restore", "--source", base, "--", "src"], cwd=tree, check=True)
    shutil.copyfile(ROOT / "research/native-io/probe.rs", tree / "examples/io_probe.rs")
    target = tmp / "target"
    # Use identical absolute build paths; completely clean between revisions.
    if target.exists():
        shutil.rmtree(target)
    subprocess.run(
        ["cargo", "build", "--locked", "--release", "--target-dir", str(target),
         "-p", "nazo-state", "--features", "persistence", "--example", "io_probe"],
        cwd=tree, check=True,
    )
    binary = tmp / label
    shutil.copy2(target / "release/examples/io_probe", binary)
    return binary


def cpu_ns(proc):
    times = proc.cpu_times()
    return round((times.user + times.system) * 1_000_000_000)


def measure(binary, mode, count, path):
    # Set-up, output formatting, sorting and both verified reopens are off-clock.
    env = {**os.environ, "NAZO_PROBE_SPLIT_METER": "1"}
    with subprocess.Popen([str(binary), mode, str(path), str(count)], env=env,
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True) as child:
        watchdog = threading.Timer(120, child.kill)
        watchdog.start()
        try:
            def signal(expected):
                message = child.stdout.readline().strip()
                if message != expected:
                    raise RuntimeError(f"{mode} probe expected {expected!r}, received {message!r}")

            def resume():
                child.stdin.write("\n")
                child.stdin.flush()

            signal("ready")
            proc = psutil.Process(child.pid)
            before = cpu_ns(proc)
            resume()
            signal("stopped")
            cpu = cpu_ns(proc) - before
            rss = proc.memory_info().rss
            resume()
            row = json.loads(child.stdout.readline())
            resume()
            if child.wait() or row["count"] != count:
                raise RuntimeError(f"{mode} probe or reopen verification failed")
            row.update(cpu_ns_per_op=cpu / count, rss_bytes=rss)
            return row
        finally:
            watchdog.cancel()
            if child.poll() is None:
                child.kill()


def main():
    parser = argparse.ArgumentParser(__doc__)
    parser.add_argument("--base", default=BASE)
    parser.add_argument("--head", default=HEAD)
    parser.add_argument("--rounds", type=int, default=8)
    parser.add_argument("--output", type=Path, default=ROOT / "native-results/embedded-regression.jsonl")
    args = parser.parse_args()
    if sys.platform not in ("darwin", "linux") or args.rounds < 4 or args.rounds % 4:
        parser.error("use Linux or macOS and a positive multiple of four rounds")
    base = output("git", "rev-parse", args.base, cwd=ROOT)
    head = output("git", "rev-parse", args.head, cwd=ROOT)
    args.output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as subdir, args.output.open("w", encoding="utf8") as file:
        def record(**row):
            data = json.dumps(row, sort_keys=True)
            print(data, file=file, flush=True)
            print(data, flush=True)

        record(platform=platform.platform(), machine=platform.machine(), cpus=os.cpu_count(),
               rust=output("rustc", "-vV"), base=base, head=head, counts=MODES,
               fixture=hashlib.sha256((ROOT / "research/native-io/probe.rs").read_bytes()).hexdigest())
        tmp = Path(subdir)
        tree = tmp / "source"
        subprocess.run(["git", "clone", "-q", "--shared", "--no-checkout", str(ROOT), str(tree)], check=True)
        binaries = {}
        for arm, rev in (("base", base), ("current", head), ("old-core", head)):
            binaries[arm] = build(tmp, tree, arm, rev, base)
        # The repeat arm executes the same inode, not a second build.
        binaries["current-repeat"] = binaries["current"]
        for arm in ARMS:
            record(arm=arm, sha256=hashlib.sha256(binaries[arm].read_bytes()).hexdigest())
        rows = {}
        for round_id in range(args.rounds):
            modes = list(MODES)
            offset = round_id % len(modes)
            for mode in modes[offset:] + modes[:offset]:
                for pos, index in enumerate(ORDERS[round_id % 4]):
                    arm = ARMS[index]
                    with tempfile.TemporaryDirectory(dir=tmp) as state:
                        row = measure(binaries[arm], mode, MODES[mode], Path(state) / "db")
                    rows[mode, round_id, arm] = row
                    record(mode=mode, round=round_id, slot=pos, arm=arm, **row)
        for mode in MODES:
            for numerator, denominator in (("current-repeat", "current"), ("current", "base"),
                                            ("old-core", "current"), ("old-core", "base")):
                pairs = [(rows[mode, r, numerator], rows[mode, r, denominator])
                         for r in range(args.rounds)]
                ratios = {}
                for field in ("wall_ns", "p99_ns", "cpu_ns_per_op", "rss_bytes"):
                    # Invert wall-time ratio for fixed-work throughput.
                    name = "throughput" if field == "wall_ns" else field
                    vals = [b[field] / a[field] if field == "wall_ns" else a[field] / b[field]
                            for a, b in pairs if a[field] and b[field]]
                    ratios[name] = statistics.median(vals) if vals else None
                record(mode=mode, comparison=f"{numerator}/{denominator}", median_paired=ratios)


if __name__ == "__main__":
    main()
