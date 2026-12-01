#!/usr/bin/env python3
"""Recompute C's archived round-77 data from an unmodified commit checkout."""
import argparse
from collections import Counter
import hashlib
import json
from pathlib import Path
import statistics

REF = "49d1cd59afd024985e770cdaa101c49a762d3615"
URL = f"https://github.com/nazozero/nazo-state/tree/{REF}/research/75-service/round77"
med = statistics.median


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--src", type=Path, default=Path("research/75-service/round77"), help="round77 directory")
    p.add_argument("--out", type=Path, help="new JSON file (default stdout)")
    a = p.parse_args()
    checked = {}
    for line in (a.src/"SHA256SUMS").read_text().splitlines():
        expected, name = line.split(maxsplit=1)
        if name.startswith("evidence/"):
            actual = hashlib.sha256((a.src/name).read_bytes()).hexdigest()
            assert actual == expected, (name, expected, actual)
            checked[name] = actual

    def rows(name):
        path = "evidence/"+name+".jsonl"
        assert path in checked
        return [json.loads(x) for x in (a.src/path).read_text().splitlines()]

    def manifest(name):
        path = "evidence/"+name+".manifest.json"
        assert path in checked
        return json.loads((a.src/path).read_text())

    epoll, sync, delay = rows("epoll-paired"), rows("sync-same-elf"), rows("sync-delay-final")
    deploy, long = rows("scale-final"), rows("long-final")[0]
    for x in epoll + deploy + [long]:
        assert x["completed"] + x["dropped"] == x["offered"]
        assert x["errors"] == 0 and x["oracle_keys"] == 8192 and x["before_cutoff"] <= x["completed"]
        assert x["ordered_stages"] == ["producer_lateness","user_fifo","encode","tcp_request_wall","due_to_reply"]
        assert all(h["count"] == x["completed"] for h in x["latency_ns"])
    for x in sync + delay:
        assert x["offered"] == 10000 == x["completed"] + x["dropped"] and x["tcp_ns"]["count"] == x["completed"]
    for name,arms in (("epoll-paired",("poller","epoller")),("sync-same-elf",("uncapped","sliced")),
                      ("sync-delay-final",("uncapped","sliced"))):
        identities = manifest(name)["elf_sha256"]
        assert identities[arms[0]] == identities[arms[1]]
    hz = manifest("epoll-paired")["clock_ticks"]
    cells = []
    for n,idle in ((4,0),(4,500),(64,384),(256,0)):
        for arm in ("poller","epoller"):
            rr = [r for r in epoll if (r["active"],r["idle"],r["arm"])==(n,idle,arm)]
            assert sorted(r["rep"] for r in rr)==[0,1,2]
            def aggregate(f):
                return med([f(r) for r in rr])
            cpu_srv = lambda r: r["server_ticks"]/hz/r["completed"]*1e6
            cpu_cli = lambda r: r["client_cpu_ns"]/r["completed"]/1e3
            cells.append(dict(active=n,idle=idle,arm=arm,
                offered_ops_s=rr[0]["rate"], completed_ops_s=aggregate(lambda r:r["completed"]*1e9/r["wall_ns"]),
                server_cpu_us_op=aggregate(cpu_srv),load_cpu_us_op=aggregate(cpu_cli),
                service_and_load_cpu_us_op=aggregate(lambda r:cpu_srv(r)+cpu_cli(r)),
                median_of_run_P999_ms={k:aggregate(lambda r:r["latency_ns"][i]["p999"]/1e6)
                                       for i,k in enumerate(rr[0]["ordered_stages"])},
                late_or_dropped_per_round=[r["offered"]-r["before_cutoff"] for r in rr]))
    fairness = []
    for data in (sync,delay):
        for r in data:
            fairness.append(dict(arm=r["arm"],rep=r["rep"],pre_sync_delay_us=r["delay_us"],offered=r["offered"],
                locally_unadmitted=r["dropped"],completed=r["completed"],before_cutoff=r["before_cutoff"],
                tcp_completed_p99_ms=r["tcp_ns"]["p99"]/1e6, real_sync_p50_ms=r["sync"]["real_ns"]["p50"]/1e6,
                overlapped_sync_sample_count=r["sync_overlap_tcp_ns"]["count"]))
    ratios = []
    for rep in (0,1,2):
        def chosen(name):
            return next(r for r in deploy if (r["active"],r["idle"],r["rep"],r["arm"]) == (4,0,rep,name))
        x,y=chosen("candidate"),chosen("valkey")
        ratios.append(x["latency_ns"][-1]["p999"]/y["latency_ns"][-1]["p999"])
    trace = []
    for r in rows("interference-epoll")+rows("trace-controls"):
        trace.append(dict(case=r["case"],offered=r["offered"],dropped=r["dropped"],tcp_max_ms=r["tcp_ns"]["max"]/1e6,
                          exec_trace=r["trace"]["command"]["durations_ns"],sweep_trace=r["trace"]["sweep"]["durations_ns"],
                          req_overlapping_sweep=r["trace"]["sweep"]["overlap_tcp_ns"]))
    out = dict(ref=REF,source=URL,archive_only=True,verified_evidence_files=len(checked),
            per_file_sha256=checked,rows=dict(epoll=len(epoll),true_sync=len(sync),delayed_true_sync=len(delay),
            deployment=len(deploy),trace=len(trace),continuous=1),
            epoll=cells,sync=fairness,production_4active_candidate_over_valkey_P999_by_round=ratios,interference=trace,
            continuous=dict(offered=long["offered"],completed=long["completed"],before_cutoff=long["before_cutoff"],
               latency_ns=dict(zip(long["ordered_stages"],long["latency_ns"])),peak_KiB=long["peak_kib"],
               server_pss_KiB_samples=dict(Counter(r["server"]["Pss"] for r in long["resource_samples"])),
               first_hot_client_pss_KiB=long["resource_samples"][1]["client"]["Pss"],
               last_client_pss_KiB=long["resource_samples"][-1]["client"]["Pss"]),
            slow=rows("boundary-epoll")[0],churn=rows("churn")[0])
    rendered = json.dumps(out,indent=2,sort_keys=True)+"\n"
    if a.out:
        with a.out.open("x") as f:
            f.write(rendered)
    else:
        print(rendered,end='')


if __name__ == "__main__":
    main()
