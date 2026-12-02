#!/usr/bin/env python3
"""Paired same-ELF screen using the S3 public-API harness."""
from collections import defaultdict
import fcntl
import hashlib
import json
import os
from pathlib import Path
import resource
import statistics
import subprocess
import time

root = Path(__file__).resolve().parent
binary = root / "partitioned-bench/release/parallel-batched-bench"
source = root / "partitioned"
out = root / "lane-screen"

cases = [
    ("four4k",4,4096,"changing_write",1024),
    ("one64",1,64,"changing_write",512),
    ("one4k",1,4096,"changing_write",512),
    ("four64-mixed",4,64,"mixed_tx",1024),
    ("four4k-mixed",4,4096,"mixed_tx",1024),
]
cpus = [182,184,186,188,183]


def sha(path):
    with Path(path).open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def save(path, value):
    path.write_text(json.dumps(value,indent=2)+"\n")


def plan():
    result = []
    for cell,workers,payload,work,budget in cases:
        for rep in range(3):
            for phase in (("throughput","latency") if rep % 2 == 0 else ("latency","throughput")):
                engines = ("nazo","nazo_parallel")
                if (rep + (phase=="latency")) % 2:
                    engines = engines[::-1]
                for engine in engines:
                    key=f"{cell}-{phase}-r{rep}-{engine}"
                    args=["taskset","-c",",".join(map(str,cpus)),str(binary),"--engine",engine,
                          "--threads",str(workers),"--payload",str(payload),"--work",work,
                          "--pass",phase,"--operations",str(budget),"--keys","512","--seed",str(0x726DD600+rep),
                          "--shards","256","--directory",str(out/"raw"/key/"db"),"--stop-mode","fixed",
                          "--cpus",",".join(map(str,cpus[:-1]))]
                    result.append(dict(id=key,cell=cell,engine=engine,phase=phase,rep=rep,budget=budget,workers=workers,argv=args))
    return result


def run():
    assert set(cpus)<=os.sched_getaffinity(0)
    assert not os.environ.get("LD_PRELOAD")
    out.mkdir()
    rows=plan()
    names=["Cargo.lock","src/commit.rs","src/journal.rs","src/parallel_journal.rs","src/partitioned_commit.rs",
           "src/store.rs","src/store/batch.rs","src/durable.rs","src/lib.rs","tests/partitioned_checkpoint_edges.rs",
           "research/parallel-batched/Cargo.lock","research/parallel-batched/main.rs"]
    elf=sha(binary)
    receipt=dict(base="726dd6b3df635eb7407cbf7cc44fd8f9c6a06f63",
                 inherited_harness="ede36cb758581b7155b37966fee3409e7a28d3fa",elf_sha256=elf,
                 patch_archive_sha256=sha(root/"partitioned-source.tar"),
                 source={name:sha(source/name) for name in names}, rows=rows, cpus=cpus)
    save(out/"plan.json",receipt)
    with (out/"rounds.jsonl").open("x") as ledger, Path("/tmp/nazo-state-round5-timing.lock").open("a") as gate:
        recorded=[]
        for row in rows:
            latest={k:v for k,v in row.items() if k!="argv"}
            path=out/"raw"/row["id"]
            path.mkdir(parents=True)
            fcntl.flock(gate,fcntl.LOCK_EX)
            try:
                assert sha(binary)==elf
                a=resource.getrusage(resource.RUSAGE_CHILDREN)
                start=time.monotonic_ns()
                with (path/"stdout").open("xb") as stdout,(path/"stderr").open("xb") as stderr:
                    p=subprocess.run(row["argv"],stdout=stdout,stderr=stderr,timeout=180)
                elapsed=time.monotonic_ns()-start
                b=resource.getrusage(resource.RUSAGE_CHILDREN)
                assert p.returncode==0, p.returncode
                v=json.loads((path/"stdout").read_text())
                assert v["data_valid"] and v["oracle"]["clean_reopen"]
                assert v["oracle"]["live_full_payload_keys"] == v["oracle"]["recovered_full_payload_keys"] == 512
                assert v["operations"]==row["budget"]*row["workers"]
                assert v["config"]["engine"]==row["engine"] and v["config"]["pass"]==row["phase"]
                assert v["config"]["shards"]==256 and v["config"]["stop_mode"]=="fixed"
                latest.update(status="recorded",ops_s=v["ops_s"],cpu_ns_op=v["cpu_ns_op"],
                              rss_kib=v["sampled_peak"]["rss_kib"],pss_kib=v["sampled_peak"]["pss_kib"],
                              operations=v["operations"],logical_mutations=v["logical_mutations"],
                              roles=v["roles"],lifecycle_wall_ns=elapsed,
                              lifecycle_cpu_ns=round((b.ru_stime+b.ru_utime-a.ru_stime-a.ru_utime)*1e9),
                              drain_fraction=v["drain_tail_fraction"],
                              raw_sha256=sha(path/"stdout"),stderr_sha256=sha(path/"stderr"))
            except (OSError,KeyError,ValueError,AssertionError,subprocess.TimeoutExpired) as e:
                latest.update(status="failed",error=repr(e))
            finally:
                fcntl.flock(gate,fcntl.LOCK_UN)
            ledger.write(json.dumps(latest,separators=(",",":"))+"\n")
            ledger.flush()
            print(latest["id"],latest["status"],latest.get("error",""),flush=True)
            recorded.append(latest)
    assert all(v["status"]=="recorded" for v in recorded)
    return recorded


def summarize(records):
    by=defaultdict(dict)
    for r in records:
        by[r["cell"],r["phase"],r["rep"]][r["engine"]]=r
    values=defaultdict(list)
    for (cell,phase,rep),r in by.items():
        a,b=r["nazo"],r["nazo_parallel"]
        if phase=="throughput":
            for k in ("ops_s","cpu_ns_op","rss_kib","pss_kib","lifecycle_wall_ns","lifecycle_cpu_ns","drain_fraction"):
                values[cell,k].append([a[k],b[k],b[k]/a[k] if a[k] else None])
        else:
            for role in ("read","write","transaction"):
                for k in ("p95_ns","p99_ns","p999_ns"):
                    v0,v1=(r0["roles"][role]["api"][k] for r0 in (a,b))
                    if v0 is not None and v1 is not None and v0:
                        values[cell,f"{role}_{k}"].append([v0,v1,v1/v0])
    cells=defaultdict(dict)
    for (cell,metric),values_ in values.items():
        ratios=[r[2] for r in values_ if r[2] is not None]
        cells[cell][metric]=dict(base=statistics.median([r[0] for r in values_]),
                                 partitioned=statistics.median([r[1] for r in values_]),
                                 ratio=statistics.median(ratios) if ratios else None,rounds=ratios)
    save(out/"summary.json",cells)


if __name__=="__main__":
    summarize(run())
