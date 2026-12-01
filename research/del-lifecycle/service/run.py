#!/usr/bin/env python3
"""Freeze and execute the #82 same-ELF deployment lifecycle receipt."""
import argparse
import fcntl
import hashlib
import json
import os
from pathlib import Path
import signal
import subprocess

ROOT = Path("/work/del83")
OLD = Path("/work/atomic82")
CLIENT = ROOT / "build/release/acceptance-closed"
OLD_CLIENT = OLD / "build-client/release/acceptance-closed"
ARMS = {
    "candidate": ("nazo-wire", OLD/"build-candidate/release/nazo-state-server"),
    "redis": ("redis", Path("/work/multi81/refs/redis-source/src/redis-server")),
    "valkey": ("valkey", Path("/work/multi81/refs/valkey-source/src/valkey-server")),
}
LOCK = "/tmp/nazo-state-round5-timing.lock"
OUT = ROOT / "out"
STAGES = {
    "startup": 0, "prefilled": 208192, "after_warmup": 200000, "half_deleted": 100000,
    "deleted_end": 0, "idle_1s": 0, "idle_12s": 0, "refilled_same_keys": 208192, "pre_shutdown": 208192,
}
WORK = {
    "prefill_set": 208192, "warmup_del": 4096, "measured_del_first_half": 50000,
    "measured_del_second_half": 50000, "all_nil_oracle": 208192, "reuse_set": 208192,
    "all_exact_reuse_oracle": 208192,
}


