"""Recompute C's 630-row native table and check source and ELF joins in the original receipts."""
import csv
import gzip
import hashlib
import io
import json
from pathlib import Path
import statistics
import subprocess
import sys
import tempfile

EVIDENCE="1756e09dbb55aa1af71165dbf1ad9f0662a22722"
ROOT="research/engine-kevy/"
PANELS=("route","combined","indexed","cross","guard-corrected","alignment","combination")


def original(path):
    return subprocess.check_output(["git","show",EVIDENCE+":"+path])


def read(path):
    data=original(ROOT+path)
    if path.endswith(".gz"):
        data=gzip.decompress(data)
    return json.loads(data)


def sweep_file(path):
    return original("research/record-layout/sweep/"+path)


def main():
    with tempfile.TemporaryDirectory() as directory:
        temp=Path(directory)
        (temp/"reduce.py").write_bytes(original(ROOT+"reduce.py"))
        for panel in PANELS:
            local=temp/panel
            local.mkdir()
            (local/"rounds.jsonl.gz").write_bytes(original(ROOT+panel+"/rounds.jsonl.gz"))
        output=subprocess.check_output([sys.executable,temp/"reduce.py"])
    expected=gzip.decompress(original(ROOT+"paired.csv.gz"))
    assert output.splitlines()==expected.splitlines()
    rows=list(csv.DictReader(io.StringIO(expected.decode())))
    assert len(rows)==630
    def primary(r):
        return r["observer"]=="throughput" and r["metric"] in ("ops_per_s","cpu_ns_op","rss_kib","pss_kib") or r["observer"]=="latency" and "p9" in r["metric"]
    def breach(r):
        value=float(r["ratio_median"])
        if r["metric"]=="ops_per_s":
            return value<0.95
        return value>(1.10 if "p9" in r["metric"] else 1.05)
    alarms=[{k:r[k] for k in ("panel","work","candidate","reference","observer","metric","ratio_median","ratio_min","ratio_max","favorable","pairs")}
            for r in rows if primary(r) and breach(r) and
            (r["panel"] in ("route","combined","indexed","cross") or r["panel"]=="combination" and r["reference"]=="base")]
    binding={}
    for folder in ("route","combined","indexed","cross","combination","epyc/memory"):
        plan=read(folder+"/plan.json.gz")
        binding[folder]={"source":plan.get("source"),"ELF":plan.get("elfs",plan.get("elf_sha256",plan.get("engines"))),
                         "jobs":len(plan.get("jobs",[])),"plan_blob":subprocess.check_output(["git","rev-parse",EVIDENCE+":"+ROOT+folder+"/plan.json.gz"],text=True).strip()}
    observer=original(ROOT+"observer-sha256.txt").decode()
    for arm in ("base","final1"):
        assert binding["combination"]["ELF"][arm] in observer
    assert binding["cross"]["ELF"]["indexed"]==binding["indexed"]["ELF"]["/eng/indexed-common"]
    durable=read("durable-owned/plan.json");counts=read("durable-owned/transitions.json")
    assert durable["elf_sha256"]["new-dynamic"]==durable["elf_sha256"]["new-static"]==counts["elf_sha256"]
    assert len(counts["cases"])==4 and all(c["acknowledged_batches"]==c["successful_wal_fdatasync"]==32 for c in counts["cases"])
    sweep=json.loads(sweep_file("source-binding.json"))
    assert sweep["release_src_git_blob"]==subprocess.check_output(["git","rev-parse","72ea102a234ff3d11a4771ef25be9a549d0eed10:src/store.rs"],text=True).strip()
    sensitive=list(csv.DictReader(io.StringIO(original(ROOT+"sensitivity/evidence/seven-metrics.csv").decode())))
    sensitive_alarms=[{k:r[k] for k in ("cell","reference","metric","ratio_median","ratio_min","ratio_max","favorable","pairs")}
                      for r in sensitive if r["candidate"]=="final1" and r["reference"].startswith("base") and breach(r)]
    sync=read("durable-owned/summary.json")
    for r in sync:
        if r["median"] is not None: assert statistics.median(r["ratios"])==r["median"]
    ttl={}
    for filename in ("initial-pairs.csv","followup-pairs.csv"):
        data=list(csv.DictReader(io.StringIO(sweep_file(filename).decode())))
        ttl[filename]={"rows":len(data),"sha256":hashlib.sha256(sweep_file(filename)).hexdigest()}
    print(json.dumps({"evidence":EVIDENCE,"native_table_rows":len(rows),"recomputed_csv_sha256":hashlib.sha256(output).hexdigest(),
                      "plans":binding,"selected_native_review_flags":alarms,"sensitivity_flags":sensitive_alarms,
                      "sync_plan":durable,"sync_verified_transitions":counts,"sweep":sweep,"ttl_pairs":ttl,
                      "sustained":read("sustained/partial-audit.json")},indent=2))


if __name__=="__main__":
    main()
