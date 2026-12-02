#!/usr/bin/env python3
"""Run the same-ELF one-vs-four store bridge with an exact per-worker budget."""
from collections import defaultdict
import fcntl
import hashlib
import json
import os
from pathlib import Path
import resource
import statistics
import subprocess
import sys
import time

root = Path(__file__).resolve().parent
sys.path.insert(0, str(root / "bridge/acceptance"))
import verify

binary = root / "bridge-build/release/acceptance-closed"
probe = root / "probe.so"
output = root / "bridge-evidence"
cpus = [182, 184, 186, 188, 183]


def sha(path):
    with Path(path).open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def save(path, value):
    with path.open("x") as f:
        json.dump(value, f, indent=2)
        f.write("\n")


def build_plan():
    common = ["taskset","-c",",".join(map(str,cpus)),str(binary),"--engine","nazo",
              "--mode","durable","--workload","changing_write","--threads","4",
              "--keys","1024","--shards","256","--payload","4096",
              "--seconds","2","--warmup",".25","--pipeline","1","--io-threads","1"]
    rows = []
    for phase, diagnostic, repetitions in (("throughput",False,5), ("latency",False,5), ("throughput",True,3)):
        for rep in range(repetitions):
            order = (1,4) if (rep + (phase=="latency")) % 2 == 0 else (4,1)
            for stores in order:
                name = f'{"diagnostic" if diagnostic else phase}-r{rep}-{stores}'
                args = [*common,"--pass",phase,"--seed",str(0xC2109000+rep),
                        "--directory",str(output/"raw"/name/"data")]
                rows.append(dict(id=name,suite="native-sync-file-bridge",engine="nazo",
                                 work="changing_write",durability="durable",pass_name=phase,
                                 seconds=2,warmup=.25,workers=4,payload=4096,pipeline=1,
                                 io_threads=1,keys=1024,shards=256,total_shards=256,seed=0xC2109000+rep,
                                 measured_ops_per_worker=1024,warmup_ops_per_worker=128,
                                 rep=rep,stores=stores,diagnostic=diagnostic,argv=args))
    paths = [root/"bridge-setup.py",root/"bridge.py",root/"bridge/Cargo.lock",
             root/"bridge/acceptance/Cargo.lock",root/"bridge/acceptance/verify.py",
             *sorted((root/"bridge/acceptance/closed").glob("*.rs")),
             *[root/"bridge/src"/f"{x}.rs" for x in ("commit","journal","durable")]]
    return dict(base=(root/"source-commit.txt").read_text().strip(),cpus=cpus,
                elf_sha256=sha(binary),probe_sha256=sha(probe),rows=rows,
                sources={str(p.relative_to(root)):sha(p) for p in paths})


