#!/usr/bin/env python3
"""Recheck the raw lifecycle receipts and summarize only like-for-like scopes."""
import argparse
from collections import defaultdict
import csv
import gzip
import json
import statistics
from pathlib import Path

from run import ARMS, OUT, OLD, STAGES, sha, verify


def load(path):
    return json.loads(path.read_text())


def json_lines(path):
    return [json.loads(s) for s in path.read_text().splitlines()]


def csv_file(name, rows):
    keys = list(dict.fromkeys(key for row in rows for key in row))
    with (OUT/name).open("w", newline="") as out:
        writer = csv.DictWriter(out, keys)
        writer.writeheader()
        writer.writerows(rows)


def dist(values, prefix=""):
    seq = list(values)
    return {prefix+"low":min(seq), prefix+"median":statistics.median(seq),
            prefix+"high":max(seq), prefix+"n":len(seq)}


def rss_fields(snapshot):
    return {prefix+"_"+metric: values[metric] for prefix,values in snapshot.items()
            for metric in ("rss_kib","pss_kib")}


def merge_rounds(plan_path, receipts, complete):
    plan = load(plan_path)
    old = json_lines(OLD/"out/rounds.jsonl")
    jobs = plan["jobs"]
    if complete:
        assert len(receipts)==len(jobs)==27
    assert len(receipts)<=len(jobs)
    stages, work, observer, shutdown = [], [], [], []
    for job, rec in zip(jobs, receipts):
        assert all(rec[k]==v for k,v in job.items())
        assert rec["plan_sha256"]==sha(plan_path) and rec["client_elf"]==plan["client_elf"]
        path=OUT/"raw"/(job["id"]+".json")
        assert sha(path)==rec["stdout_sha256"] and sha(path.with_suffix(".log"))==rec["stderr_sha256"]
        assert rec["passed"] and rec["exit"]==0, (job["id"],rec.get("error"))
        data = load(path)
        r=verify(job,data)
        kx={k:job[k] for k in ["id","rep","arm","mode"]}
        kx["stdout_sha256"]=rec["stdout_sha256"]
        oldrow=next(o for o in old if o["id"]==job["original_job"])
        if job["phase"]=="stages":
            for s in r["stages"]:
                base=kx|{k:s[k] for k in ["stage","expected_live","dbsize","sampled_keys",
                    "since_start_ns","sample_wall_ns","probe_wall_ns","client_cpu_ns"]}
                base["server_cpu_since_start_ns"]=round(s["server"]["cpu_seconds"]*1e9)
                base.update(rss_fields({k:s[k] for k in ("client","server","total")}))
                base["server_lifetime_vmhwm_kib"]=s["server"]["lifetime_rss_peak_kib"]
                base["client_lifetime_vmhwm_kib"]=s["client"]["lifetime_rss_peak_kib"]
                base.update({f"info_{key}_bytes":value for key,value in s["info_memory"].items()
                             if key not in ("active_defrag_running","lazyfree_pending_objects")})
                base.update({f"info_{key}":s["info_memory"].get(key)
                             for key in ("active_defrag_running","lazyfree_pending_objects")})
                base.update({"stats_"+key:value for key,value in (s["memory_stats"] or {}).items()})
                stages.append(base)
            work.extend(kx|p for p in r["work"])
            shutdown.append(kx|r["shutdown"]|{"nil_keys":r["verified_all_nil"],"reused_keys":r["verified_all_exact_after_refill"]})
        else:
            m=r["measurement"]
            base=kx|{k:m[k] for k in ["operations","operations_per_second","elapsed_seconds","server_cpu_ns","client_cpu_ns",
                  "total_cpu_ns_per_operation","periodic_samples","periodic_observer_cpu_ns","periodic_observer_wall_ns"]}
            for marker in ["before","after","sampled_peak"]:
                t=rss_fields({p:m[f"{p}_{marker}"] for p in ["client","server"]})
                if marker=="sampled_peak":
                    t["coincident_total_rss_kib"]=m["total_sampled_peak"]["rss_kib"]
                    t["coincident_total_pss_kib"]=m["total_sampled_peak"]["pss_kib"]
                base.update({marker+"_"+key: val for key,val in t.items()})
            base.update({"original82_sampled_peak_"+key: val for key,val in rss_fields(oldrow["memory_peaks"]).items()})
            observer.append(base)
    return plan,stages,work,shutdown,observer


