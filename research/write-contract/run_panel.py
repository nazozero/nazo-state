#!/usr/bin/env python3
"""Small preregistered paired panel. Run alone on one Linux host.

All file/CPU/latency results retained. Four rounds alternate pair order.
Latency is a separate all-operation pass; never rank its throughput as untimed.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import time


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--root", type=Path, default=Path("/root"))
    p.add_argument("--output", type=Path, required=True)
    p.add_argument("--group", choices=["baseline", "write", "maintenance", "counts"], required=True)
    a = p.parse_args()
    binaries = {name: a.root / folder / "target/release/examples/reliability_probe" for name, folder in
                [("main", "nazo-main5498"), ("candidate", "nazo-write-contract"), ("a2", "nazo-a2069")]}
    a.output.parent.mkdir(parents=True, exist_ok=True)
    assert not a.output.exists(), "retain earlier attempts"
    receipt = {"binaries": {name: {"path": str(path), "sha256": hashlib.sha256(path.read_bytes()).hexdigest()} for name, path in binaries.items()},
               "cpu": subprocess.check_output(["lscpu"], text=True), "kernel": os.uname().release,
               "affinity": sorted(os.sched_getaffinity(0)),
               "mount": subprocess.check_output(["findmnt", "-n", "-o", "SOURCE,FSTYPE,OPTIONS", "-T", str(a.root)], text=True)}
    a.output.with_suffix(".identity.json").write_text(json.dumps(receipt, indent=2))
    rows = []
    if a.group == "baseline":
        for mode, work, callers, size in [("memory","read",1,64), ("memory","read",4,64), ("memory","write",4,4096),
                                          ("sync","write",1,64), ("sync","write",4,64), ("sync","write",1,4096), ("sync","write",4,4096)]:
            rows.append(([("main",mode),("candidate",mode)],work,callers,size,262144 if mode=="memory" else 12288,1,False))
    elif a.group == "write":
        for work, callers, size in [("write",1,64),("write",4,64),("write",1,4096),("write",4,4096),("mixed20",4,4096)]:
            rows.append(([("a2","a2"),("candidate","write")],work,callers,size,32768,1,False))
    elif a.group == "maintenance":
        rows.append(([("candidate","sync"),("candidate","write")],"write",4,4096,4096,8,True))
    else:
        for callers in (1,4):
            rows.append(([("candidate","sync"),("candidate","write"),("a2","a2")],"write",callers,4096,4096,1,False))
    number = 0
    for round_ in range(1 if a.group=="counts" else 4):
        for pair, work, callers, size, ops, cycles, maintain in rows:
            for pass_ in (["alloc","syscalls"] if a.group=="counts" else ["throughput","latency"]):
                order = pair if round_%2==0 else pair[::-1]
                for source, mode in order:
                    number += 1
                    with tempfile.TemporaryDirectory(prefix="wc-panel-", dir=a.root) as parent:
                        directory = Path(parent)/"db"
                        command=[str(binaries[source]),mode,work,"throughput" if pass_=="syscalls" else pass_,str(callers),str(size),str(ops),str(77231+round_),str(cycles),"yes" if maintain else "no",str(directory)]
                        trace = a.output.parent / f"{a.group}-{number:03d}.strace"
                        if pass_=="syscalls":
                            command=["strace","-f","-c","-e","trace=write,writev,fdatasync,fsync,futex,rename,renameat","-o",str(trace)]+command
                        start=time.time()
                        result=subprocess.run(command, capture_output=True, text=True, timeout=240)
                        row={"source":source,"round":round_,"observation":pass_,"started":start,"process_wall_s":time.time()-start,"exit":result.returncode,"command":command}
                        if result.returncode == 0:
                            row.update(json.loads(result.stdout))
                        else:
                            row.update(stdout=result.stdout,stderr=result.stderr)
                        with a.output.open("a") as out: out.write(json.dumps(row)+"\n")
                        print(a.group,number,source,mode,callers,size,pass_,result.returncode,flush=True)
                        if result.returncode != 0: raise RuntimeError(result.stderr)


if __name__ == "__main__":
    main()
