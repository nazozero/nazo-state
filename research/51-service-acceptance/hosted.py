"""One-off runner entry point. Invoke from the pinned repository root."""
import argparse
import fcntl
import json
import os
from pathlib import Path
from types import SimpleNamespace
import subprocess
import sys

HERE = Path(__file__).resolve().parent
SRC = Path("research/75-service").resolve()
BIN = Path("bin").resolve()
DEST = Path("results").resolve()
sys.path.insert(0, str(SRC / "round77"))
import study

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--panel", choices=("hour", "directed"), required=True)
    a = ap.parse_args()
    cpus = sorted(os.sched_getaffinity(0))
    if len(cpus) < 4:
        raise SystemExit(f"Four guest CPUs required for independent roles; available {cpus}")
    server, producer = cpus[:2]
    workers = cpus[2:6]
    print("allowed", cpus, "server", server, "producer", producer, "workers", workers, flush=True)
    if a.panel == "directed":
        for suite in ("scale", "sync", "tail", "saturation"):
            cmd = [sys.executable, str(HERE/"panels.py"), suite, "--src", str(SRC), "--bin", str(BIN),
                   "--out", str(DEST/(suite+".jsonl")), "--cpus", ",".join(map(str,[server,producer,*workers]))]
            subprocess.run(cmd,check=True)
        with open(study.LOCK, "a") as lock:
            fcntl.flock(lock, fcntl.LOCK_EX)
            subprocess.run([sys.executable, str(HERE/"resource.py"), "--candidate", str(BIN/"final"),
                            "--study-dir", str(SRC/"round77"), "--output", str(DEST/"resource.jsonl"),
                            "--cores", ",".join(map(str,cpus[:4]))],check=True)
        return
    candidate = SimpleNamespace(candidate=BIN/"final",load=BIN/"load",server_core=server,
                                workers=workers,producer=producer,rate=40000)
    with (DEST/"hour-admission.jsonl").open("x") as evidence, open(study.LOCK, "a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        for rate in (40000,20000,10000,5000):
            candidate.rate=rate
            pair=[]
            for rep in range(2):
                row=study.scaled(candidate,"candidate",64,384,5,rep)
                pair.append(row["dropped"]==0 and row["before_cutoff"]>=.999*row["offered"])
                print(json.dumps(row,separators=(",",":")),file=evidence,flush=True)
                print("admission",rate,rep,row["before_cutoff"],row["offered"],row["dropped"],flush=True)
            if all(pair):
                break
        else:
            raise SystemExit("No admissible rate, see the archived admission probes.")
    subprocess.run([sys.executable,str(HERE/"hour.py"),"--candidate",str(BIN/"final"),
                    "--load",str(BIN/"load"),"--server-core",str(server),"--producer",str(producer),
                    "--workers",",".join(map(str,workers)),"--rate",str(rate),"--out",str(DEST/"hour")],check=True)

if __name__ == "__main__":
    main()
