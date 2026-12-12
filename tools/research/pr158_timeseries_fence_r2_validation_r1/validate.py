#!/usr/bin/env python3
"""Run exact TimeSeries fence counterexamples and candidate oracles on owned sources."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import signal
import subprocess
import sys
import time
from owned import require, run_owned, save

SOURCES = {
    "common": ("2a6ff97bcde2e1d25c507cf87f4bb2a53fe4a5a3", "5687a47063813e467d7e57b4d46e4988306e332c"),
    "fenced": ("0d3394161779010f2644d331e4cbfaee690db0fb", "7c6d89f82231a092eb6c17452c64d8a741d5409d"),
}
TESTS = [
    "failed_configuration_publication_fences_committed_keyspace",
    "shared_configuration_prepare_failure_fences_routing",
    "shared_configuration_rename_failure_fences_routing",
]
MARKER = "fenced TimeSeries admission must fail before queueing"

def ident(path):
    path = Path(path)
    with path.open("rb") as stream:
        return dict(bytes=path.stat().st_size, sha256=hashlib.file_digest(stream,"sha256").hexdigest())

def main():
    p = argparse.ArgumentParser(description=__doc__)
    for name in ("repo","output","private","target"):
        p.add_argument("--"+name,required=True,type=Path)
    p.add_argument("--role",choices=SOURCES,required=True)
    p.add_argument("--profile",choices=("full","timeseries-cluster"),required=True)
    a = p.parse_args()
    repo, out, private, target = (getattr(a,n).resolve() for n in ("repo","output","private","target"))
    require(not out.exists() and not private.exists(), "fresh owned outputs required")
    require(all(x!=repo and not x.is_relative_to(repo) for x in (out,private,target)), "outputs overlap source")
    require(all(x!=y and not x.is_relative_to(y) and not y.is_relative_to(x)
                for i,x in enumerate((out,private,target)) for y in (out,private,target)[i+1:]), "owned paths overlap")
    out.mkdir(parents=True)
    private.mkdir(parents=True)
    target.mkdir(parents=True,exist_ok=True)
    os.environ.update(CARGO_TARGET_DIR=str(target), CARGO_BUILD_JOBS="2", CARGO_INCREMENTAL="0", CARGO_TERM_COLOR="never")
    for key in ("RUSTFLAGS","CARGO_ENCODED_RUSTFLAGS","RUSTC_WRAPPER","RUSTC_WORKSPACE_WRAPPER"):
        os.environ.pop(key,None)
    record=dict(schema="pr158-timeseries-fence-independent-validation-r1", role=a.role,profile=a.profile,
                complete=False,failure=None,stages=[],oracles=[],source=SOURCES[a.role][0],tree=SOURCES[a.role][1],
                performance_measurement=False,source_mutated=False,previous_r1_executed=False)
    deadline=time.monotonic()+35*60
    def checkpoint():
        save(out/"execution.json",record)
    def interrupted(number,_frame):
        raise InterruptedError("fence validator received signal "+str(number))
    signal.signal(signal.SIGINT,interrupted)
    signal.signal(signal.SIGTERM,interrupted)
    def git(*args):
        return subprocess.check_output(["git","-C",str(repo),*args],text=True,timeout=30).strip()
    def stage(label,command,allowed=(0,)):
        directory=private/label
        directory.mkdir()
        owned={}
        record["current"]=dict(label=label,execution=owned)
        checkpoint()
        raised=None
        try:
            run_owned(command,repo,directory,checkpoint,owned,deadline)
        except BaseException as error:
            raised=error
        observed=owned.get("runner",{})
        item=dict(label=label,owned=observed,accepted_exit_codes=list(allowed))
        record["stages"].append(item)
        record.pop("current",None)
        checkpoint()
        require(observed.get("waited") is True and observed.get("quiescent") is True
                and observed.get("timed_out") is False and observed.get("interruption") is None
                and observed.get("signals")==[], "owned stage cleanup/timeout differs: "+label)
        if observed.get("exit_code") not in allowed:
            if raised is not None:
                raise raised
            raise RuntimeError("unexpected stage exit: "+label)
        if raised is not None and not isinstance(raised,ValueError):
            raise raised
        item["expected_outcome_observed"]=True
        return observed["exit_code"],directory
    try:
        require((git("rev-parse","HEAD"),git("rev-parse","HEAD^{tree}"))==SOURCES[a.role],"wrong source")
        require(not git("status","--porcelain"),"dirty source")
        record["compiler"]=subprocess.check_output(["rustc","-Vv"],text=True,timeout=30)
        require("release: 1.100.0\n" in record["compiler"] and "0ef1bc386059596dada8fb65b50425aab2ea637a" in record["compiler"],"wrong compiler")
        stage("manifest",[sys.executable,"tools/source_manifest.py","check"])
        record["formatting_passed"]=None
        if a.profile=="full":
            code,directory=stage("format",["cargo","fmt","--all","--","--check"],(0,1))
            record["formatting_passed"]=code==0
            if code:
                print("FORMAT_CHECK_FAILURE\n"+(directory/"runner.stdout.log").read_text()
                      +(directory/"runner.stderr.log").read_text(),flush=True)
        flags=[] if a.profile=="full" else ["--no-default-features","--features","timeseries,cluster"]
        for test in TESTS:
            name="cluster::pending_tests::"+test
            command=["cargo","test","--offline","--locked","-p","nazo-state-server","--lib",
                     *flags,name,"--","--exact","--nocapture","--test-threads=1"]
            expected=101 if a.role=="common" else 0
            code,directory=stage(test,command,(expected,))
            stdout=(directory/"runner.stdout.log").read_text()
            stderr=(directory/"runner.stderr.log").read_text()
            match=re.search(r"test result: (ok|FAILED)\. (\d+) passed; (\d+) failed; (\d+) ignored; (\d+) measured;",stdout)
            require(match is not None and "running 1 test" in stdout and name in stdout,"exact oracle did not run")
            values=match.groups()
            require(values==(("FAILED","0","1","0","0") if a.role=="common" else ("ok","1","0","0","0")),
                    "wrong oracle count/result")
            require((MARKER in stderr)==(a.role=="common"),"expected fence counterexample marker differs")
            row=dict(test=name,exit_code=code,expected_parent_counterexample=a.role=="common",
                     stdout=ident(directory/"runner.stdout.log"),stderr=ident(directory/"runner.stderr.log"))
            record["oracles"].append(row)
            print("FENCE_ORACLE "+json.dumps(row,sort_keys=True),flush=True)
        if a.role=="fenced" and a.profile=="timeseries-cluster":
            stage("normal-timeseries-only",["cargo","check","--offline","--locked","-p","nazo-state-server",
                   "--no-default-features","--features","timeseries","--lib","--bin","nazo-state-server"])
            record["normal_timeseries_without_cluster_or_lua_checked"]=True
        require(not git("status","--porcelain") and git("rev-parse","HEAD")==SOURCES[a.role][0],"source changed")
        require(record["formatting_passed"] is not False,"source formatting failed; original diagnostic retained")
        record["complete"]=True
    except BaseException as error:
        record["failure"]=dict(type=type(error).__name__,message=str(error))
    finally:
        stages=[x["owned"] for x in record["stages"]]
        current=record.get("current",{}).get("execution",{}).get("runner")
        if current is not None:
            stages.append(current)
        quiet=all(x.get("quiescent") is True or x.get("spawn_attempted") is False for x in stages)
        record["all_owned_stages_quiescent"]=quiet
        checkpoint()
        if quiet:
            shutil.copytree(private,out/"stages")
            save(out/"inventory.json",{"files":{p.relative_to(out).as_posix():ident(p)
                 for p in sorted(out.rglob("*")) if p.is_file()},"raw_quiescent":True})
        print("FENCE_VALIDATION "+json.dumps(record,sort_keys=True),flush=True)
    if not record["complete"]:
        raise SystemExit(1)

if __name__=="__main__":
    main()
