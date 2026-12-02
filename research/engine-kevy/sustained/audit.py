#!/usr/bin/env python3
"""Verify exact-work, custody and merged HDR for the two sustained exposures."""
import argparse
import csv
import gzip
import hashlib
import json
import math
from pathlib import Path
import statistics

ROOT=Path("/work/sustained86")
OUT=ROOT/"out"
ARMS=("nazo","kevy")


def read(path, partial=False):
    if not path.exists():
        return []
    lines=path.read_bytes().splitlines(keepends=True)
    if partial and lines and not lines[-1].endswith(b"\n"):
        lines.pop()
    return [json.loads(line) for line in lines if line.strip()]


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def hist(record):
    s=record["summary"]
    buckets=record["buckets"]
    assert buckets and sum(n for _,n in buckets)==s["samples"]
    assert all(n>0 for _,n in buckets) and all(a[0]<b[0] for a,b in zip(buckets,buckets[1:]))
    for q,k in ((.95,"p95_ns"),(.99,"p99_ns"),(.999,"p999_ns")):
        if q==.999:
            assert s["samples"]>=100000
        rank=math.ceil(q*s["samples"])
        scanned=0
        for limit,amount in buckets:
            scanned+=amount
            if scanned>=rank:
                assert limit==s[k],(q,limit,s[k])
                break


def qualified(arm,d,progress,plan):
    start=[x for x in d if x["kind"]=="start"]
    finish=[x for x in d if x["kind"]=="end"]
    loaded=[x for x in d if x["kind"]=="setup"]
    cycles=[x for x in d if x["kind"]=="minute"]
    histograms={x["role"]:x for x in d if x["kind"]=="hist"}
    assert len(start)==len(finish)==len(loaded)==1 and len(cycles)==60 and len(d)==66
    start,end,setup=start[0],finish[0],loaded[0]
    pid=start["pid"]
    assert {end["pid"],setup["pid"]}=={pid}
    assert end["elapsed_ns"]>=3600_000_000_000
    assert set(histograms)=={"aggregate","hit","miss"}
    assert end["final_verified"]==setup["keys"]==208192
    n=sum(x["ops"] for x in cycles)
    assert n==end["ops"]==plan["planned"]["read_ops"]
    assert end["reaped"]==plan["planned"]["expirations"]
    assert all(x["engine"]==arm for x in d)
    for i,x in enumerate(cycles):
        assert x["cycle"]==i and x["ops"]==15_360_000 and x["reaped"]==8192
        assert x["hit_ttl"]+x["miss_ttl"]==x["classes"][2]
        assert x["classes"]==[768000,1536000,13056000] and x["maint_calls"]==597
        assert x["aggregate"]["samples"]==240000 and x["aggregate"]["samples"]==x["hit"]["samples"]+x["miss"]["samples"]
        assert x["cleanup_first_ns"]>=45_300_000_000
        assert x["cleanup_last_ns"]<53_000_000_000
        assert 44_000_000_000<=x["first_miss_batch_started_ns"]<=46_000_000_000
        assert x["reader_cpu_ns"]>0 and x["resources"]["pss_kib"]>0 and x["resources"]["rss_kib"]>0
    for r in histograms.values():
        hist(r)
    counts={}
    for role in ("hit","miss"):
        for upper,c in histograms[role]["buckets"]:
            counts[upper]=counts.get(upper,0)+c
    assert histograms["aggregate"]["buckets"]==[[k,v] for k,v in sorted(counts.items())]
    assert histograms["aggregate"]["summary"]["samples"]==n//64
    for role,r in histograms.items():
        assert r["summary"]["samples"]==sum(x[role]["samples"] for x in cycles)
    events=[x for x in progress if x["arm"]==arm]
    assert events[0]["event"]=="launch" and events[0]["pid"]==pid and events[-1]["event"]=="reaped"
    assert events[-1]["pid"]==pid and events[-1]["code"]==0
    assert events[-1]["stdout_sha256"]==sha(OUT/f"{arm}.jsonl")
    assert events[-1]["stderr_sha256"]==sha(OUT/f"{arm}.stderr")
    assert (OUT/f"{arm}.stderr").stat().st_size==0
    snapshots=[x["process"] for x in events if x["event"]=="alive" and x["process"]]
    assert len(snapshots)>=237 and len({x["proc_start_ticks"] for x in snapshots})==1
    assert all(x["pid"]==pid and x["cpus"]=="4-8" for x in snapshots)
    assert all(p["cpu_ticks"]<=q["cpu_ticks"] for p,q in zip(snapshots,snapshots[1:]))
    assert max(int(x["threads"]) for x in snapshots)==5
    def series(k):
        values=[x[k] for x in cycles]
        return dict(min=min(values),median=statistics.median(values),max=max(values),sum=sum(values))
    rss=[s["resources"]["rss_kib"] for s in cycles]
    pss=[s["resources"]["pss_kib"] for s in cycles]
    elapsed=end["elapsed_ns"]/1e9
    result=dict(pid=pid,start_epoch_ms=start["epoch_ms"],end_epoch_ms=end["epoch_ms"],elapsed_seconds=elapsed,
       operations=n,ops_per_second=n/elapsed,whole_process_cpu_ns=end["total_process_cpu_ns"],
       mean_cpu_cores=end["total_process_cpu_ns"]/end["elapsed_ns"],
       cpu_ns_per_read_including_maintenance=end["total_process_cpu_ns"]/n,
       raw_output_sha256=events[-1]["stdout_sha256"],custody_observations=len(snapshots),
       loaded_rss_kib=setup["loaded"]["rss_kib"],loaded_pss_kib=setup["loaded"]["pss_kib"],
       minute_sampled_peak_rss_kib=max(rss),minute_sampled_peak_pss_kib=max(pss),lifetime_rss_hwm_kib=end["loaded_end"]["lifetime_rss_peak_kib"],
       pss_first_five_median=statistics.median(pss[:5]),pss_last_five_median=statistics.median(pss[-5:]),
       end_loaded_pss_kib=end["loaded_end"]["pss_kib"],end_loaded_rss_kib=end["loaded_end"]["rss_kib"],
       setup_wall_ns=setup["setup_wall_ns"],setup_cpu_ns=setup["setup_cpu_ns"],
       reaped=end["reaped"],hot_refilles=60*8192,final_oracle_keys=end["final_verified"],
       final_oracle_cpu_end_proc_ticks=end["after_final_oracle"]["cpu_seconds"],
       roles={role:row["summary"] for role,row in histograms.items()},
       per_minute={k:series(k) for k in ["reader_cpu_ns","maint_calls","maint_cpu_ns","maint_wall_ns","maint_examined_or_sampled",
           "logical_cpu_ns","logical_wall_ns","refill_cpu_ns","refill_wall_ns","refill_verify_cpu_ns","refill_verify_wall_ns",
           "cleanup_first_ns","cleanup_last_ns","first_miss_batch_started_ns","hit_ttl","miss_ttl","late_slots_over_5ms","batch_overruns","max_wake_ns"]})
    return result,cycles


