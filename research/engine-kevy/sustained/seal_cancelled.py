#!/usr/bin/env python3
"""Freeze only complete exposure records from a stopped, unpaired run."""
import gzip
import hashlib
import json
from pathlib import Path

OUT=Path("/work/sustained86/out")


def sha(blob):
    return hashlib.sha256(blob).hexdigest()


def seal(filename):
    raw=(OUT/filename).read_bytes()
    lines=raw.splitlines(keepends=True)
    complete=b"".join(part for part in lines if part.endswith(b"\n"))
    (OUT/(filename+".gz")).write_bytes(gzip.compress(complete,mtime=0))
    return [json.loads(line) for line in complete.splitlines()], sha(complete), len(raw)-len(complete)


def main():
    stop=json.loads((OUT/"stop-receipt.json").read_text())
    assert stop["remaining_live_workers"]==stop["remaining_live_launchers"]==[]
    assert not stop["kevy_started"] and not (OUT/"kevy.jsonl").exists()
    observations,event_sha,omitted_events=seal("progress.jsonl")
    data,raw_sha,omitted_data=seal("nazo.jsonl")
    assert {x["arm"] for x in observations}=={"nazo"}
    assert not any(x["kind"] in ("end","hist") for x in data)
    assert (OUT/"nazo.stderr").stat().st_size==0
    start=[x for x in data if x["kind"]=="start"]
    setup=[x for x in data if x["kind"]=="setup"]
    assert len(start)==len(setup)==1
    assert len({start[0]["pid"],setup[0]["pid"],stop["workers_at_stop"][0]["pid"]})==1
    snapshots=[x["process"] for x in observations if x["event"]=="alive" and x["process"]]
    assert len({x["proc_start_ticks"] for x in snapshots})==1
    assert all(x["pid"]==start[0]["pid"] and x["cpus"]=="4-8" for x in snapshots)
    minutes=[x for x in data if x["kind"]=="minute"]
    assert len(minutes)==stop["complete_minutes"]
    for i,x in enumerate(minutes):
        assert x["cycle"]==i and x["ops"]==15_360_000 and x["reaped"]==8192
        assert x["classes"]==[768000,1536000,13056000]
        assert x["aggregate"]["samples"]==240000
        assert x["cleanup_last_ns"]<53_000_000_000 and x["maint_calls"]==597
    assert sum(x["ops"] for x in minutes)==stop["verified_reads"]
    assert sum(x["reaped"] for x in minutes)==stop["verified_reclaimed_and_refilled"]
    report=dict(status="stopped early; Nazo exposure only",paired_windows=0,
                pid=start[0]["pid"],start_epoch_ms=start[0]["epoch_ms"],
                stopped_utc=stop["verified_stopped_utc"],complete_minutes=len(minutes),
                verified_reads=stop["verified_reads"],verified_reclaimed_and_refilled=stop["verified_reclaimed_and_refilled"],
                total_api_samples=sum(x["aggregate"]["samples"] for x in minutes),
                late_batch_wake_over_5ms=sum(x["late_slots_over_5ms"] for x in minutes),
                batches_overrun_time_slot=sum(x["batch_overruns"] for x in minutes),
                pss_kib_range=[min(x["resources"]["pss_kib"] for x in minutes),max(x["resources"]["pss_kib"] for x in minutes)],
                continuity_receipt_count=len(snapshots),completed_nazo_jsonl_sha256=raw_sha,
                progress_jsonl_sha256=event_sha,omitted_partial_line_bytes={"nazo":omitted_data,"progress":omitted_events},
                immutable_plan_sha256=sha((OUT/"plan.json").read_bytes()),
                kevy_launched=False,end_oracle_executed=False)
    (OUT/"partial-audit.json").write_text(json.dumps(report,indent=2)+"\n")
    print(json.dumps(report))


if __name__=="__main__":
    main()