def paired_stages(stages):
    out=[]
    for label, live in STAGES.items():
        groups={arm:{x["rep"]:x for x in stages if x["stage"]==label and x["arm"]==arm} for arm in ARMS}
        for reference in ("redis","valkey"):
            arm = groups["candidate"]
            ref = groups[reference]
            reps=sorted(arm.keys() & ref.keys())
            if not reps:
                continue
            metrics=[prefix+"_"+metric for prefix in ("client","server","total") for metric in ("rss_kib","pss_kib")]
            for k in metrics:
                out.append(dict(stage=label, live_keys=live, reference=reference, metric=k)|
                           dist((arm[r][k]-ref[r][k] for r in reps),"delta_kib_")|
                           dist((arm[r][k]/ref[r][k] for r in reps),"ratio_"))
    return out


def paired_observer(observer):
    out=[]
    labels=["operations_per_second","total_cpu_ns_per_operation","server_cpu_ns","client_cpu_ns",
            "before_server_pss_kib","after_server_pss_kib","before_server_rss_kib","after_server_rss_kib"]
    for arm in ARMS:
        light={x["rep"]:x for x in observer if x["mode"]=="light" and x["arm"]==arm}
        periodic={x["rep"]:x for x in observer if x["mode"]=="periodic" and x["arm"]==arm}
        reps=sorted(light.keys() & periodic.keys())
        if not reps:
            continue
        for k in labels:
            data=[periodic[r][k]/light[r][k] for r in reps]
            out.append(dict(arm=arm, metric=k, **dist(data), by_rep=" ".join(f"{r}:{v:.8f}" for r,v in zip(reps,data))))
        for k in ("periodic_observer_cpu_ns","periodic_observer_wall_ns"):
            data=[periodic[r][k]/periodic[r]["periodic_samples"] for r in reps]
            out.append(dict(arm=arm, metric=k+"_per_sample", **dist(data), by_rep=" ".join(f"{r}:{v:.8f}" for r,v in zip(reps,data))))
    return out


def main():
    parser=argparse.ArgumentParser()
    parser.add_argument("--complete",action="store_true")
    args=parser.parse_args()
    path=OUT/"plan.json"
    rr=json_lines(OUT/"rounds.jsonl")
    plan, stages, work, shutdown, observer=merge_rounds(path,rr,args.complete)
    csv_file("stages.csv",stages)
    csv_file("work.csv",work)
    csv_file("shutdown.csv",shutdown)
    csv_file("observer.csv",observer)
    pairs=paired_stages(stages)
    obs=paired_observer(observer)
    csv_file("stage-pairs.csv",pairs)
    csv_file("observer-pairs.csv",obs)
    if args.complete:
        assert len(stages)==81 and len(work)==63 and len(shutdown)==9 and len(observer)==18
        cgroup=lambda event,k:dict(x.split() for x in event[k].splitlines())
        throttled=sum(int(cgroup(r,"cgroup_cpu_after")["nr_throttled"])-int(cgroup(r,"cgroup_cpu_before")["nr_throttled"]) for r in rr)
        audit={k:plan[k] for k in ["old_plan_sha256","client_elf","old_client_elf","frozen_server_elfs","old_source",
                                   "official_references","inputs","environment"]}
        audit.update(plan_sha256=sha(path), source_outputs_reverified=True, cgroup_throttles=throttled,
                     lifecycle_rounds=len(shutdown),observer_rounds=len(observer),stages=len(stages),
                     nil_keys_verified=sum(r["nil_keys"] for r in shutdown),
                     refilled_payloads_verified=sum(r["reused_keys"] for r in shutdown))
        (OUT/"audit.json").write_text(json.dumps(audit,indent=2)+"\n")
        (OUT/"plan.json.gz").write_bytes(gzip.compress(path.read_bytes(),mtime=0))
    for x in pairs:
        if x["metric"]=="server_pss_kib":
            print(x["stage"],x["reference"],x["ratio_n"],round(x["ratio_median"],4),
                  round(x["delta_kib_median"]/1024,3))
    for x in obs:
        if x["metric"] in ("operations_per_second","periodic_observer_cpu_ns_per_sample","periodic_observer_wall_ns_per_sample"):
            print(x["arm"],x["metric"],x["n"],round(x["median"],4))


if __name__=="__main__":
    main()
