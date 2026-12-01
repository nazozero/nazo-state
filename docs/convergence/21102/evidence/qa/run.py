#!/usr/bin/env python3
"""Run unchanged 21001 functional/fault clients and the large-owner 21102 probe."""
import argparse
import fcntl
import hashlib
import json
import os
from pathlib import Path
import platform
import shutil
import signal
import subprocess
import tempfile
import tomllib

EVIDENCE = "284f1bad69a230b2be27b42e7272f3d406a1f60e"
PREFIX = "docs/convergence/21001/receipts"
BASE = "c0e4b1f21f1eb214c9b0a956e886fdca0f468d61"
HERE = Path(__file__).resolve().parent


def run(args, **kw):
    return subprocess.run(args, capture_output=True, text=True, **kw)


def output(*args, **kw):
    return subprocess.check_output(args, text=True, **kw).strip()


def digest(data):
    return hashlib.sha256(data).hexdigest()


def file_digest(path):
    return digest(path.read_bytes())


def save(path, obj):
    path.write_text(json.dumps(obj, indent=2)+"\n")


def registry(path):
    return {(p["name"], p["version"], p["checksum"]) for p in tomllib.loads(path.read_text())["package"] if "source" in p}


def compile_bin(stage, name, profile, sync=False):
    cmd = ["cargo", "+1.100.0", "build", "-j", "2", "--locked", "--offline", "--bin", name,
           "--message-format=json"]
    if profile == "release":
        cmd.append("--release")
    if sync:
        cmd.extend(["--features", "sync"])
    result = run(cmd, cwd=stage, check=True)
    return Path(next(x["executable"] for line in result.stdout.splitlines()
                     if (x:=json.loads(line)).get("executable") and x["target"]["name"] == name))


def inspect_snapshots(stage, exe, data_root):
    import struct
    import zlib
    with tempfile.TemporaryDirectory(prefix="21102-snapshot-", dir=data_root) as tmp:
        result = run([exe,tmp], timeout=60, check=True)
        (stage/"snapshots.txt").write_text(result.stdout)
        layouts = {}
        for shards,name in [(1,"same"),(16,"cross")]:
            rows = [r.split() for r in result.stdout.splitlines()]
            blocks = [r for r in rows if r[0]=="block" and int(r[1])==shards]
            end = [r for r in rows if r[0]=="passed" and int(r[1])==shards]
            assert len(end)==1 and int(end[0][4])==129 and len(blocks)==16
            assert [int(r[2]) for r in blocks]==list(range(16))
            assert all(int(r[3])+int(r[4])==256 for r in blocks)
            data = Path(tmp,name,"state.wal").read_bytes()
            assert data[:8]==b"NZSTATE1"
            at,frames=8,0
            while at<len(data):
                size,inv,crc=struct.unpack_from("<QQI",data,at)
                assert size ^ inv == 0xffffffffffffffff
                payload=data[at+20:at+20+size]
                assert len(payload)==size and payload[0]==2 and zlib.crc32(payload)==crc
                at+=20+size
                frames+=1
            assert at==len(data) and frames==259
            layouts[name]={"generations":128,"stress_snapshots":4096,"stress_present":sum(int(r[3]) for r in blocks),
                           "stress_empty":sum(int(r[4]) for r in blocks),"shards":shards,"left_key":int(end[0][2]),
                           "right_key":int(end[0][3]),"serialize_gated_replace_and_delete":True,
                           "positive_cross_shard_witness":shards==16,"reopen_empty_and_generation_129":True,
                           "frames":frames,"wal_sha256":digest(data)}
    return layouts