def main():
    parser=argparse.ArgumentParser()
    parser.add_argument("--complete",action="store_true")
    args=parser.parse_args()
    events=read(OUT/"progress.jsonl",partial=not args.complete)
    if not args.complete:
        for arm in ARMS:
            own=[x for x in events if x["arm"]==arm]
            cycles=[x["cycle"] for x in read(OUT/f"{arm}.jsonl",partial=True) if x["kind"]=="minute"]
            print(arm,len(cycles),own[-1] if own else None)
        return
    plan=json.loads((OUT/"plan.json").read_text())
    summary={"plan_sha256":sha(OUT/"plan.json"),"source":plan["engine_source"],"actual_elf":plan["elf"],
             "comparison":plan["comparison"],"arms":{}}
    fixtures=read(OUT/"fixtures.jsonl")
    assert len(fixtures)==2 and {f["engine"] for f in fixtures}==set(ARMS)
    assert all(f["removed"]==f["verified_hot_keys"]==8192 for f in fixtures)
    raw_cycles=[]
    for arm in ARMS:
        report,cycles=qualified(arm,read(OUT/f"{arm}.jsonl"),events,plan)
        summary["arms"][arm]=report
        raw_cycles.extend(cycles)
        raw=(OUT/f"{arm}.jsonl").read_bytes()
        (OUT/f"{arm}.jsonl.gz").write_bytes(gzip.compress(raw,mtime=0))
    assert summary["arms"]["nazo"]["end_epoch_ms"]<summary["arms"]["kevy"]["start_epoch_ms"]
    (OUT/"audit.json").write_text(json.dumps(summary,indent=2)+"\n")
    with (OUT/"minutes.csv").open("w",newline="") as handle:
        obs=[]
        for cycle in raw_cycles:
            row={k:v for k,v in cycle.items() if not isinstance(v,(list,dict))}
            row.update({k:v for k,v in cycle["resources"].items()})
            for k in ("aggregate","hit","miss"):
                row.update({k+"_"+name:value for name,value in cycle[k].items()})
            obs.append(row)
        writer=csv.DictWriter(handle,list(obs[0]))
        writer.writeheader()
        writer.writerows(obs)


if __name__=="__main__":
    main()