def sha(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def output(*args):
    return subprocess.check_output(args, text=True).strip()


def plan():
    oldfile = OLD/"out/plan.json"
    old = json.loads(oldfile.read_text())
    assert sha(oldfile) == "b73b1d1e317b5769f42fc743ac8a2c5722b1521f526f9ea8f197b3bd343f2244"
    assert sha(OLD_CLIENT) == old["client_elfs"]["atomic"]
    assert old["source"]["candidate"]["commit"] == "726dd6b3df635eb7407cbf7cc44fd8f9c6a06f63"
    for arm, (_, binary) in ARMS.items():
        assert old["server_elfs"][arm] == sha(binary)
    jobs = []
    order = ["candidate","redis","valkey"]
    for phase in ("stages", "observer"):
        for rep in range(1, 4):
            choices = order[rep-1:] + order[:rep-1]
            for arm in choices:
                kind, binary = ARMS[arm]
                key = f"del2_64-{rep}-throughput-{arm}"
                original = next(row["command"] for row in old["jobs"] if row["id"] == key)
                assert original[3]==str(OLD_CLIENT) and original[1:3]==["-c","4,5,6,7,8"]
                argv = original.copy()
                argv[3] = str(CLIENT)
                argv[argv.index("--directory")+1] = str(ROOT/"run-data")
                if phase == "stages":
                    modes = ["stages"]
                else:
                    modes = ["light","periodic"] if (rep+order.index(arm))%2 else ["periodic","light"]
                for mode in modes:
                    env = {"DEL83_STAGES":"1"} if mode=="stages" else {"DEL83_OBSERVE":mode}
                    jobs.append(dict(id=f"{mode}-{rep}-{arm}", phase=phase, mode=mode, rep=rep, arm=arm,
                                     original_job=key, argv=argv, env=env, server_elf=sha(binary)))
    assert len(jobs) == 27
    inputs = [ROOT/"patch.py", ROOT/"lifecycle.rs", Path(__file__),
              *[ROOT/"harness/acceptance/closed"/f for f in ["config.rs","main.rs","resp.rs","engines.rs","resources.rs"]]]
    return dict(schema="del-lifecycle-v1", jobs=jobs, old_plan_sha256=sha(oldfile), client_elf=sha(CLIENT),
                old_client_elf=sha(OLD_CLIENT), frozen_server_elfs={arm:old["server_elfs"][arm] for arm in ARMS},
                old_source=old["source"]["candidate"], official_references=old["references"],
                inputs={str(p):sha(p) for p in inputs},
                environment={"allowed_cpus":sorted(os.sched_getaffinity(0)),
                             "measured_cpu_allowlist":"4-8",
                             "cpu_max":Path("/sys/fs/cgroup/cpu.max").read_text().strip(),
                             "memory_max":Path("/sys/fs/cgroup/memory.max").read_text().strip(),
                             "kernel":output("uname","-a"), "compiler":output("rustc","+1.100.0","-Vv"),
                             "clk_tck":output("getconf","CLK_TCK"), "physical_cpu_exclusivity":"unknown"})


def verify(job, result):
    c = result["config"]
    assert c["keys"]==104096 and c["wire_del"]==2 and c["payload"]==64 and c["threads"]==4
    assert c["fixed_batches"]==25000 and c["fixed_warmup_batches"]==1024 and c["mode"]=="memory"
    r = result["result"]
    if job["arm"] != "candidate":
        assert r["effective_configuration"]["appendonly"]=="no"
        assert r["effective_configuration"]["io-threads"]=="1"
    if job["phase"]=="stages":
        assert {x["stage"]:x["expected_live"] for x in r["stages"]} == STAGES
        assert {x["phase"]:x["commands"] for x in r["work"]} == WORK
        assert r["verified_all_nil"]==r["verified_all_exact_after_refill"]==208192
        assert r["shutdown"]["proc_exited"] and r["shutdown"]["server_lifecycle_cpu_ns"]>0
        for x in r["stages"]:
            assert x["sampled_keys"]>=16 and x["server"]["pss_kib"]>0 and x["client"]["pss_kib"]>0
            if job["arm"] != "candidate":
                assert x["dbsize"]==x["expected_live"]
                assert x["memory_stats"]["keys.count"]==x["dbsize"]
                assert all(k in x["info_memory"] for k in ("allocator_allocated","allocator_active","allocator_resident",
                                                           "used_memory_dataset","used_memory_overhead"))
        delay=r["stages"][6]["since_start_ns"]-r["stages"][4]["since_start_ns"]
        assert 12_000_000_000<=delay<14_000_000_000, delay
    else:
        m = r["measurement"]
        assert m["operations"]==100000 and r["warmup"]["operations"]==4096
        assert m["errors"]==r["warmup"]["errors"]==0 and r["oracle"]["passed"]
        assert len(m["workers"])==4 and all(w["write_operations"]==25000 for w in m["workers"])
        assert r["oracle"]["verified_keys"]==208192
        assert m["periodic_observer_enabled"] == (job["mode"]=="periodic")
        assert (m["periodic_samples"]>0)==(job["mode"]=="periodic")
    return r


def main():
    a = argparse.ArgumentParser()
    a.add_argument("--case", choices=["stages","observer","full"], default="full")
    args = a.parse_args()
    assert {4,5,6,7,8,9}<=os.sched_getaffinity(0)
    tested=plan()
    if args.case!="full":
        tested["jobs"]=[j for j in tested["jobs"] if j["phase"]==args.case]
    pending=OUT/"plan.json"
    with pending.open("x") as dst:
        print(json.dumps(tested,indent=2),file=dst)
    raw=OUT/"raw"
    raw.mkdir()
    with open(LOCK, "a") as lock, (OUT/"rounds.jsonl").open("x") as records:
        fcntl.flock(lock, fcntl.LOCK_EX)
        try:
            for job in tested["jobs"]:
                print(job["id"], flush=True)
                raw_stdout=raw/(job["id"]+".json")
                raw_stderr=raw_stdout.with_suffix(".log")
                rec=job|{"plan_sha256":sha(pending),"client_elf":sha(CLIENT)}
                rec["cgroup_cpu_before"]=Path("/sys/fs/cgroup/cpu.stat").read_text()
                try:
                    assert rec["client_elf"]==tested["client_elf"] and sha(ARMS[job["arm"]][1])==job["server_elf"]
                    env=dict(os.environ, **job["env"])
                    with raw_stdout.open("xb") as stdout, raw_stderr.open("xb") as stderr:
                        with subprocess.Popen(job["argv"], stdout=stdout,stderr=stderr,env=env,start_new_session=True) as child:
                            try:
                                rec["exit"]=child.wait(timeout=70)
                            except BaseException:
                                os.killpg(child.pid, signal.SIGKILL)
                                child.wait()
                                raise
                    assert rec["exit"]==0, raw_stderr.read_text()[-300:]
                    verify(job,json.loads(raw_stdout.read_text()))
                    rec["passed"]=True
                except Exception as e:
                    rec["passed"]=False
                    rec["error"]=repr(e)
                finally:
                    rec["cgroup_cpu_after"]=Path("/sys/fs/cgroup/cpu.stat").read_text()
                    print(json.dumps(rec|{"stdout_sha256":sha(raw_stdout),"stderr_sha256":sha(raw_stderr)}),
                          file=records,flush=True)
        finally:
            fcntl.flock(lock, fcntl.LOCK_UN)
    print("complete",len(tested["jobs"]),flush=True)


if __name__=="__main__":
    main()