def main():
    parser=argparse.ArgumentParser()
    parser.add_argument("--mode", choices=["stack","all"], default="all")
    for name in ["source","fixture-repo","data-root","out"]:
        parser.add_argument("--"+name, required=True, type=Path)
    parser.add_argument("--sha",required=True)
    args=parser.parse_args()
    root=args.source.resolve()
    out=args.out.resolve()
    out.mkdir(parents=True,exist_ok=False)
    assert output("git","-C",root,"rev-parse","HEAD")==args.sha
    assert not output("git","-C",root,"status","--porcelain","--untracked-files=no")
    receipt={"commit":args.sha,"tree":output("git","-C",root,"rev-parse","HEAD^{tree}"),"inherited_fixture_commit":EVIDENCE,
             "rustc":output("rustc","+1.100.0","-vV"),"kernel":platform.release(),"cargo":output("cargo","+1.100.0","-V"),
             "fs":output("findmnt","-n","-o","SOURCE,FSTYPE,OPTIONS","-T",str(args.data_root)),
             "root_lock_sha256":file_digest(root/"Cargo.lock"),"manifest_sha256":file_digest(root/"Cargo.toml"),
             "runner_sha256":file_digest(Path(__file__)),"large_driver_sha256":file_digest(HERE/"large_owned.rs"),"fixtures":{}}
    env=dict(os.environ,NAZO_TEST_DIRECTORY=str(args.data_root.resolve()))
    with tempfile.TemporaryDirectory(prefix="21102-owned-client-") as work:
        tmp=Path(work)
        manifest=f'''[package]
name="bounded-owned-qa"
version="0.0.0"
edition="2024"
[dependencies]
nazo-state={{path={json.dumps(str(root))}}}
serde={{version="1",features=["derive"],optional=true}}
[features]
sync=["nazo-state/persistence","dep:serde"]
[profile.release]
debug=1
lto="thin"
codegen-units=1
'''
        (tmp/"src/bin").mkdir(parents=True)
        (tmp/"Cargo.toml").write_text(manifest)
        shutil.copyfile(root/"Cargo.lock",tmp/"Cargo.lock")
        shutil.copyfile(HERE/"large_owned.rs",tmp/"src/bin/large_owned.rs")
        shutil.copyfile(HERE/"duplicate_model.rs",tmp/"src/bin/duplicate_model.rs")
        for target,path in [("eq_unwind","core-audit/eq_unwind.rs"),("sync_atomicity","sync-concurrency/sync_atomicity.rs")]:
            data=subprocess.check_output(["git","-C",args.fixture_repo,"show",EVIDENCE+":"+PREFIX+"/"+path])
            (tmp/"src/bin"/(target+".rs")).write_bytes(data)
            receipt["fixtures"][target]={"path":PREFIX+"/"+path,"sha256":digest(data)}
        with open("/tmp/nazo-state-round5-timing.lock","a") as lock:
            fcntl.flock(lock,fcntl.LOCK_EX)
            output("cargo","+1.100.0","metadata","--offline","--format-version=1",cwd=tmp)
            assert registry(tmp/"Cargo.lock")<=registry(root/"Cargo.lock")
            receipt["consumer_lock_sha256"]=file_digest(tmp/"Cargo.lock")
            shutil.copyfile(tmp/"Cargo.lock",out/"consumer.lock")
            receipts=[]
            receipt["large_owner_rows"]=receipts
            for profile,stack_multiple in [("release",16),("debug",48)]:
                exe=compile_bin(tmp,"large_owned",profile)
                for size in [16384,65536]:
                    for width in [1,2,3,4,5,8,31,63,64]:
                        # Fixed worker budget independent of submitted width.
                        stack=size*stack_multiple
                        r=run([exe,str(size),str(stack),str(width)],timeout=20)
                        row={"profile":profile,"elf_sha256":file_digest(exe),"payload_bytes":size,
                             "worker_stack_bytes":stack,"width":width,"status":r.returncode,
                             "stdout":r.stdout.strip(),"stderr":r.stderr.strip()}
                        if r.returncode==0:
                            check=json.loads(r.stdout)
                            assert check["created"]==check["dropped"]==width*7
                        receipts.append(row)
            save(out/"receipt.json",receipt)
            if args.mode=="all":
                cmd=["cargo","+1.100.0","test","-j","2","--offline","--locked","--features","persistence",
                    "--test","owned_many","--test","owned_many_durable","--","--test-threads=1"]
                r=run(cmd,cwd=root,env=env,check=True)
                (out/"core-tests.log").write_text(r.stdout+r.stderr)
                unit=run(["cargo","+1.100.0","test","-j","2","--offline","--locked","--features","persistence","--lib","store::batch::tests::","--","--test-threads=1"],cwd=root,env=env,check=True)
                (out/"private-batch-tests.log").write_text(unit.stdout+unit.stderr)
                text=output("cargo","+1.100.0","test","-j","2","--offline","--locked","--features","persistence","--test","owned_many_durable","--no-run","--message-format=json",cwd=root)
                fault_bin=next(x["executable"] for line in text.splitlines() if (x:=json.loads(line)).get("executable") and x["target"]["name"]=="owned_many_durable")
                cmd=["python3",root/"tools/acceptance/check_owned_many_faults.py","--test-binary",fault_bin,"--data-root",args.data_root,"--output",out/"faults.json"]
                r=run(cmd,cwd=root,check=True)
                (out/"faults.log").write_text(r.stdout+r.stderr)
                record=json.loads((out/"faults.json").read_text())
                assert len(record["cases"])==12 and all(c["after_reopen"]["tail_bytes"]==0 for c in record["cases"])
                old_faults=json.loads(subprocess.check_output(["git","-C",args.fixture_repo,"show",EVIDENCE+":"+PREFIX+"/correctness/faults.json"]))
                prior={(r["operation"],r["phase"]):r for r in old_faults["cases"]}
                receipt["wal_byte_comparison_21001"]=[{"op":r["operation"],"phase":r["phase"],
                    "before_same":r["before_reopen"]==prior[r["operation"],r["phase"]]["before_reopen"],
                    "after_same":r["after_reopen"]==prior[r["operation"],r["phase"]]["after_reopen"]} for r in record["cases"]]
                model_bin=compile_bin(tmp,"duplicate_model","debug")
                model=run([model_bin],env=env,check=True)
                receipt["duplicate_model"]=json.loads(model.stdout)
                receipt["duplicate_model_source_sha256"]=file_digest(HERE/"duplicate_model.rs")
                eq_bin=compile_bin(tmp,"eq_unwind","debug")
                eq=run([eq_bin],env=env,check=True)
                (out/"eq-unwind.stderr").write_text(eq.stderr)
                receipt["eq_unwind"]=json.loads(eq.stdout)
                sync_bin=compile_bin(tmp,"sync_atomicity","debug",sync=True)
                receipt["sync_snapshots"]=inspect_snapshots(out,sync_bin,args.data_root)
                receipt["faults"]=len(record["cases"])
                receipt["elf_sha256"]={"eq":file_digest(eq_bin),"sync":file_digest(sync_bin),"fault":file_digest(Path(fault_bin)),"duplicate_model":file_digest(model_bin)}
                receipt["artifacts_sha256"]={p.name:file_digest(p) for p in out.iterdir() if p.name!="receipt.json"}
                save(out/"receipt.json",receipt)
    print(args.sha, args.mode, "large successes",sum(r["status"]==0 for r in receipts),"/",len(receipts),"output",out)


if __name__=="__main__":
    main()