def run(plan):
    assert set(cpus) <= os.sched_getaffinity(0)
    assert "LD_PRELOAD" not in os.environ
    attempts=[]
    digest = sha(output/"plan.json")
    with (output/"rounds.jsonl").open("x") as ledger, Path("/tmp/nazo-state-round5-timing.lock").open("a") as lock:
        for row in plan["rows"]:
            path=output/"raw"/row["id"]
            path.mkdir(parents=True)
            env=dict(os.environ,NAZO_BRIDGE_STORES=str(row["stores"]))
            if row["diagnostic"]:
                env["LD_PRELOAD"]=str(probe)
            fcntl.flock(lock,fcntl.LOCK_EX)
            attempt = {k:v for k,v in row.items() if k!="argv"}
            try:
                assert sha(binary)==plan["elf_sha256"] and sha(probe)==plan["probe_sha256"]
                assert sha(output/"plan.json")==digest
                cpu0=resource.getrusage(resource.RUSAGE_CHILDREN)
                now=time.monotonic_ns()
                with (path/"stdout.json").open("xb") as out, (path/"stderr").open("xb") as err:
                    check=subprocess.run(row["argv"],stdout=out,stderr=err,env=env,timeout=180)
                elapsed=time.monotonic_ns()-now
                cpu1=resource.getrusage(resource.RUSAGE_CHILDREN)
                assert check.returncode==0, check.returncode
                raw=json.loads((path/"stdout.json").read_text())
                checked=verify.check_output(row,[raw],len(cpus))
                assert not checked["errors"], checked
                value=raw["result"]
                m=value["measurement"]
                assert len(m["workers"])==4 and all(w["operations"]==1024 for w in m["workers"])
                assert value["warmup"]["operations"]==512
                assert value["effective_configuration"]["stores"]==row["stores"]
                assert value["effective_configuration"]["total_shards"]==256
                assert value["checkpoint_oracle"] == value["clean_reopen_oracle"] == value["oracle"]
                assert value["checkpoint_bytes"]<value["wal_bytes"]
                attempt.update(status="recorded", metrics=checked["metrics"], qualification=checked["blockers"],
                               lifecycle_wall_ns=elapsed,
                               lifecycle_cpu_ns=round((cpu1.ru_stime+cpu1.ru_utime-cpu0.ru_stime-cpu0.ru_utime)*1e9),
                               raw_sha256=sha(path/"stdout.json"),stderr_sha256=sha(path/"stderr"))
                keys=("reopen_ns","reopen_cpu_ns","checkpoint_ns","checkpoint_cpu_ns","wal_bytes","checkpoint_bytes",
                      "checkpoint_oracle","clean_reopen_oracle")
                attempt.update({k:value[k] for k in keys})
                if row["diagnostic"]:
                    lines=[x for x in (path/"stderr").read_text().splitlines() if x.startswith("CNEXT_COUNTS ")]
                    assert len(lines)==1
                    attempt["counts"]=json.loads(lines[0].split(" ",1)[1])
                    assert attempt["counts"]["errors"]==0
            except (AssertionError,ValueError,KeyError,OSError,subprocess.TimeoutExpired) as e:
                attempt.update(status="failed",failure=repr(e))
            finally:
                fcntl.flock(lock,fcntl.LOCK_UN)
            ledger.write(json.dumps(attempt,separators=(",",":"))+"\n")
            ledger.flush()
            print(row["id"],attempt["status"],attempt.get("failure",""),flush=True)
            attempts.append(attempt)
            assert attempt["status"] == "recorded", "inspect the retained failed receipt"
    assert all(p["status"]=="recorded" for p in attempts), "inspect the retained failed receipts"
    return attempts


def summarize(attempts):
    groups=defaultdict(dict)
    for a in attempts:
        groups[a["pass_name"],a["diagnostic"],a["rep"]][a["stores"]]=a
    values=defaultdict(list)
    data=defaultdict(dict)
    for (phase, diagnostic, rep), g in groups.items():
        if diagnostic:
            for n in (1,4):
                d=g[n]["counts"]
                tag=f"diagnostic-{n}"
                for k in ("sync","write","malloc","realloc","sync_ns_sum","sync_fd_distinct","sync_peak"):
                    values[tag,k].append(d[k])
            continue
        fields=("throughput","cpu_ns_per_op","rss_kib","pss_kib") if phase=="throughput" else ("p95_ns","p99_ns")
        for m in fields:
            values["ratio",m].append(g[4]["metrics"][m]/g[1]["metrics"][m])
            for n in (1,4):
                values[str(n),m].append(g[n]["metrics"][m])
        if phase=="throughput":
            for m in ("reopen_ns","reopen_cpu_ns","checkpoint_ns","checkpoint_cpu_ns","wal_bytes",
                      "checkpoint_bytes","lifecycle_wall_ns","lifecycle_cpu_ns"):
                values["ratio",m].append(g[4][m]/g[1][m])
                for n in (1,4):
                    values[str(n),m].append(g[n][m])
    for (kind, metric), numbers in values.items():
        data[kind][metric]={"median":statistics.median(numbers),"min":min(numbers),"max":max(numbers),"values":numbers}
    save(output/"summary.json", data)


if __name__=="__main__":
    output.mkdir()
    plan=build_plan()
    save(output/"plan.json",plan)
    summarize(run(plan))
