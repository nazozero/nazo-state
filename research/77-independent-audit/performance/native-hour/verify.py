"""Independently audit the immutable GitHub artifact; does not start the workload."""
import argparse
from collections import Counter
import csv
from hashlib import sha256
import json
import math
from pathlib import Path
from statistics import median
from zipfile import ZipFile

F = "ce9613752e4dcde5eaca050302e612e53300a7e2"
LOCK = "9f2f8c4c2ab4fe9238241bd8c7751740149c0c4383deb68b2611f48cab3e9b02"
MANIFEST = "8235451b8ba0bfc04b41f104421c16cefb4a236e0ec1db62c23ee90f6b078d99"
ROLES = {"all_api":960000, "get_api":768000, "replace_api":192000,
         "all_due":960000, "get_due":768000, "replace_due":192000}
ORDER = ("before_store","seeded","workers_ready","schedule_drained","oracle_complete",
         "after_remove_and_shrink","after_normal_drop","post_drop_idle")

def sha(b): return sha256(b).hexdigest()

def execute(archive,meta,out):
    out.mkdir(parents=True,exist_ok=True)
    pins=json.loads((Path(__file__).with_name("pins.json")).read_text())
    verify={}; observations={}
    def require(name,predicate):
        verify[name]=bool(predicate)
        if not predicate: raise ValueError(name)
    def gate(name,predicate):
        observations[name]=bool(predicate)
    require("archive matches GitHub index",meta["digest"]=="sha256:"+sha(archive.read_bytes()) and archive.stat().st_size==meta["size_in_bytes"])
    run=meta["workflow_run"]
    require("run and immutable workflow head",run["id"]==46692463629 and run["head_sha"]==pins["ref"] and
            meta["name"]=="u51-native-hour-46692463629-1")
    with ZipFile(archive) as z:
        require("no corrupt or duplicate ZIP member",len(set(z.namelist()))==len(z.namelist()) and z.testzip() is None)
        files={n:z.read(n) for n in z.namelist() if not n.endswith("/")}
    checks={path:digest for digest,path in (line.split(maxsplit=1) for line in files["inputs.sha256"].decode().splitlines())}
    expected={"Cargo.lock":LOCK,"docs/convergence/source-manifest.json":MANIFEST}
    for name in ("Cargo.toml","Cargo.lock","main.rs","run.py"):
        expected["native-long/"+name]=pins["files"]["research/51-frozen/native-long/"+name]["sha256"]
    require("frozen and harness build inputs",checks==expected and sha(files["frozen.Cargo.lock"])==LOCK and
            sha(files["harness.Cargo.lock"])==checks["native-long/Cargo.lock"])
    src=json.loads(files["source-verification.json"])
    require("source manifest",src["passed"] and src["files"]==130 and src["failures"]==[])
    cc=files["toolchain.txt"].decode()
    require("rustc and cargo 1.100.0",cc.startswith("rustc 1.100.0 (0ef1bc386 2026-11-09)") and
            "0ef1bc386059596dada8fb65b50425aab2ea637a" in cc and "cargo 1.100.0 " in cc)
    tree=files["feature-tree.txt"].decode()
    require("native-only feature selection","nazo-state v0.1.0 " in tree and
            all(x not in tree for x in ('nazo-state feature "persistence"',"nazo-state-server","postcard v","tokio v")))
    def js(n): return json.loads(files["native-hour/"+n])
    def rows(n): return list(map(json.loads,files["native-hour/"+n].splitlines()))
    plan,life,saved=map(js,("plan.json","lifecycle.json","summary.json"))
    events,samples=map(rows,("native.jsonl","process.jsonl"))
    used=plan["used_cpus"]
    require("one pinned hour and ELF",plan["source"]==F and plan["elapsed_minutes"]==60 and plan["sample_s"]==10 and
            plan["ordinary_keys"]==32768 and plan["main_offer_per_second"]==16000 and plan["role_population"]==100000 and
            plan["harness_sha256"]==checks["native-long/run.py"] and plan["candidate_elf_sha256"]==life["live_elf_sha256"] and
            len(used)==len(set(used))==4 and used==plan["original_affinity"][:4] and life["command"][-2:]==["60",",".join(map(str,used[:3]))])
    require("phase ordering",[e["name"] for e in events if e["kind"]=="phase"]==list(ORDER))
    phases={e["name"]:e for e in events if e["kind"]=="phase"}
    require("event shape", [e["kind"] for e in events]==["phase"]*3+["window"]*60+["global"]+["phase"]*5)
    windows=events[3:63]; glob=events[63]; aggregate={}
    require("monotonic minute markers", [e["window"] for e in windows]==list(range(1,61)) and
            all(b["elapsed_ns"]>a["elapsed_ns"] and b["cpu_ns"]>=a["cpu_ns"] for a,b in zip(windows,windows[1:])))
    for e in [*windows,glob]:
        h={r["role"]:r for r in e["hist"]};mult=60 if e["kind"]=="global" else 1
        assert len(h)==len(e["hist"])==len(ROLES) and set(h)==set(ROLES)
        for role,n in ROLES.items():
            q=h[role]
            assert q["count"]==n*mult>=100000 and 0<=q["p95_ns"]<=q["p99_ns"]<=q["p999_ns"]
        # Equivalent-bin HDR projections must respect the order induced by merging groups.
        for q in ("p95_ns","p99_ns","p999_ns"):
            for scope in ("api","due"):
                children=[h[k+"_"+scope][q] for k in ("get","replace")]
                assert min(children)<=h["all_"+scope][q]<=max(children)
            assert all(h[k+"_api"][q]<=h[k+"_due"][q] for k in ("all","get","replace"))
        aggregate[e["window"]]=h
    require("each minute and global role population; ordered quantiles",True)
    for role in ROLES:
        for q in ("p95_ns","p99_ns","p999_ns"):
            vals=[aggregate[i][role][q] for i in range(1,61)]
            assert min(vals)<=aggregate[0][role][q]<=max(vals)
    require("global quantiles within per-minute extrema",True)
    con_keys=("after_cutoff","ttl_rounds","ttl_deferred","sweeps","sweep_examined","sweep_removed")
    require("conservation",all(sum(e[k] for e in windows)==glob[k] for k in con_keys))
    denom=57_600_000;after=glob["after_cutoff"]
    gate("hourly workload and cutoff",glob["elapsed_ns"]>=3_600_000_000_000 and 0<=after<=denom//1000 and
         all(0<=e["after_cutoff"]<=960000 for e in windows))
    gate("continuous maintenance",all(e["ttl_rounds"]==1200 and e["ttl_deferred"]==0 and e["sweeps"]==60 for e in windows))
    require("all 32,768 native values, expiry and release evidence",
            phases["seeded"]["detail"]=={"resident_keys":32768} and phases["workers_ready"]["detail"]=={"expected":denom,"cpus":used[:3]} and
            phases["oracle_complete"]["detail"]=={"full_values":32768,"ttl_absent":64} and
            phases["after_remove_and_shrink"]["detail"]=={"resident":8192,"released_strong_owners":24576} and
            phases["after_normal_drop"]["detail"]=={"released_strong_owners":32768,"all_weak_handles_released":True})
    phase_list=list(phases.values())
    require("phase times and normal destructor idle",all(b["unix_ns"]>a["unix_ns"] and b["process_cpu_ns"]>=a["process_cpu_ns"] for a,b in zip(phase_list,phase_list[1:])) and
            phases["post_drop_idle"]["unix_ns"]-phases["after_normal_drop"]["unix_ns"]>=11e9 and life["exit"]==0)
    require("stable sampled worker process",len({(r["pid"],r["start_ticks"]) for r in samples})==1 and
            all(r["pid"]==samples[0]["pid"] for r in phase_list))
    gaps=[(b["mono_ns"]-a["mono_ns"])/1e9 for a,b in zip(samples,samples[1:])]
    gate("observation continuity",len(samples)>=359 and all(0<x<=20 for x in gaps))
    require("CPU counters monotonic",all(b["user_ticks"]>=a["user_ticks"] and b["system_ticks"]>=a["system_ticks"]
            for a,b in zip(samples,samples[1:])) and all(r["rss_KiB"]>=r["pss_KiB"]>0 for r in samples))
    ready=phases["workers_ready"]["unix_ns"]
    positions=[(s["unix_ns"]-ready)/1e9 for s in samples]
    steady=lambda lo,hi:[s["pss_KiB"] for t,s in zip(positions,samples) if lo<=t<hi]
    early,late=steady(600,1200),steady(3000,3600)
    em,lm=median(early),median(late);allowance=max(1024,0.05*em)
    gate("steady PSS windows",len(early)>=59 and len(late)>=59 and lm-em<=allowance)
    end=phases["schedule_drained"]["detail"]; elapsed=end["elapsed_ns"]/1e9
    require("common exposure clock",glob["elapsed_ns"]==end["elapsed_ns"])
    cpu_window=end["measured_process_cpu_ns"]/1e9; child_seconds=life["child_user_s"]+life["child_system_s"]
    cpu_observer=life["supervisor_cpu_ns"]/1e9
    sampled_ticks=sum(samples[-1][k]-samples[0][k] for k in ("user_ticks","system_ticks"))
    sample_cpu=sampled_ticks/plan["cpu_hz"]
    require("CPU accounting", sample_cpu<=child_seconds+2/plan["cpu_hz"] and 0<cpu_window<=child_seconds+2/plan["cpu_hz"])
    require("memory gates, role totals, CPU and cutoff agree with U",
            saved["complete"] and saved["cutoff"]==denom-after and saved["completed"]==denom and saved["offered"]==denom and
            math.isclose(saved["cutoff_pct"],100*(denom-after)/denom) and saved["role_histograms"]==aggregate[0] and saved["elapsed_s"]==elapsed and
            math.isclose(saved["measured_cpu_us_per_ordinary"],cpu_window*1e6/denom,abs_tol=1e-10) and
            math.isclose(saved["lifecycle_cpu_us_per_ordinary"],child_seconds*1e6/denom,abs_tol=1e-10) and
            saved["pss_drift"]==observations["steady PSS windows"] and saved["sampled_pss_warm"]=={"samples":len(early),"median_KiB":em} and
            saved["sampled_pss_late"]=={"samples":len(late),"median_KiB":lm} and saved["max_sample_gap_s"]==max(gaps))
    result={"archive":{"id":meta["id"],"sha256":sha(archive.read_bytes()),"size":archive.stat().st_size,"run":run["id"],"evidence_head":run["head_sha"]},
            "frozen_source":F,"frozen_lock":LOCK,"actual_driver_elf":life["live_elf_sha256"],"compiler":cc.strip().splitlines(),
            "input_checks":verify,"operational_gates":observations,"qualified":all(observations.values()),"U_reported_gate":saved["operational_gates"],
            "hour":{"offered":denom,"completed":aggregate[0]["all_api"]["count"],"before_or_at_cutoff":denom-after,
            "after_cutoff":after,"seconds":elapsed,"drain_inclusive_ops_s":denom/elapsed},
            "roles":aggregate[0],"per_minute_counts":ROLES,
            "per_role_minute_p999_range_ns":{role:[min(aggregate[i][role]["p999_ns"] for i in range(1,61)),max(aggregate[i][role]["p999_ns"] for i in range(1,61))] for role in ROLES},
            "maintenance":{k:glob[k] for k in con_keys[1:]},
            "cpu":{"timed_process_s":cpu_window,"child_lifetime_s":child_seconds,"observer_s_excluding_final_report":cpu_observer,
                   "observed_tick_delta_s":sample_cpu,"timed_us_per_ordinary":cpu_window*1e6/denom,
                   "lifecycle_us_per_ordinary":child_seconds*1e6/denom,"supervisor_us_per_ordinary":cpu_observer*1e6/denom,
                   "lifecycle_with_observer_us_per_ordinary":(child_seconds+cpu_observer)*1e6/denom,
                   "cpu_through_postdrop_minus_cpu_at_drained_s":(phases["post_drop_idle"]["process_cpu_ns"]-phases["schedule_drained"]["process_cpu_ns"])/1e9},
            "memory":{"warm_count":len(early),"warm_median_kib":em,"late_count":len(late),"late_median_kib":lm,"change_kib":lm-em,"allowance_kib":allowance,
                      "sample_n":len(samples),"max_sample_gap_s":max(gaps),"first_after_ready_s":positions[0],"last_after_ready_s":positions[-1],
                      "max_observed_pss_kib":max(s["pss_KiB"] for s in samples),"process_lifetime_maxrss_kib":life["maxrss_KiB"]},
            "phase_observations":[{k:r[k] for k in ("name","rss_KiB","pss_KiB","detail","unix_ns","process_cpu_ns")} for r in phase_list],
            "artifacts":{"observed_paths_sha256":{n:sha(b) for n,b in sorted(files.items())},
                         "hdr_availability":"Only count and selected quantiles were emitted. Buckets and individual timestamps cannot be independently reconstructed."}}
    with (out/"minutes.csv").open("w") as f:
        writer=csv.writer(f,lineterminator="\n")
        writer.writerow(["minute","role","count","p95_ns","p99_ns","p999_ns","window_ready_elapsed_ns","cumulative_process_cpu_ns",*con_keys])
        for e in windows:
            for h in e["hist"]:
                writer.writerow([e["window"],h["role"],h["count"],h["p95_ns"],h["p99_ns"],h["p999_ns"],e["elapsed_ns"],e["cpu_ns"],*(e[k] for k in con_keys)])
    (out/"verification.json").write_text(json.dumps(result,indent=2)+"\n")
    return result

if __name__=="__main__":
    p=argparse.ArgumentParser()
    p.add_argument("archive",type=Path);p.add_argument("metadata",type=Path);p.add_argument("out",type=Path)
    a=p.parse_args(); result=execute(a.archive,json.loads(a.metadata.read_text()),a.out)
    print(json.dumps({k:result[k] for k in ("qualified","U_reported_gate","hour","cpu","memory")}))
