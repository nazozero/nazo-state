"""Run all modes in each resident table and freeze exact per-sample intervals."""
import argparse
import csv
import fcntl
import gzip
import json
import platform
import subprocess
from pathlib import Path
from tempfile import TemporaryDirectory

parser = argparse.ArgumentParser()
parser.add_argument("binary", type=Path)
parser.add_argument("output", type=Path)
parser.add_argument("--cpus", default="2,3,4,5")
parser.add_argument("--reps", type=int, default=6)
parser.add_argument("--lane-ops", type=int, default=262144)
a = parser.parse_args()
a.output.mkdir(exist_ok=False, parents=True)

def snapshot():
    files = ["stat", "loadavg", "uptime", "self/cgroup", "sys/kernel/perf_event_paranoid"]
    return {p: Path("/proc", p).read_text().split("intr ")[0].strip() for p in files}

environment = {"kernel": platform.uname()._asdict(), "cpus": a.cpus,
               "cpuinfo": Path("/proc/cpuinfo").read_text().split("\n\n")[0], "runs": []}
with open("/tmp/nazo-state-round5-timing.lock", "a") as lock, (a.output / "runs.csv").open("w") as rows, (a.output / "routes.csv").open("w") as routes:
    fcntl.flock(lock, fcntl.LOCK_EX)
    rows.write("rep,layout,operation,mode,calls,wall_ns,cpu_ns,rss_kib,pss_kib,final_per_key,worker_cpu_ns,voluntary_switches,involuntary_switches,worker_wall_ns\n")
    routes.write("rep,slot,key,shard,lock_address,value_address\n")
    for rep in range(a.reps):
        with TemporaryDirectory() as temp:
            argv = [str(a.binary.resolve()), str(rep), str(a.lane_ops), a.cpus, temp]
            before = snapshot()
            p = subprocess.run(argv, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
            if p.returncode:
                raise RuntimeError(f"{argv}: {p.stderr}")
            after = snapshot()
            assert len(p.stdout.splitlines()) == 12 and len(p.stderr.splitlines()) == 4
            rows.write(p.stdout); rows.flush()
            routes.write(p.stderr); routes.flush()
            environment["runs"].append({"argv": argv[:-1] + ["<raw_directory>"], "before": before, "after": after})
            raw = sorted(Path(temp).glob("*.bin"))
            assert len(raw) == 8
            for f in raw:
                assert f.stat().st_size == 25 * 4 * a.lane_ops // 64
                (a.output / (f.name + ".gz")).write_bytes(gzip.compress(f.read_bytes(), compresslevel=6, mtime=0))
            print("completed repetition", rep, flush=True)
(a.output / "environment.json").write_text(json.dumps(environment, indent=2) + "\n")
