
#!/usr/bin/env python3
"""Bounded Memory RESP2 panel using a copied F closed-loop harness and its HDR verifier."""
import argparse
import fcntl
import hashlib
import itertools
import json
import os
from pathlib import Path
import platform
import resource
import signal
import subprocess
import sys
import time

import verify

CPUS = "95,96,98,100,102"
LOCK = "/tmp/nazo-state-round5-timing.lock"
# All exposures, execution order, repetitions and comparison arms are fixed here.
CELLS = (
    ("get64", "read", 1, 64, 65536, 1, 0),
    ("exists1", "read", 1, 64, 65536, 1, 1),
    ("exists2", "read", 4, 64, 65536, 1, 2),
    ("get4k_p32", "read", 4, 4096, 8192, 32, 0),
    ("miss64", "miss", 4, 64, 65536, 1, 0),
    ("changing64", "changing_write", 4, 64, 65536, 1, 0),
    ("mix20_64", "mixed20", 4, 64, 65536, 1, 0),
    ("mix50_4k", "mixed50", 4, 4096, 8192, 1, 0),
    ("getdel_ttlset", "churn", 1, 64, 65536, 1, 0),
    ("ttl_read", "ttl_read", 4, 64, 65536, 1, 0),
    ("ttl_renew", "ttl_read", 4, 64, 8192, 1, 0),
    ("incr", "tx2", 4, 64, 8192, 1, 0),
)
PASSES = {"throughput": "1.25", "latency": "2.25"}
KINDS = {"candidate": "nazo-wire", "legacy": "nazo-wire", "redis": "redis", "valkey": "valkey"}
SOURCE = {"candidate":"ce9613752e4dcde5eaca050302e612e53300a7e2","legacy":"fc14d56a134fd7b1e6bc7bfaaa3b002c96fea746"}

