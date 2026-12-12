#!/usr/bin/env python3
"""Actual explicit patched-source Lua lib gates. No product performance measurement."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import signal
import subprocess
import time
import tomllib
from owned import require, run_owned, save
from cargo_messages import parse_cargo_output

HERE=Path(__file__).resolve().parent
SOURCES={
 "common":("dd4cf155597b9f431f355ca9417decee9c4b5d4d","39eac677e00e7f16676c712eed05c6b93e11bd56"),
 "candidate":("7f3a1e4dc921a71390bddffa63ef7628993d1ec6","bf030b052de4eaea021f66fc596ca9e2caa6c709")}
LOCK_SHA="fedc747cf04faf3f7216c868c89162611403dc728ed3c149b4cf3f8965db8b6f"
ARM_MARKER="$"+"{arm}"
def pin(path):
 p=Path(path)
 with p.open("rb") as f: h=hashlib.file_digest(f,"sha256").hexdigest()
 return dict(bytes=p.stat().st_size,sha256=h)
def git(repo,*args):
 return subprocess.check_output(["git","-C",str(repo),*args],text=True,timeout=30).strip()
def signature(p):
 return tuple(p.get(k) for k in ("name","version","source","checksum"))
def environment(target):
 removed=sorted(n for n in os.environ if n.startswith(("CARGO_PROFILE_","CARGO_TARGET_")) or n in {
  "RUSTFLAGS","CARGO_ENCODED_RUSTFLAGS","RUSTC_WRAPPER","RUSTC_WORKSPACE_WRAPPER",
  "RUSTC","RUSTDOC","CARGO","RUSTUP_TOOLCHAIN","CARGO_BUILD_TARGET","CARGO_BUILD_RUSTFLAGS"})
 values={"CARGO_BUILD_JOBS":"2","CARGO_INCREMENTAL":"0","CARGO_TARGET_DIR":str(target),"CARGO_TERM_COLOR":"never","RUST_BACKTRACE":"1"}
 for p in ("DEV","TEST"):
  values.update({"CARGO_PROFILE_"+p+"_"+k:v for k,v in {
   "OPT_LEVEL":"0","DEBUG":"0","CODEGEN_UNITS":"256","LTO":"off","DEBUG_ASSERTIONS":"true","OVERFLOW_CHECKS":"true"}.items()})
 command=["env"]
 for n in removed: command+=["-u",n]
 return command+[k+"="+v for k,v in sorted(values.items())],dict(removed_names=removed,set=values)

def main():
 parser=argparse.ArgumentParser()
 for name in ("common","candidate","target","output"): parser.add_argument("--"+name,required=True,type=Path)
 args=parser.parse_args()
 roots={a:getattr(args,a).resolve() for a in SOURCES}
 out,target=args.output.resolve(),args.target.resolve()
 public=out.with_name(out.name+"-public")
 require(not out.exists() and not target.exists() and not public.exists(),"new owned directories required")
 require(all(out!=p and not out.is_relative_to(p) and not p.is_relative_to(out) for p in roots.values()),"output overlaps source")
 out.mkdir(parents=True); target.mkdir(parents=True)
 record=dict(schema="pr158-lua-registry-explicit-lib-gates-r1",complete=False,source_pair=SOURCES,stages=[],tests=[],
  failure=None,performance_accepted=False,unit_graph_is_not_normal_service=True,shared_registry_pins_preserved=False)
 deadline=time.monotonic()+70*60
 def checkpoint(): save(out/"execution.json",record)
 def interrupted(number,_): raise InterruptedError("gate interrupted by "+str(number))
 signal.signal(signal.SIGINT,interrupted); signal.signal(signal.SIGTERM,interrupted)
 checkpoint()
 def run(name,command,cwd,format_check=False):
  stage=out/"stages"/name; stage.mkdir(parents=True)
  local={}; failure=None
  def progress(): save(stage/"execution.json",local)
  try: run_owned(command,cwd,stage,progress,local,min(deadline,time.monotonic()+1200))
  except BaseException as error: failure=error
  row=dict(name=name,**local.get("runner",{})); record["stages"].append(row); checkpoint()
  if failure is not None and not (format_check and row.get("quiescent") and row.get("waited")
   and row.get("exit_code")==1 and not row.get("timed_out") and row.get("interruption") is None): raise failure
  return stage,row
 try:
  contract=json.loads((HERE/"contract.json").read_text())
  packet=json.loads((HERE/"source-packet.json").read_text())
  proof=json.loads((HERE/"author-static-proof.json").read_text())
  for arm,repo in roots.items():
   require((git(repo,"rev-parse","HEAD"),git(repo,"rev-parse","HEAD^{tree}"))==SOURCES[arm],"source identity differs")
   require(git(repo,"status","--porcelain")=="","source not initially clean")
   require(pin(repo/"Cargo.lock")["sha256"]==LOCK_SHA,"root lock changed")
   run(arm+"-manifest",["python3","tools/source_manifest.py","check"],repo)
   manifest=json.loads((repo/"docs/convergence/source-manifest.json").read_text())
   for name,row in packet["common" if arm=="common" else "candidate"]["replacements"].items():
    require(pin(repo/name)=={k:row[k] for k in ("bytes","sha256")}==manifest["files"][name],"source pin differs")
   for directory in ("nazo-lua-vm","nazo-lua-runtime"):
    require(not (repo/"crates"/directory/"Cargo.lock").exists(),"unexpected standalone gate lock")
  stage,_=run("rust-version",["rustc","+1.100.0","-Vv"],roots["common"])
  require("release: 1.100.0\n" in (stage/"runner.stdout.log").read_text(),"wrong Rust version")
  formats=[]
  for arm,repo in roots.items():
   paths=[repo/"crates/nazo-lua-vm/src/state/c_function_registry_tests.rs",repo/"crates/nazo-lua-runtime/src/c_function_registry_tests.rs"]
   function=out/(arm+"-registration-format.rs")
   function.write_text("impl LuaState {\n"+proof["old_function" if arm=="common" else "new_function"]+"}\n")
   for i,path in enumerate(paths+[function]):
    _,row=run(arm+"-format-"+str(i),["rustfmt","+1.100.0","--check","--edition","2021",str(path)],repo,True)
    formats.append(dict(arm=arm,path=str(path),passed=row["exit_code"]==0))
  record["format"]=formats
  record["format_scope"]="New test modules and exact changed function; unrelated existing excluded-package formatting is not rewritten."
  configs={}
  for arm,repo in roots.items():
   configs[arm]={}
   for kind,template in contract["config_templates"].items():
    path=out/(arm+"-"+kind+".toml"); lines=["[patch.crates-io]"]
    for name,value in template["tables"]["patch.crates-io"].items():
     local=Path(value["path"].replace(ARM_MARKER,str(repo)))
     require(local.is_dir() and local.is_relative_to(repo),"patch is not within the exact source")
     lines.append(name+" = { path = "+json.dumps(str(local))+" }")
    path.write_text("\n".join(lines)+"\n"); configs[arm][kind]=path
  packages=tomllib.loads((roots["common"]/"Cargo.lock").read_text())["package"]
  registry={signature(p) for p in packages if p.get("source","").startswith("registry+")}
  names={p[0] for p in registry}; graphs={}; locks={}; environments={}
  for arm,repo in roots.items():
   env,declared=environment(target/arm); environments[arm]=declared
   for kind,directory in (("vm","nazo-lua-vm"),("runtime","nazo-lua-runtime")):
    lock=repo/"crates"/directory/"Cargo.lock"; manifest=lock.with_name("Cargo.toml")
    lock.write_bytes((repo/"Cargo.lock").read_bytes() if arm=="common" else locks[kind])
    flags=["--no-default-features"]+(["--features","coroutine,debug"] if kind=="runtime" else [])+(["--locked"] if arm=="candidate" else [])
    base=env+["cargo","+1.100.0","metadata","--manifest-path",str(manifest),"--config",str(configs[arm][kind]),"--format-version","1"]
    stage,_=run(arm+"-"+kind+"-metadata",base+flags,repo)
    data=json.loads((stage/"runner.stdout.log").read_text())
    require(Path(data["workspace_root"])==manifest.parent,"standalone workspace differs")
    require(Path(data["target_directory"])==target/arm,"metadata target directory differs")
    selected=[p for p in data["packages"] if p["id"]==data["resolve"]["root"]]
    require(len(selected)==1 and Path(selected[0]["manifest_path"])==manifest,"metadata root differs")
    expected=dict(contract["config_templates"][kind]["tables"]["patch.crates-io"])
    expected["lua-vm" if kind=="vm" else "omnilua"]={"path":str(manifest.parent)}
    for name,spec in expected.items():
     found=[p for p in data["packages"] if p["name"]==name]; path=Path(spec["path"].replace(ARM_MARKER,str(repo)))
     require(len(found)==1 and found[0]["version"]=="0.7.6" and found[0]["source"] is None
      and Path(found[0]["manifest_path"])==path/"Cargo.toml"
      and any(Path(t["src_path"])==path/"src/lib.rs" and "lib" in t["kind"] for t in found[0]["targets"]),"wrong local dependency "+name)
    extras=[]
    for p in tomllib.loads(lock.read_text())["package"]:
     if not p.get("source","").startswith("registry+"): continue
     if p["name"] in names: require(signature(p) in registry,"shared registry lock pin changed: "+p["name"])
     else: extras.append(p)
    save(stage/"additional-registry-packages.json",extras)
    def normalize(data):
     return json.loads(json.dumps(data).replace(str(repo),"$"+"{ARM}").replace(str(target/arm),"$"+"{TARGET}"))
    norm=normalize(data); graphs[arm+"-"+kind]=norm; save(stage/"normalized-metadata.json",norm)
    if arm=="common": locks[kind]=lock.read_bytes(); (out/(kind+"-gate.Cargo.lock")).write_bytes(locks[kind])
    else:
     require(lock.read_bytes()==locks[kind],"candidate lock changed")
     require(norm==graphs["common-"+kind],"same-feature normalized graph differs")
    if kind=="runtime":
     stage,_=run(arm+"-runtime-public-metadata",base+["--locked"],repo)
     full=json.loads((stage/"runner.stdout.log").read_text()); norm=normalize(full)
     require(Path(full["workspace_root"])==manifest.parent and Path(full["target_directory"])==target/arm,"public graph roots differ")
     graphs[arm+"-runtime-public"]=norm; save(stage/"normalized-metadata.json",norm)
     if arm=="candidate": require(norm==graphs["common-runtime-public"],"public-default graph differs")
    require(lock.read_bytes()==locks[kind],"frozen gate lock changed")
  record["environment"]=environments
  record["gate_locks"]={k:pin(out/(k+"-gate.Cargo.lock")) for k in locks}
  record["shared_registry_pins_preserved"]=True
  compiled={}
  for arm,repo in roots.items():
   env,_=environment(target/arm)
   for case in contract["executions"]:
    kind="vm" if case["name"].startswith("vm-") else "runtime"; manifest=repo/case["manifest"]
    flags=[] if case["name"]=="runtime-public-default" else ["--no-default-features"]
    if case["name"]=="runtime-server-features": flags+=["--features","coroutine,debug"]
    key=(arm,kind,tuple(case["features"]))
    if key not in compiled:
     command=env+["cargo","+1.100.0","test","--manifest-path",str(manifest),"--config",str(configs[arm][kind]),
      "--locked","--lib","--no-run","--message-format=json-render-diagnostics"]+flags
     stage,_=run(arm+"-"+case["name"]+"-compile",command,repo)
     messages,annotations=parse_cargo_output((stage/"runner.stdout.log").read_text())
     require([m.get("success") for m in messages if m["reason"]=="build-finished"]==[True],"successful compiler finish missing")
     found=[m for m in messages if m["reason"]=="compiler-artifact" and m.get("executable")
      and Path(m["target"]["src_path"])==manifest.parent/"src/lib.rs"
      and m["target"]["kind"]==["lib"] and m["profile"]["test"] is True]
     require(len(found)==1,"explicit libtest producer missing or ambiguous")
     row=found[0]; require(sorted(row["features"])==sorted(case["features"]),"unit features differ")
     executable=Path(row["executable"]); require(executable.is_file() and executable.is_relative_to(target/arm),"unit ELF outside target")
     unit=dict(artifact=row,identity=pin(executable),annotations=annotations,scope="unit target; not normal service")
     save(stage/"unit-producer.json",unit); compiled[key]=(executable,unit)
    executable,unit=compiled[key]; name=case["argv"][case["argv"].index("--")-1]
    require(pin(executable)==unit["identity"],"unit ELF changed before test")
    stage,_=run(arm+"-"+case["name"]+"-test",[str(executable),name,"--exact","--test-threads=1","--show-output"],repo)
    text=(stage/"runner.stdout.log").read_text()
    require("test "+name+" ... ok" in text,"exact named test did not pass")
    require(re.findall(r"test result: ok\. (\d+) passed; (\d+) failed; (\d+) ignored;",text)==[("1","0","0")],"zero/multiple/ignored test is not a pass")
    require(pin(executable)==unit["identity"],"unit ELF changed after test")
    record["tests"].append(dict(arm=arm,name=name,configuration=case["name"],passed=1,log=pin(stage/"runner.stdout.log"),producer=unit))
    checkpoint()
   for kind,directory in (("vm","nazo-lua-vm"),("runtime","nazo-lua-runtime")):
    require((repo/"crates"/directory/"Cargo.lock").read_bytes()==locks[kind],"test changed locked graph")
   require(pin(repo/"Cargo.lock")["sha256"]==LOCK_SHA and git(repo,"diff","--exit-code")=="","tracked source changed")
  require(len(record["tests"])==8,"incomplete actual test roster")
  require(all(row["passed"] for row in formats),"formatting needs a separately frozen correction")
  record["complete"]=True
 except BaseException as error:
  record["failure"]=dict(type=type(error).__name__,message=str(error)); raise
 finally:
  record["all_owned_stages_quiescent"]=all(row.get("quiescent") for row in record["stages"]); checkpoint()
  public.mkdir()
  if record["all_owned_stages_quiescent"]:
   for path in sorted(out.rglob("*")):
    if path.is_file():
     dest=public/path.relative_to(out); dest.parent.mkdir(parents=True,exist_ok=True); shutil.copy2(path,dest)
   save(public/"inventory.json",dict(raw_quiescent=True,files={
    p.relative_to(public).as_posix():pin(p) for p in sorted(public.rglob("*")) if p.is_file()}))
  else: shutil.copy2(out/"execution.json",public/"execution.json")
  print("REGISTRY_GATE_RESULT "+json.dumps({k:record[k] for k in
   ("complete","source_pair","failure","all_owned_stages_quiescent","shared_registry_pins_preserved","performance_accepted")}
   |{"actual_test_executions":len(record["tests"])},sort_keys=True),flush=True)
if __name__=="__main__": main()
