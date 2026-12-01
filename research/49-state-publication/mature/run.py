"""Paired fixed-work closed-loop screen. Durable files must live on the selected mount."""
import argparse
import csv
import datetime
import fcntl
import hashlib
import json
import os
import pathlib
import platform
import random
import subprocess
import tempfile
import time

HERE = pathlib.Path(__file__).resolve().parent
COLUMNS = """setup_ns work_ns work_cpu_ns work_write_bytes work_allocated rss_kib pss_kib
close_ns reopen_ns verify_ns maintenance_ns compacted_reopen_ns total_ns total_cpu_ns
total_write_bytes final_allocated n_sample p95_ns p99_ns p999_ns""".split()


def digest(path):
    return hashlib.sha256(pathlib.Path(path).read_bytes()).hexdigest()


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("binary", type=pathlib.Path)
    parser.add_argument("volume", type=pathlib.Path)
    parser.add_argument("output", type=pathlib.Path)
    parser.add_argument("--reps", type=int, default=5)
    parser.add_argument("--ops", type=int, default=4096, help="total measured two-key calls per process")
    parser.add_argument("--tail", type=int, default=16384, help="timed calls in a separate four-caller run per size and engine")
    opt = parser.parse_args()
    binary = opt.binary.resolve()
    volume = opt.volume.resolve()
    output = opt.output.resolve()
    output.mkdir(parents=True, exist_ok=True)
    volume.mkdir(parents=True, exist_ok=True)
    cpus = sorted(os.sched_getaffinity(0))[:4]
    assert len(cpus) == 4
    os.sched_setaffinity(0, cpus)
    assert opt.ops % 4 == 0 and opt.tail % 4 == 0
    rng = random.Random(490173)
    rows = []
    crash = []
    mount = subprocess.check_output(["findmnt", "-T", volume, "-n", "-o", "TARGET,SOURCE,FSTYPE"], text=True).strip()
    info = {"utc_start": datetime.datetime.now(datetime.timezone.utc).isoformat(),
            "kernel": platform.release(), "machine":platform.machine(), "architecture":platform.processor(),
            "mount": mount, "affinity": cpus, "seed": 490173, "elf_sha256": digest(binary),
            "runner_sha256":digest(__file__), "ops":opt.ops, "tail":opt.tail, "reps":opt.reps,
            "scope":"closed loop, same guest affinity mask for both arms, different workers may migrate inside mask; cached reopen; no physical power qualification"}
    (output / "environment.json").write_text(json.dumps(info, indent=2)+"\n")
    with open("/tmp/nazo-state-round5-timing.lock", "a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        pairs = [(rep, w, s, "none", opt.ops) for rep in range(opt.reps) for w in (1,4) for s in (64,4096)]
        pairs += [(rep, 4, s, "timed", opt.tail) for rep in range(2) for s in (64,4096)]
        rng.shuffle(pairs)
        for rep, workers, size, probe, n in pairs:
            arms = ["lmdb", "nazo"]
            rng.shuffle(arms)
            for arm in arms:
                with tempfile.TemporaryDirectory(dir=volume) as db:
                    args = [str(binary), arm, db, str(workers), str(n//workers), str(size), probe, "bench"]
                    process = subprocess.run(args, text=True, capture_output=True, check=True)
                    values = [int(v) for v in process.stdout.strip().split(",")]
                    assert len(values) == len(COLUMNS)
                    rows.append(dict(order=len(rows), rep=rep, engine=arm, workers=workers,
                                     size=size, probe=probe, calls=n, **dict(zip(COLUMNS,values))))
            with (output / "runs.csv").open("w") as f:
                writer = csv.DictWriter(f, list(rows[0]))
                writer.writeheader()
                writer.writerows(rows)
        # Parent is independent of the engine's address space and does not infer ACKs from data files.
        for engine in ("nazo","lmdb"):
            for trial, delay_us in enumerate((0, 50, 500, 2000, 0, 200)):
                with tempfile.TemporaryDirectory(dir=volume) as db:
                    upto = 137 + trial * 11
                    args = [str(binary),engine,db,"1",str(upto+2),"4096","none","crash"]
                    with subprocess.Popen(args,stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True) as child:
                        for ack in range(1,upto+1):
                            assert child.stdout.readline().strip() == str(ack)
                            if ack < upto or trial != 4:
                                child.stdin.write("go\n"); child.stdin.flush()
                        time.sleep(delay_us / 1000000)
                        child.kill()
                        returncode = child.wait()
                        assert returncode == -9
                    recovered=subprocess.run([str(binary),engine,db,"1",str(upto),"4096","none","recover"],
                                             text=True,capture_output=True,check=True)
                    assert upto <= int(recovered.stdout) <= upto + int(trial != 4)
                    crash.append(dict(engine=engine,trial=trial,ack=upto,permitted_inflight=int(trial!=4),
                                      signal=returncode,delay_us=delay_us,verified=recovered.stdout.strip()))
    (output / "crash.json").write_text(json.dumps(crash,indent=2)+"\n")


if __name__ == "__main__":
    main()