def sha(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()

def save(path, data):
    with path.open("x") as f:
        json.dump(data, f, indent=2)
        f.write("\n")

def ns_cpu(child):
    return round((child.ru_utime + child.ru_stime) * 1e9)

def command_output(*argv):
    result = subprocess.run(argv, capture_output=True, text=True, check=True)
    return result.stdout.strip()

def environment():
    # Cgroup namespaces can hide ancestors. No physical-isolation claim.
    names = ["cpu.stat", "cpu.cfs_quota_us", "cpu.cfs_period_us", "cpu.shares"]
    cgdir = Path("/sys/fs/cgroup/cpu,cpuacct")
    return dict(
        kernel=platform.uname()._asdict(),
        cpu_allowlist=CPUS,
        inherited_affinity=sorted(os.sched_getaffinity(0)),
        topology=command_output("lscpu", "-p=CPU,CORE,SOCKET,NODE"),
        cgroup=Path("/proc/self/cgroup").read_text(),
        cgroup_cpu={p:(cgdir/p).read_text().strip() for p in names if (cgdir/p).exists()},
        memory_kib=int(Path("/proc/meminfo").read_text().splitlines()[0].split()[1]),
        storage=command_output("findmnt","-n","-T",os.getcwd(),"-o","SOURCE,FSTYPE,OPTIONS"),
        compiler=command_output("rustc","+1.100.0","-Vv"),
        cc=command_output("cc","--version"),
        ticks=command_output("getconf","CLK_TCK"),
        python=platform.python_version(),
        physical_exclusivity="unverified, guest timing lock only",
        ancestor_cgroups="unobservable ancestors unknown",
    )

def plan(out, base):
    fixture = base/"refs-good"
    ref = fixture/"reference-build.json"
    doc = json.loads(ref.read_text())
    assert doc["schema"] == "official-reference-build-v1"
    harness = base/"build-harness/release/acceptance-closed"
    binaries = {"candidate":base/"build-new/release/nazo-state-server", "legacy":base/"build-old/release/nazo-service-research"}
    for version in ("redis","valkey"):
        receipt = doc["servers"][version]
        binaries[version] = Path(receipt["binary"])
        assert sha(binaries[version]) == receipt["binary_sha256"]
        SOURCE[version] = receipt["commit"]
    for arm, tree in [("candidate","repo"),("legacy","legacy")]:
        assert command_output("git","-C",str(base/tree),"rev-parse","HEAD") == SOURCE[arm]
        assert not command_output("git","-C",str(base/tree),"status","--porcelain","-uno")
    source_manifest = base/"repo/docs/convergence/source-manifest.json"
    locked = {str(p):sha(p) for p in [source_manifest, base/"repo/Cargo.lock",base/"legacy/research/75-service/Cargo.lock",base/"legacy/Cargo.lock",base/"harness/acceptance/Cargo.lock",ref,base/"patch_harness.py",Path(__file__).resolve(),base/"harness/acceptance/closed/config.rs",base/"harness/acceptance/closed/engines.rs",base/"harness/acceptance/closed/main.rs",base/"harness/acceptance/closed/resp.rs",base/"harness/acceptance/closed/resources.rs",base/"repo/acceptance/verify.py",harness,*binaries.values()]}
    jobs=[]
    for case, work, threads, size, keys, depth, arity in CELLS:
        for rep in range(5):
            # Williams order for first four repetitions; fixed reverse for fifth.
            order = ((0,1,3,2),(1,2,0,3),(2,3,1,0),(3,0,2,1),(3,2,1,0))[rep]
            rotated_passes = tuple(PASSES) if rep%2==0 else tuple(reversed(PASSES))
            for pass_name in rotated_passes:
                for idx in order:
                    arm = tuple(KINDS)[idx]
                    jobid = f"{case}-r{rep+1}-{pass_name}-{arm}"
                    env_command = [
                        "taskset","-c",CPUS,str(harness),"--engine",KINDS[arm],"--server",str(binaries[arm]),
                        "--mode","memory","--workload",work,"--pass",pass_name,"--keys",str(keys),
                        "--threads",str(threads),"--payload",str(size),"--pipeline",str(depth),"--io-threads","1",
                        "--wire-arity",str(arity),"--wire-extra",{"ttl_renew":"renew","incr":"incr"}.get(case,""),"--warmup","0.35","--seconds",PASSES[pass_name],
                        "--seed",str(42+rep),"--directory",str(base/"run-data")
                    ]
                    jobs.append(dict(id=jobid,case=case,rep=rep+1,arm=arm,pass_name=pass_name,expected_elf_sha256=locked[str(binaries[arm])],command=env_command,pipeline=depth))
    out.mkdir()
    save(out/"environment.json",environment())
    save(out/"plan.json",dict(schema="memory-network-stage-plan-v1",frozen_before_timing=True,source=SOURCE,locked=locked,workers_cpu_contract="same inherited guest CPU allowlist for server and all client threads. Effective server io-threads=1 on each.",jobs=jobs))

def evaluate(r, job):
    m=r["result"]["measurement"]; c=r["config"]
    assert r["harness"] == "acceptance-closed-v1" and c["pass"] == job["pass_name"]
    assert m["errors"] == 0 and r["result"]["oracle"]["passed"]
    agg,read,write = (m[name] for name in ("latency","read_latency","write_latency"))
    for summary,hdr in zip((agg,read,write),(m["latency_hdr"],m["read_latency_hdr"],m["write_latency_hdr"])):
        verify.histogram(summary,hdr["recorded_buckets"])
    assert read["samples"]+write["samples"]==agg["samples"]
    n=m["operations"]
    expected=n//job["pipeline"] if job["pass_name"]=="latency" else 0
    assert agg["samples"] == expected and expected*job["pipeline"]<=n
    assert n==sum(m[x] for x in ("read_operations","write_operations","churn_pairs","transactions"))
    sc,cc=m["server_cpu_ns"],m["client_cpu_ns"]
    assert sc>0 and cc>0 and (job["pass_name"]=="verify" or sc+cc>=1e8)
    assert 0 < m["total_mean_cpu_cores"] <= len(CPUS.split(","))*1.02
    if job["pass_name"]=="latency":
        if not m["churn_pairs"]:
            assert read["samples"]*job["pipeline"]==m["read_operations"]
        assert write["samples"]*job["pipeline"]==m["write_operations"]+m["churn_pairs"]+m["transactions"]
    assert verify.combine([m["read_latency_hdr"]["recorded_buckets"],m["write_latency_hdr"]["recorded_buckets"]])==m["latency_hdr"]["recorded_buckets"]
    assert abs((sc+cc)/n-m["total_cpu_ns_per_operation"])<1e-6
    peaks={scope:m[f"{scope}_sampled_peak"] for scope in ("client","server","total")}
    assert all(v[x] and v[x]>0 for v in peaks.values() for x in ("rss_kib","pss_kib"))
    return dict(operations=n,read_commands=m["read_operations"],write_commands=m["write_operations"]+m["transactions"],
                churn_pairs=m["churn_pairs"],warmup_operations=r["result"]["warmup"]["operations"],
                verified_keys=r["result"]["oracle"]["verified_keys"],correct=True,
                wall_seconds=m["elapsed_seconds"],cpu_window_ns=m["process_cpu_wall_window_ns"],
                ops_per_s=m["operations_per_second"],server_ns_op=sc/n,client_ns_op=cc/n,
                total_ns_op=m["total_cpu_ns_per_operation"],total_cpu_cores=m["total_mean_cpu_cores"],
                memory_peaks=peaks,server_first=m["server_before"],server_last=m["server_after"],
                client_first=m["client_before"],client_last=m["client_after"],
                latency={"aggregate":agg,"read":read,"write":write},config=c,
                effective_config=r["result"]["effective_configuration"],
                scope=m["latency_kind"],errors=0)

def run(out):
    plan_path=out/"plan.json"
    doc=json.loads(plan_path.read_text())
    identity=sha(plan_path)
    assert all(sha(Path(p))==h for p,h in doc["locked"].items())
    raw=out/"raw";raw.mkdir()
    with open(LOCK,"a") as lock, (out/"rounds.jsonl").open("x") as rows:
        for job in doc["jobs"]:
            which=job["id"]
            stdout,stderr=raw/(which+".json"),raw/(which+".log")
            print(which,flush=True)
            pre=resource.getrusage(resource.RUSAGE_CHILDREN)
            with stdout.open("xb") as o, stderr.open("xb") as e:
                fcntl.flock(lock,fcntl.LOCK_EX)
                try:
                    start=time.monotonic_ns()
                    with subprocess.Popen(job["command"],stdout=o,stderr=e,start_new_session=True) as child:
                        try:
                            code=child.wait(timeout=100)
                        except BaseException as ex:
                            os.killpg(child.pid,signal.SIGKILL)
                            child.wait()
                            code=-signal.SIGKILL
                            with stderr.open("a") as fail:
                                fail.write(f"timeout or interrupted: {ex!r}\n")
                    wall=time.monotonic_ns()-start
                finally:
                    fcntl.flock(lock,fcntl.LOCK_UN)
            elapsed_cpu=ns_cpu(resource.getrusage(resource.RUSAGE_CHILDREN))-ns_cpu(pre)
            item={**job,"plan_sha256":identity,"returncode":code,"raw_sha256":sha(stdout),"stderr_sha256":sha(stderr),"lifecycle_cpu_ns":elapsed_cpu,"lifecycle_wall_ns":wall}
            try:
                if code:
                    raise ValueError(f"exit {code}")
                item.update(evaluate(json.loads(stdout.read_text()),job))
                assert sha(Path(job["command"][job["command"].index("--server")+1]))==job["expected_elf_sha256"]
            except Exception as ex:
                item.update(correct=False,error=repr(ex))
                print(json.dumps(item,separators=(",",":")),file=rows,flush=True)
                raise
            item["lifecycle_total_ns_op"]=elapsed_cpu/item["operations"]
            print(json.dumps(item,separators=(",",":")),file=rows,flush=True)
    assert all(sha(Path(p))==h for p,h in doc["locked"].items())

def main():
    p=argparse.ArgumentParser()
    p.add_argument("command",choices=("plan","run"))
    p.add_argument("--output",required=True,type=Path)
    a=p.parse_args()
    base=Path(__file__).resolve().parent
    if a.command=="plan":
        plan(a.output.resolve(),base)
    else:
        run(a.output.resolve())

if __name__=="__main__":
    main()

