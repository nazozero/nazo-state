#!/usr/bin/env python3
"""Offline source/ELF/process/raw audit of the fixed all-thread private TS facet.
No installation, Rust compilation, product process or timed work is performed.
Original artifacts are read once by content; producer summaries are comparison
receipts only. Product resource/performance acceptance is never inferred.
"""
import argparse
import ast
import copy
from datetime import datetime,timezone
import hashlib
import importlib.util
import json
import os
from pathlib import Path,PurePosixPath
import posixpath
import re
import tempfile
import zipfile

sys_dont_write_bytecode=True
import sys
sys.dont_write_bytecode=True
HERE=Path(__file__).resolve().parent
STUDY="4f24e8b374f755b6d4341e77c2912520c3436947"
PREPARED="7333c1cecee4058b1a877498bd643eab20797a52"
BASE="7b434a55b2d6718453ed5857234efed7c9eda8cb"
CANDIDATE="0a457b40439fd92f8b18e8275fc6d7bb06031ebc"
PROFILES={"timeseries-only":"timeseries","full-service":"lua,json,search,replication,cluster,sentinel,vector,timeseries,probabilistic"}
ORDERS=(("parent","candidate"),("candidate","parent"),("parent","candidate"),("candidate","parent"))
PREFIX="research/pr158-session-g/ts-bind-allocation-study-20261211/"
SOURCE="crates/nazo-state-server/src/timeseries_cluster.rs"
COMMON="crates/nazo-state-server/src/timeseries_cluster/bind_tests.rs"
WITNESS="research/pr158-session-g/ts-bind-20261211/parent_alias_counterexample.rs"
TARGET="crates/nazo-state-server/src/timeseries_cluster/parent_alias_counterexample.rs"
METER="crates/nazo-state-server/src/timeseries_cluster/first_use_meter.rs"
FIXTURE="crates/nazo-state-server/src/timeseries_cluster/full_first_use_fixture.rs"
MANIFEST="docs/convergence/source-manifest.json"
COMMON_SUFFIX=b"\n#[cfg(test)]\nmod bind_tests;\n#[cfg(test)]\nmod parent_alias_counterexample;\n"
MAIN_TEST="timeseries_cluster::bind_tests::full_first_use_all_thread_allocation_lifecycle"
LEDGER_TESTS=tuple("timeseries_cluster::first_use_meter::tests::"+x for x in (
 "raw_trace_includes_failed_requests_zeroing_and_snapshot_boundaries",
 "raw_trace_capacity_exhaustion_is_a_visible_failed_prefix",
 "a_preexisting_free_does_not_hide_a_new_live_object",
 "resize_preserves_origin_and_failed_resize_preserves_the_old_object",
 "freeing_on_another_observer_scope_keeps_birth_classification",
 "capacity_and_unknown_pointer_failures_are_visible_and_tombstones_reusable"))
RUNTIME={"study.py":"8710a7453db1b3bac2b9a2a74392be26e321399c1534a0fd36b99df1bd7741fc", "preflight.py":"e5367124eb6f5ccd99a7bde127f1b733f5b18a5d59d775d21af6eaedd46ccd9a", "install_overlay.py":"894b2f0a1b9f953cdfe12e50e070b6efe7ab8031c6c4e97321147cb71277a577", "verify_trace_v2.py":"52e4bde0eaf39df2e1460fb9282760558f3be316f4dd8354a9534579c9226583", "first_use_meter_v2.rs":"b7582318ea6d1456d8a4727b00ff54e0bffc58d0aef5037c93c13219c4608cc9", "full_first_use_fixture_v2.rs":"e8dda4d08ead17d34e47025c6f65aabf14ee9fd93770dbde0e43ec93b2725053", "instrumented_bind_tests.rs":"f41bd66ad72213bee9459b4ab35096055ca565b085b64f759fce3b5c19178121"}
WRAPPER="research/pr158-session-g/ts-bind-study-20261211/rustc_receipt.py"
WRAPPER_SHA="4f5599753e0b63fd8d35a176170fe764392a387ca87867057e7369abc23fa610"
HELPERS={"outer-native-objects.py":"3a818cdfabb3a9f20a8cc104f6406e03434b1079997a5666535cddefbd6ea69d", "outer_compiler.py":"e5d2408b8b3050c053c86290988b85b40862073c8869e15910ac25db74f81825", "outer-raw-replay.py":"1e9dc673640c295822fbf0c6d5b6bf0239339caee77ab194323d67167b732aa1"}
CHECKS=0

def check(value,message):
    global CHECKS
    CHECKS+=1
    if not value:raise AssertionError(message)

def sha(raw):return hashlib.sha256(raw).hexdigest()
def record(raw):return {"bytes":len(raw),"sha256":sha(raw)}
def digest(path):
    with Path(path).open("rb") as f:return {"bytes":Path(path).stat().st_size,"sha256":hashlib.file_digest(f,"sha256").hexdigest()}
def load(name,path,expected):
    check(sha(path.read_bytes())==expected,"frozen independent helper: "+name)
    spec=importlib.util.spec_from_file_location(name,path);value=importlib.util.module_from_spec(spec);spec.loader.exec_module(value)
    value.check=check
    return value

def date(value):
    d=datetime.fromisoformat(value.replace("Z","+00:00"));check(d.utcoffset() is not None,"command UTC-aware timestamp");return d

def safe(name):
    p=PurePosixPath(name)
    return bool(name) and not p.is_absolute() and ".." not in p.parts and "\\" not in name and str(p)==name

def norm(root,item):return posixpath.normpath(posixpath.join(root,item))

class Evidence:
    def __init__(self,metadata):
        self.metadata=metadata
        check(digest(metadata["path"])=={k:metadata[k] for k in ("bytes","sha256")},"original ZIP full size/SHA256")
        self.proofs={};self.cache={};self.prefix=None
        with zipfile.ZipFile(metadata["path"]) as z:
            names=z.namelist();check(len(names)==len(set(names)),"no duplicate original ZIP member names")
            files=[n for n in names if not n.endswith("/")]
            for n in files:check(safe(n),"ordinary relative ZIP path")
            for n in files:
                i=z.getinfo(n);check((i.external_attr>>16)&0o170000 not in (0o120000,0o060000),"no ZIP symlink/device body")
                # Stream to EOF once: zipfile checks the original CRC. ELF body
                # hashes/magic are cached; actual ELF data is never reread.
                h=hashlib.sha256();count=0;first=b"";parts=[]
                is_elf="/elf/" in "/"+n and re.fullmatch("[0-9a-f]{64}",PurePosixPath(n).name)
                with z.open(n) as f:
                    while True:
                        block=f.read(1024*1024)
                        if not block:break
                        if not first:first=block[:4]
                        h.update(block);count+=len(block)
                        if not is_elf:parts.append(block)
                check(count==i.file_size,"complete original member byte count")
                self.proofs[n]={"bytes":count,"sha256":h.hexdigest(),"magic":first.hex(),"crc32":i.CRC}
                if not is_elf:self.cache[n]=b"".join(parts)
        states=[n for n in self.proofs if n=="state.json" or n.endswith("/state.json")]
        check(len(states)<=1,"at most one original profile state")
        self.prefix=states[0][:-len("state.json")] if states else None
        self.names={n[len(self.prefix):] for n in self.proofs if self.prefix is not None and n.startswith(self.prefix)}
        self.inventory_complete=False
        if "inventory.json" in self.names:
            inventory=self.json("inventory.json")
            check(type(inventory) is list,"original output inventory list")
            listed={r["path"]:r for r in inventory}
            check(len(listed)==len(inventory) and set(listed)==self.names-{"inventory.json"},"exact inventory covers all output members")
            for n,row in listed.items():check({k:row[k] for k in ("bytes","sha256")}==self.body(n),"original inventory SHA/size: "+n)
            self.inventory_complete=True
        self.commands={}
        folders=sorted({n.rsplit("/",1)[0] for n in self.names if n.endswith(("/command.json","/completion.json"))})
        for folder in folders:self.commands[folder]=self.command(folder)
    def body(self,name):return {k:self.proofs[self.prefix+name][k] for k in ("bytes","sha256")}
    def read(self,name):return self.cache[self.prefix+name]
    def json(self,name):return json.loads(self.read(name))
    def text(self,name):return self.read(name).decode(errors="replace")
    def command(self,folder):
        a,b=folder+"/command.json",folder+"/completion.json"
        start=self.json(a) if a in self.names else None;end=self.json(b) if b in self.names else None
        check(start is not None or end is not None,"original command exists")
        row=dict(end or start);status="complete"
        if start is None:status="completion_without_start"
        elif end is None:status="start_without_completion"
        else:
            check(all(end.get(k)==v for k,v in start.items()),"command launch/completion identity")
            check(date(end["started_at"])<=date(end["ended_at"]),"ordered original process timestamps")
            check(type(end["wall_seconds"]) in (int,float) and end["wall_seconds"]>=0 and type(end["timeout_seconds"]) is int and end["timeout_seconds"]>0,"bounded original wall/timeout values")
        row.update(evidence_status=status,successful=status=="complete" and row.get("exit_code")==0 and row.get("timed_out",False) is False)
        row["logs"]={key:self.body(folder+"/"+key) for key in ("stdout.log","stderr.log") if folder+"/"+key in self.names}
        if row["successful"]:check(len(row["logs"])==2,"successful original command has both raw logs")
        return row
    def require_command(self,folder,argv=None,cwd=None):
        check(folder in self.commands,"required process roster member: "+folder)
        r=self.commands[folder]
        if argv is not None:check(r["argv"]==argv,"exact process argv: "+folder)
        if cwd is not None:check(r["cwd"]==cwd,"exact process cwd: "+folder)
        return r


def expected_overlay(objects,study,arm,original):
    candidate=objects.blob(CANDIDATE,COMMON)
    check(sha(candidate)=="50c430ede1f4f770b63aa96819c99c77fe19a7bf59b967e29f5502f7084ff380","frozen original common fixture")
    receiver="Mutex<mpsc::Receiver<Task>>" if arm=="parent" else "(Mutex<mpsc::Receiver<Task>>, Binding)"
    suffix=("\n#[cfg(test)]\nmod first_use_meter;\n#[cfg(all(test, target_os = \"linux\"))]\nfn session_g_actual_receiver_layout() -> (usize, usize) {\n"+f"    (std::mem::size_of::<{receiver}>(), std::mem::align_of::<{receiver}>())\n"+"}\n").encode()
    commit=BASE if arm=="parent" else CANDIDATE
    module=objects.blob(commit,SOURCE)+(COMMON_SUFFIX if arm=="parent" else b"")+suffix
    changes={SOURCE:record(module),COMMON:record(objects.blob(study,PREFIX+"instrumented_bind_tests.rs")),METER:record(objects.blob(study,PREFIX+"first_use_meter_v2.rs")),FIXTURE:record(objects.blob(study,PREFIX+"full_first_use_fixture_v2.rs"))}
    if arm=="parent":changes[TARGET]=record(objects.blob(CANDIDATE,WITNESS))
    return dict(original)|changes,changes,suffix,receiver


def state_source(value,expected,commit,objects,changed=None):
    check(value["sha"]==commit and value["includes_ignored_untracked_files"] is True,"exact complete source state including ignored entries")
    rows={r["path"]:{k:r[k] for k in ("bytes","sha256")} for r in value["files"]}
    check(len(rows)==len(value["files"]) and rows==expected,"complete observed source matches independently derived Git plus declared overlay")
    status=[]
    for path in changed or {}:status.append((" M " if path in objects.tree(commit) else "?? ")+path)
    expected_status="\n".join(sorted(status,key=lambda s:s[3:])).strip()
    check(value["status"]==expected_status,"exact source porcelain after whole-output strip")
    return {"files":len(rows),"sha":commit,"declared_overlay_paths":sorted(changed or {})}


def overlay_receipt(a,objects,study,arm,source,fixtures,original,changes,suffix,receiver):
    r=a.json(arm+"/test-overlay.json");commit=BASE if arm=="parent" else CANDIDATE
    check(r["schema"]=="session-g.ts-bind.private-error-task-overlay.v1" and r["arm"]==arm and r["baseline"]==BASE and r["candidate"]==CANDIDATE,"exact new overlay identity")
    check(r["source_original_head"]==commit and r["source_original_tree"]==objects.git("rev-parse",commit+"^{tree}").decode().strip(),"original overlay source tree")
    check(r["source_path"]==source and r["source_is_clean_after_overlay"] is False and r["original_production_module_prefix_unchanged"] is True,"honest dirty overlay and original production prefix")
    check(r["original_production_module"]==record(objects.blob(commit,SOURCE)) and r["original_manifest_unchanged"]==record(objects.blob(commit,MANIFEST)),"original full module prefix and unchanged manifest body")
    check(r["common_original"]==record(objects.blob(CANDIDATE,COMMON)) and r["instrumented_common"]==changes[COMMON],"original and instrumented common fixture identities")
    check(r["appended_private_test_declarations"]==record(suffix) and r["actual_receiver_type_measured"]==receiver,"independently constructed private type-layout suffix")
    check(r["overlay_files"]==changes and r["compiled"] is False and r["executed"] is False,"only independently derived four/five overlay paths")
    check(r["instrument_files"]=={name:record(objects.blob(study,PREFIX+name)) for name in ("first_use_meter_v2.rs","full_first_use_fixture_v2.rs","instrumented_bind_tests.rs")},"exact frozen copied instrument bodies")
    if arm=="parent":
        r=a.json(arm+"/test-overlay.common-parent.json")
        check(r["schema"]=="session-g.ts-bind.parent-test-overlay.v1" and r["parent_commit"]==BASE and r["candidate_commit"]==CANDIDATE,"original parent common-overlay identity")
        check(r["parent_original_tree"]==objects.git("rev-parse",BASE+"^{tree}").decode().strip() and r["candidate_tree"]==objects.git("rev-parse",CANDIDATE+"^{tree}").decode().strip(),"exact common parent/fixture trees")
        check(r["parent_repository"]==source and r["candidate_fixture_repository"]==fixtures,"original separate parent/fixture worktrees")
        check(r["source_clean_after_overlay"] is False and r["production_prefix_byte_identical"] is True and r["compiled_or_executed"] is False,"original common overlay explicit dirty-only scope")
        check(r["production_prefix"]==record(objects.blob(BASE,SOURCE)) and r["appended_test_module_declarations"]==record(COMMON_SUFFIX),"original common-only module suffix")
        check(r["overlay_paths"]==sorted((SOURCE,COMMON,TARGET)),"exact parent common overlay paths")
        check(r["fixtures"]==[{"source":s,"target":t,**record(objects.blob(CANDIDATE,s))} for s,t in ((COMMON,COMMON),(WITNESS,TARGET))],"exact parent common/witness copies")


def parse_messages(a,arm):
    stdout=a.text(arm+"/build/stdout.log") if arm+"/build/stdout.log" in a.names else ""
    stderr=a.text(arm+"/build/stderr.log") if arm+"/build/stderr.log" in a.names else ""
    messages=[]
    for line in stdout.splitlines():
        if line.startswith("{"):
            try:messages.append(json.loads(line))
            except json.JSONDecodeError:check(False,"well-formed original Cargo JSON line")
    clean=re.sub(r"\x1b\[[0-?]*[ -/]*[@-~]","",stderr)
    diagnostics={"rust_error_codes":sorted(set(re.findall(r"error\[(E\d+)\]",clean))),"rendered_locations":sorted(set(re.findall(r"--> ([^\n]+)",clean))),"stderr":a.body(arm+"/build/stderr.log") if arm+"/build/stderr.log" in a.names else None,"compiler_message_errors":sum(v.get("reason")=="compiler-message" and v.get("message",{}).get("level")=="error" for v in messages),"empty_JSON_errors_never_imply_success":True}
    return messages,diagnostics


def check_compilation(a,arm,state,source,target,compiler_helper):
    cmd=a.require_command(arm+"/build",["cargo","+1.100.0","test","--release","--locked","-p","nazo-state-server","--lib","--no-default-features","--features",PROFILES[state["profile"]],"--no-run","--message-format=json-render-diagnostics","-j","2"],source)
    check(cmd["timeout_seconds"]==3600 and cmd["environment"]["CARGO_TARGET_DIR"]==target,"frozen build budget and absolute target path")
    wrapper=posixpath.join(posixpath.dirname(source),"rustc-receipt")
    check(cmd["environment"]["RUSTC_WORKSPACE_WRAPPER"]==wrapper,"actual unchanged wrapper path")
    check(not any(k.startswith("CARGO_PROFILE_") or k in ("RUSTFLAGS","CARGO_ENCODED_RUSTFLAGS","RUSTC_WRAPPER") for k in cmd["environment"]),"no override in actual build receipt")
    messages,diagnostics=parse_messages(a,arm)
    artifacts=[v for v in messages if v.get("reason")=="compiler-artifact" and v.get("target",{}).get("name")=="nazo_state_server" and v.get("executable") and v.get("profile",{}).get("test")]
    check(len(artifacts)<=1,"at most one fresh Cargo service test artifact")
    candidates=[]
    for name in sorted(n for n in a.names if n.startswith(arm+"/rustc-argv/") and n.endswith(".json")):
        row=a.json(name);argv=row["argv"]
        if "--crate-name" in argv and argv[argv.index("--crate-name")+1]=="nazo_state_server" and "--test" in argv:candidates.append((name,row))
    check(len(candidates)<=1,"one actual service test rustc invocation at most")
    parsed=None
    if candidates:
        name,r=candidates[0]
        parsed=compiler_helper.compiler_argv(r,state,PROFILES[state["profile"]],source,target,artifacts[0]["target"]["src_path"] if artifacts else None)
        check(r["cwd"]==source,"actual wrapper cwd is the common source root")
        check(r["environment"]["RUSTC_WORKSPACE_WRAPPER"]==wrapper,"actual rustc invocation uses frozen wrapper")
    if arm+"/elf.json" not in a.names:
        return {"command_success":cmd["successful"],"elf":None,"compiler":parsed,"diagnostics":diagnostics}
    elf=a.json(arm+"/elf.json")
    check(cmd["successful"] and len(artifacts)==len(candidates)==1,"actual ELF requires successful actual build and compiler")
    artifact=artifacts[0];name,r=candidates[0];argv=r["argv"]
    check(artifact==elf["cargo_artifact"] and artifact.get("fresh") is False,"original fresh Cargo artifact exactly retained")
    check(set(artifact["features"])==set(PROFILES[state["profile"]].split(",")),"complete service feature cfg union")
    check(artifact["profile"]["opt_level"]=="3" and artifact["profile"]["debuginfo"]==1 and artifact["profile"]["debug_assertions"] is False,"actual default-release Cargo service profile")
    check(artifact["manifest_path"]==source+"/crates/nazo-state-server/Cargo.toml","actual original service manifest path")
    outdirs=[argv[i+1] for i,v in enumerate(argv[:-1]) if v=="--out-dir"]+[v[len("--out-dir="):] for v in argv if v.startswith("--out-dir=")]
    check(len(outdirs)==1 and PurePosixPath(outdirs[0]).is_absolute() and outdirs[0]==norm("/",outdirs[0]) and PurePosixPath(outdirs[0]).is_relative_to(PurePosixPath(target)/"release"),"actual rustc release output stays under original target")
    check(not any(x=="-o" or x.startswith("-o=") for x in argv),"no undeclared direct output override")
    extra=parsed["effective"].get("extra-filename","");check(re.fullmatch(r"-[0-9a-f]+",extra),"actual Cargo test extra-filename")
    executable=outdirs[0]+"/nazo_state_server"+extra
    check(artifact["executable"]==executable and executable in artifact["filenames"],"actual Cargo/rustc executable output identity")
    body=elf["retained_body"];check(body=="elf/"+elf["sha256"],"content-addressed retained actual ELF")
    check(body in a.names and a.proofs[a.prefix+body]["magic"]=="7f454c46" and a.body(body)=={k:elf[k] for k in ("bytes","sha256")},"actual complete ELF body magic/size/hash")
    check(elf["compiler"]["receipt"]==PurePosixPath(name).name and elf["compiler"]["receipt_sha256"]==a.body(name)["sha256"],"original exact wrapper receipt linked by content")
    check(elf["compiler"]["actual_codegen_options"]==parsed["codegen_options"] and elf["compiler"]["actual_cfg"]==parsed["cfg"] and elf["compiler"]["executable"]==executable,"recorded compiler fields independently recomputed")
    binding={"rustc_cwd":source,"rustc_source_argument":parsed["source_argument"],"cargo_source":artifact["target"]["src_path"],"cargo_manifest":artifact["manifest_path"],"target_root":target,"rustc_out_dir":outdirs[0],"cargo_and_rustc_executable":executable,"source_and_output_bound":True}
    check(elf["source_binding"]==binding,"original binding receipt agrees with independent source/output proof")
    listing=a.require_command(arm+"/list-tests",[executable,"--list","--format","terse"],source)
    check(listing["successful"],"actual built ELF test inventory command succeeded")
    lines=a.text(arm+"/list-tests/stdout.log").splitlines()
    for test in (*LEDGER_TESTS,MAIN_TEST):check(test+": test" in lines,"actual inventory has frozen exact test: "+test)
    return {"command_success":True,"elf":{k:elf[k] for k in ("bytes","sha256","retained_body")},"compiler":parsed|{"receipt":name,"receipt_sha256":a.body(name)["sha256"],"executable":executable},"diagnostics":diagnostics}


def exact_process(a,folder,test,runtime,elf):
    cmd=a.require_command(folder,[runtime+"/test-elf","--exact",test,"--nocapture","--test-threads=1","--color=never"],runtime)
    check(cmd["timeout_seconds"]==90,"exact frozen per-test timeout")
    text=a.text(folder+"/stdout.log") if folder+"/stdout.log" in a.names else ""
    success=cmd["successful"] and bool(re.search(r"(?m)^running 1 test$",text)) and len(re.findall(r"test result: ok\. 1 passed; 0 failed; 0 ignored;",text))==1
    receipt=None
    if folder+"/exact-test.json" in a.names:
        receipt=a.json(folder+"/exact-test.json")
        check(receipt["test"]==test and receipt["stdout"]=="stdout.log" and receipt["stderr"]=="stderr.log","exact fixture and original log receipts")
        check(receipt["elf_before_and_after"]=={k:elf[k] for k in ("bytes","sha256")},"test pre/post hash binds retained arm ELF body")
        success=success and receipt["elf_unchanged"] is True and receipt["error"] is None
        check(receipt["exact_one_test_passed"] is success,"test result independently bound to exit/logs/ELF")
    else:success=False
    return {"folder":folder,"test":test,"exact_one_test_passed":success,"exit_code":cmd.get("exit_code"),"timed_out":cmd.get("timed_out",False),"evidence_status":cmd["evidence_status"],"stdout_stderr":cmd["logs"],"original_receipt":receipt,"started_at":cmd.get("started_at"),"ended_at":cmd.get("ended_at")}


def raw_process(a,folder,source_repo,study,exact,raw_helper):
    records=[];parse_errors=[]
    for channel in ("stdout.log","stderr.log"):
        name=folder+"/"+channel
        if name not in a.names:continue
        for line_no,line in enumerate(a.text(name).splitlines(),1):
            for marker in ("TS_BIND_ALL_THREADS ","TS_BIND_ALL_THREADS_ABORT "):
                at=line.find(marker)
                if at>=0:
                    try:records.append((channel,line_no,json.loads(line[at+len(marker):])))
                    except (ValueError,TypeError) as e:parse_errors.append({"channel":channel,"line":line_no,"error":repr(e)})
    output={"original_trace_records":len(records),"parse_errors":parse_errors,"complete":False,"raw_replay":None,"raw_replay_error":None}
    record_value=records[0][2] if len(records)==1 and not parse_errors else None
    if record_value is not None:
        try:output["raw_replay"]=raw_helper.replay(record_value,check)
        except (AssertionError,KeyError,TypeError,ValueError) as e:output["raw_replay_error"]=repr(e)
    else:output["raw_replay_error"]="need exactly one intact original complete or abort trace across both channels"
    raw_folder=folder+"/raw-audit";cmd=a.commands.get(raw_folder)
    if cmd is not None:
        args=cmd["argv"]
        check(args[:2]==["python3",source_repo+"/"+PREFIX+"verify_trace_v2.py"] and len(args)==8 and args[2]==args[4]=="--log" and args[6]=="--output","original audit receives two unchanged logs")
        check(args[3].endswith("/"+folder+"/stdout.log") and args[5].endswith("/"+folder+"/stderr.log") and args[7].endswith("/"+folder+"/audit.json"),"original raw audit exact window input/output paths")
        check(posixpath.dirname(args[3])==posixpath.dirname(args[5])==posixpath.dirname(args[7]),"both channels and audit share exact output directory")
        check(cmd["cwd"]==source_repo and cmd["timeout_seconds"]==180,"original bounded audit uses exact study cwd")
        if exact.get("ended_at") is not None:check(date(exact["ended_at"])<=date(cmd["started_at"]),"raw-audit process begins after exact product process ends")
    audit=a.json(folder+"/audit.json") if folder+"/audit.json" in a.names else None
    if audit is not None:
        inputs=audit["input_logs"]
        check(audit["verifier_sha256"]==RUNTIME["verify_trace_v2.py"],"actual producer raw verifier bytes are frozen")
        expected_inputs=[{"path":cmd["argv"][i],**a.body(folder+"/"+channel)} for i,channel in ((3,"stdout.log"),(5,"stderr.log"))] if cmd else []
        check(inputs==expected_inputs,"producer raw audit bound both complete original log hashes")
        output["producer_audit"]={"audit_verified":audit.get("audit_verified"),"complete":audit.get("complete"),"original_log_receipts":inputs}
    audit_success=bool(cmd and cmd["successful"])
    raw_valid=bool(output["raw_replay"] and output["raw_replay"]["complete"])
    output["raw_audit_process_succeeded"]=audit_success
    output["complete"]=bool(exact["exact_one_test_passed"] and audit_success and raw_valid)
    if audit_success:
        check(audit is not None and audit.get("audit_verified") is True and audit.get("complete") is raw_valid,"producer process-success claim checked against independent raw replay")
    if audit is not None and audit.get("audit_verified") is True:check(output["raw_replay"] is not None,"producer accepted replay must satisfy independent event/ownership model")
    output["record_origin"]={"channel":records[0][0],"line":records[0][1]} if len(records)==1 else None
    return output,record_value


def pair_comparison(parent,candidate,pair,raw_helper):
    if parent is None or candidate is None:return {"pair":pair,"complete":False,"reason":"one or both original windows unresolved/invalid","resource_acceptance":False}
    phases=[]
    for a,b in zip(parent["phases"],candidate["phases"],strict=True):
        check(a["name"]==b["name"],"original pair phase alignment")
        delta={k:b["raw"][k]-a["raw"][k] for k in a["raw"]}
        phases.append({"name":a["name"],"parent":a["raw"],"candidate":b["raw"],"candidate_minus_parent":delta,"all_positive_counter_deltas":{k:v for k,v in delta.items() if v>0},"all_negative_counter_deltas":{k:v for k,v in delta.items() if v<0}})
    layout={k:{"parent":parent[k],"candidate":candidate[k],"candidate_minus_parent":candidate[k]-parent[k]} for k in raw_helper.LAYOUT}
    gates={"parent_model_matches_parent":parent["coordinator_size"]==parent["parent_coordinator_model_size"],"coordinator_size_does_not_grow":candidate["coordinator_size"]<=parent["coordinator_size"],"coordinator_alignment_unchanged":candidate["coordinator_alignment"]==parent["coordinator_alignment"],"waiters_size_unchanged":candidate["waiters_size"]==parent["waiters_size"],"waiters_alignment_unchanged":candidate["waiters_alignment"]==parent["waiters_alignment"]}
    return {"pair":pair,"complete":True,"phase_rows":phases,"layout":layout,"layout_checks":gates,"worker_tids":{"parent":parent["worker_tids"],"candidate":candidate["worker_tids"]},"source_bound_worker_exit_guard":parent["worker_tids_absent_after_stop"] and candidate["worker_tids_absent_after_stop"],"resource_acceptance":False}


def profile_audit(a,objects,study,meta,compiler_helper,raw_helper,result):
    profile=a.metadata["profile"]
    launches=[]
    for folder,cmd in a.commands.items():
        if "--exact" in cmd["argv"]:
            test=cmd["argv"][cmd["argv"].index("--exact")+1]
            kind="ledger" if re.fullmatch(r"(parent|candidate)/ledger-tests/[0-9]{2}",folder) else "trace" if re.fullmatch(r"pairs/[0-9]{2}/(parent|candidate)",folder) else "unexpected_exact"
            launches.append({"folder":folder,"test":test,"kind":kind,"has_launch_receipt":cmd["evidence_status"]!="completion_without_start","has_completion_receipt":cmd["evidence_status"]!="start_without_completion","original_successful_exit":cmd["successful"]})
    result["original_exact_process_records"]=launches
    result["original_launch_counts"]={kind:sum(x["kind"]==kind and x["has_launch_receipt"] for x in launches) for kind in ("ledger","trace","unexpected_exact")} if a.prefix is not None else None
    result["complete_private_facet"]=False
    result.update(profile=profile,artifact={k:a.metadata[k] for k in ("id","bytes","sha256","path")},inventory_complete=a.inventory_complete,original_command_count=len(a.commands),command_failures=[{"folder":f,**r} for f,r in a.commands.items() if not r["successful"]],source_checks={},builds={},ledger=[],trace=[],pairs=[],unknown=[],candidate_accepted=False,endpoint_or_performance_acceptance=False)
    if a.prefix is None:
        result["unknown"].append("original state/inventory missing; pre-run or interrupted prefix only")
        result.update(audit_verified=True,complete_collection=False,all_layout_invariants=None)
        return result
    state=a.json("state.json")
    check(state["schema"]=="session-g.ts-bind.private-error-task-allocation-study.v1" and state["profile"]==profile and state["baseline"]==BASE and state["candidate"]==CANDIDATE,"exact original study/profile/product identity")
    check(state["features"]==PROFILES[profile] and state["pair_orders"]==list(map(list,ORDERS)),"actual original feature/pair plan")
    check(state["candidate_accepted"] is False and state["endpoint_or_performance_acceptance"] is False,"no product/endpoint acceptance claim")
    declared_complete=state["state"]=="completed_private_allocation_evidence_only"
    result["original_declared_complete"]=declared_complete
    required_state={"study_sha","contract","toolchain","expected_rustc","logical_runner","physical_host_exclusivity_claimed","affinity","kernel","wrapper","scope","started_at","ended_at","complete_traces","layout_checks"}
    for key in sorted(required_state-set(state)):result["unknown"].append("missing original state field: "+key)
    required_files={"state.json","inventory.json","study-source.json","study-source-before.json","study-source-after.json","fixture-source.json","fixture-source-before.json","fixture-source-after.json","cpuinfo.txt","meminfo.before.txt","all-pair-phases.json"}
    required_commands={"fixture-checkout"}
    for arm in ("parent","candidate"):
        required_files.update(arm+"/"+name for name in ("original-source.json","test-overlay.json","source-before-build.json","source-after-build.json","source-after-tests.json","elf.json","relocation.json"))
        required_commands.update(arm+"/"+name for name in ("checkout","original-manifest-check","install-overlay","build","list-tests","move-source"))
        for i in range(6):
            folder=f"{arm}/ledger-tests/{i:02d}";required_commands.add(folder);required_files.add(folder+"/exact-test.json")
    required_files.add("parent/test-overlay.common-parent.json")
    for pair,order in enumerate(ORDERS):
        for arm in order:
            folder=f"pairs/{pair:02d}/{arm}";required_commands.update((folder,folder+"/raw-audit"));required_files.update((folder+"/exact-test.json",folder+"/audit.json"))
    for commit in (BASE,CANDIDATE):
        original="object-existing-"+commit[:8]+".json";fetch="fetch-"+commit[:8]
        if original in a.names:
            obj=a.json(original)
            check(obj["sha"]==commit and obj["tree"]==objects.git("rev-parse",commit+"^{tree}").decode().strip() and obj["exact_git_object_already_present"] is True,"actual existing frozen native object receipt")
        elif fetch in a.commands:
            required_commands.add(fetch);a.require_command(fetch,["git","fetch","--no-tags","origin",commit])
        else:result["unknown"].append("original native object presence/fetch receipt absent: "+commit)
    result["missing_required_files"]=sorted(required_files-a.names)
    result["missing_required_commands"]=sorted(required_commands-set(a.commands))
    result["unknown"].extend("missing required original file: "+name for name in result["missing_required_files"])
    result["unknown"].extend("missing required original command: "+name for name in result["missing_required_commands"])
    for folder in required_commands&set(a.commands):
        if not a.commands[folder]["successful"]:result["unknown"].append("required original command not successful: "+folder)
    if "physical_host_exclusivity_claimed" in state:check(state["physical_host_exclusivity_claimed"] is False,"original hosted runner does not claim physical exclusivity")
    if "scope" in state:check(state["scope"]==json.loads(objects.blob(study,PREFIX+"contract.json"))["scope"],"original study scope is the frozen private error-task contract")
    if "affinity" in state:check(type(state["affinity"]) is list and state["affinity"] and state["affinity"]==sorted(set(state["affinity"])) and all(type(x) is int and x>=0 for x in state["affinity"]),"original nonempty CPU affinity declaration")
    if "kernel" in state:check(type(state["kernel"]) is list and len(state["kernel"])==5 and state["kernel"][0]=="Linux" and state["kernel"][-1]=="x86_64","original actual platform declaration")
    if state["state"]=="failed" and "failure.log" not in a.names:result["unknown"].append("original failure traceback unavailable")
    result["original_state"]={k:state[k] for k in ("state","started_at","ended_at","error") if k in state}
    if "study_sha" in state:check(state["study_sha"]==study,"original study exact execution HEAD")
    else:result["unknown"].append("original state ended before study SHA recorded")
    if "logical_runner" in state:
        check(str(state["logical_runner"]["GITHUB_RUN_ID"])==str(meta["run_id"]) and str(state["logical_runner"]["GITHUB_RUN_ATTEMPT"])==str(meta["run_attempt"]),"original CI run/attempt identity")
        check(state["logical_runner"]["RUNNER_OS"]=="Linux" and state["logical_runner"]["RUNNER_ARCH"]=="X64","original required Linux x86_64 runner")
    if "toolchain" in state:
        check(re.search(r"(?m)^release: 1\.100\.0$",state["toolchain"]) and re.search(r"(?m)^host: x86_64-unknown-linux-gnu$",state["toolchain"]),"original actual compiler version and target")
        check(PurePosixPath(state["expected_rustc"]["path"]).is_absolute() and re.fullmatch("[0-9a-f]{64}",state["expected_rustc"]["sha256"]) and state["expected_rustc"]["bytes"]>0,"original actual rustc path/body receipt shape")
    if "wrapper" in state:check(state["wrapper"]==record(objects.blob(study,WRAPPER)),"actual copied wrapper matches frozen unchanged body")
    original_maps={}
    for label,commit,filename in (("study",study,"study-source.json"),("fixtures",CANDIDATE,"fixture-source.json"),("parent",BASE,"parent/original-source.json"),("candidate",CANDIDATE,"candidate/original-source.json")):
        if filename in a.names:
            original_maps[label]=objects.receipt(a.json(filename),commit)
            result["source_checks"][label]={"full_original_git_and_SHA256":True,"file_count":len(original_maps[label])}
        else:result["unknown"].append("not recorded: "+filename)
    if "study" in original_maps:
        extras=[name for name in a.proofs if not name.startswith(a.prefix)] if a.prefix else []
        preflight=[name for name in extras if PurePosixPath(name).name=="ts-bind-allocation-preflight-"+profile+".json"]
        if preflight:
            check(len(preflight)==len(extras)==1,"only original external preflight receipt accompanies profile output")
            pre=json.loads(a.cache[preflight[0]])
            check(pre["passed"] is True and pre["execution_enabled"] is True and all(x["passed"] is True for x in pre["checks"]) and pre["assertions"]==len(pre["checks"]),"all committed preflight checks succeeded before product execution")
            check(pre["controller"]==record(objects.blob(study,PREFIX+"study.py")) and pre["contract"]==record(objects.blob(study,PREFIX+"contract.json")),"original preflight uses the same exact controller and contract")
            check(pre["product_execution"] is False and pre["measurement_performed"] is False,"preflight is only a static/model gate")
            result["preflight"]={"original_member":preflight[0],"assertions":pre["assertions"],"sha256":a.proofs[preflight[0]]["sha256"]}
        else:result["unknown"].append("original external preflight receipt missing")
        for name in ("study-source-before.json","study-source-after.json"):
            if name in a.names:state_source(a.json(name),original_maps["study"],study,objects)
            else:result["unknown"].append("not recorded: "+name)
        if "contract" in state:check(state["contract"]==record(objects.blob(study,PREFIX+"contract.json")),"actual committed contract body")
    if "fixtures" in original_maps:
        for name in ("fixture-source-before.json","fixture-source-after.json"):
            if name in a.names:state_source(a.json(name),original_maps["fixtures"],CANDIDATE,objects)
            else:result["unknown"].append("not recorded: "+name)
    fixture_cmd=a.commands.get("fixture-checkout")
    if fixture_cmd:
        argv=fixture_cmd["argv"]
        check(len(argv)==6 and argv[:4]==["git","worktree","add","--detach"] and argv[-1]==CANDIDATE,"exact fixture native checkout")
        source_repo=fixture_cmd["cwd"];fixtures=argv[4]
        check(PurePosixPath(source_repo).is_absolute() and PurePosixPath(fixtures).is_absolute() and not PurePosixPath(fixtures).is_relative_to(PurePosixPath(source_repo)),"independent original fixture outside study checkout")
        work=posixpath.dirname(fixtures);source=work+"/source";target=work+"/target";runtime=work+"/runtime"
        for filename,wanted in (("study-source.json",source_repo),("fixture-source.json",fixtures),("parent/original-source.json",source),("candidate/original-source.json",source)):
            if filename in a.names:check(a.json(filename)["path"]==wanted,"original full Git receipt path bound to actual native worktree: "+filename)
        for original_commit in (BASE,CANDIDATE):
            fetch="fetch-"+original_commit[:8]
            if fetch in a.commands:check(a.commands[fetch]["cwd"]==source_repo,"original native source fetch cwd")
    else:
        check(not any(f.endswith("/build") or "/ledger-tests/" in f or f.startswith("pairs/") for f in a.commands),"no product/build without original fixture checkout")
        result.update(audit_verified=True,complete_collection=False,all_layout_invariants=None)
        return result
    for arm,commit in (("parent",BASE),("candidate",CANDIDATE)):
        if arm+"/checkout" in a.commands:
            c=a.require_command(arm+"/checkout",["git","worktree","add","--detach",source,commit],source_repo)
            if arm in original_maps:check(c["successful"],"original clean source has successful native checkout")
        if arm not in original_maps:continue
        original=original_maps[arm]
        if arm+"/original-manifest-check" in a.commands:
            c=a.require_command(arm+"/original-manifest-check",["python3","tools/source_manifest.py","check"],source)
            if arm+"/test-overlay.json" in a.names:check(c["successful"],"unchanged original source manifest gate passed before overlay")
        if arm+"/test-overlay.json" not in a.names:continue
        expected,changes,suffix,receiver=expected_overlay(objects,study,arm,original)
        overlay_receipt(a,objects,study,arm,source,fixtures,original,changes,suffix,receiver)
        install=a.require_command(arm+"/install-overlay",["python3",source_repo+"/"+PREFIX+"install_overlay.py","--source",source,"--candidate-fixtures",fixtures,"--arm",arm,"--receipt",a.commands[arm+"/install-overlay"]["argv"][-1]],source_repo)
        check(install["successful"] and install["argv"][-1].endswith("/"+arm+"/test-overlay.json"),"exact successful declared overlay installation")
        for name in ("source-before-build.json","source-after-build.json","source-after-tests.json"):
            path=arm+"/"+name
            if path in a.names:state_source(a.json(path),expected,commit,objects,changes)
            else:result["unknown"].append("not recorded: "+path)
        if arm+"/build" in a.commands:
            result["builds"][arm]=check_compilation(a,arm,state,source,target,compiler_helper)
        if arm+"/relocation.json" in a.names:
            r=a.json(arm+"/relocation.json")
            check({k:r[k] for k in ("source_before","source_after","target_before","target_after")}=={"source_before":source,"source_after":work+"/finished-source-"+arm,"target_before":target,"target_after":work+"/finished-target-"+arm},"explicit same source/target native relocation")
            c=a.require_command(arm+"/move-source",["git","worktree","move",source,work+"/finished-source-"+arm],source_repo)
            check(c["successful"],"recorded original source relocation succeeded")
    for arm in ("parent","candidate"):
        sequence=[arm+"/"+name for name in ("checkout","original-manifest-check","install-overlay","build","list-tests","move-source")]
        for prior,next_ in zip(sequence,sequence[1:]):
            if prior in a.commands and next_ in a.commands and a.commands[prior]["evidence_status"]=="complete":check(date(a.commands[prior]["ended_at"])<=date(a.commands[next_]["started_at"]),"original source/manifest/overlay/build/list/relocation order")
    if "parent/checkout" in a.commands and fixture_cmd["evidence_status"]=="complete":check(date(fixture_cmd["ended_at"])<=date(a.commands["parent/checkout"]["started_at"]),"fixture ready before original parent source")
    if "parent/move-source" in a.commands and "candidate/checkout" in a.commands:check(date(a.commands["parent/move-source"]["ended_at"])<=date(a.commands["candidate/checkout"]["started_at"]),"parent source relocated before reusing same absolute candidate path")
    aliases={arm:r["elf"] for arm,r in result["builds"].items() if r.get("elf")}
    actual_bodies={n for n in a.names if n.startswith("elf/")}
    check(actual_bodies=={v["retained_body"] for v in aliases.values()},"no missing or unbound actual ELF bodies in original artifact")
    result["elf_aliases"]=aliases;result["unique_elf_bodies"]=len(actual_bodies)
    expected_ledger=[(arm,f"{arm}/ledger-tests/{i:02d}",test) for arm in ("parent","candidate") for i,test in enumerate(LEDGER_TESTS)]
    expected_trace=[(pair,arm,f"pairs/{pair:02d}/{arm}") for pair,order in enumerate(ORDERS) for arm in order]
    allowed_exact={folder for arm,folder,test in expected_ledger}|{folder for pair,arm,folder in expected_trace}
    observed_exact={folder for folder,row in a.commands.items() if "--exact" in row["argv"]}
    check(observed_exact<=allowed_exact,"all original exact test processes belong to frozen roster; no extra/retry process")
    if observed_exact:
        check(set(aliases)=={"parent","candidate"},"both actual builds/ELF precede all exact tests")
        build_ends=[date(a.commands[arm+"/build"]["ended_at"]) for arm in aliases]
        first_test=min(date(a.commands[f]["started_at"]) for f in observed_exact)
        check(max(build_ends)<=first_test,"both actual compile intervals end before all tests")
    for arm,folder,test in expected_ledger:
        if folder in a.commands:
            r=exact_process(a,folder,test,runtime,aliases[arm]);r["arm"]=arm;result["ledger"].append(r)
    check([r["folder"] for r in state["ledger_tests"]]==[r["folder"] for r in result["ledger"]],"state ledger list matches all original starts, no omitted row")
    for declared,observed in zip(state["ledger_tests"],result["ledger"]):
        check(declared["arm"]==observed["arm"] and declared["exact_one_test_passed"] is observed["exact_one_test_passed"] and declared["test"]==observed["test"],"ledger result independently recomputed")
    for prior,next_ in zip(result["ledger"],result["ledger"][1:]):
        if prior["ended_at"] is not None:check(date(prior["ended_at"])<=date(next_["started_at"]),"original parent/candidate six-test ledger order")
    trace_folders=[f for pair,arm,f in expected_trace if f in a.commands]
    if trace_folders:
        check(len(result["ledger"])==12 and all(r["exact_one_test_passed"] for r in result["ledger"]),"all twelve actual ledger tests passed before trace collection")
        check(max(date(r["ended_at"]) for r in result["ledger"])<=min(date(a.commands[f]["started_at"]) for f in trace_folders),"actual ledger gate precedes first original trace")
    originals={};ordered=[]
    for pair,arm,folder in expected_trace:
        if folder not in a.commands:continue
        exact=exact_process(a,folder,MAIN_TEST,runtime,aliases[arm]);raw,original=raw_process(a,folder,source_repo,study,exact,raw_helper)
        row={"pair":pair,"arm":arm,"order":list(ORDERS[pair]),"folder":folder,"exact":exact,**raw}
        result["trace"].append(row);ordered.append(a.commands[folder])
        if row["complete"]:originals[(pair,arm)]=original
    for prior,next_ in zip(result["trace"],result["trace"][1:]):
        previous=a.commands.get(prior["folder"]+"/raw-audit",a.commands[prior["folder"]])
        if previous["evidence_status"]=="complete":check(date(previous["ended_at"])<=date(a.commands[next_["folder"]]["started_at"]),"frozen serial balanced exact/audit trace order")
    check([r["folder"] for r in state["trace_executions"]]==[r["folder"] for r in result["trace"]],"state trace list matches every original launch")
    for declared,observed in zip(state["trace_executions"],result["trace"]):
        check(declared["pair"]==observed["pair"] and declared["arm"]==observed["arm"] and declared["order"]==observed["order"],"state original pair/arm/order")
        check(declared["complete"] is observed["complete"] and declared["audit_exit_success"] is observed["raw_audit_process_succeeded"],"producer complete classification independently derived from exact process and raw replay")
    result["pairs"]=[pair_comparison(originals.get((i,"parent")),originals.get((i,"candidate")),i,raw_helper) for i in range(4)]
    result["complete_collection"]=len(result["ledger"])==12 and len(result["trace"])==8 and all(r["exact_one_test_passed"] for r in result["ledger"]) and all(r["complete"] for r in result["trace"])
    result["all_layout_invariants"]=all(all(p["layout_checks"].values()) for p in result["pairs"]) if all(p["complete"] for p in result["pairs"]) else None
    if "all-pair-phases.json" in a.names:
        producer=a.json("all-pair-phases.json")
        check(producer["candidate_accepted"] is False and producer["all_raw_counters_and_signed_deltas_retained"] is True and producer["all_failures_retained"] is True,"pair output retains full signed data without acceptance")
        check(len(producer["pairs"])==4,"all four original pair reports including failures")
        for want,got in zip(result["pairs"],producer["pairs"]):
            check(want["pair"]==got["pair"] and want["complete"] is got["complete"],"pair completeness independently derived")
            if not want["complete"]:continue
            check(want["layout_checks"]==got["layout_checks"],"original layout gates independently derived")
            for w,g in zip(want["phase_rows"],got["phase_rows"],strict=True):
                check(all(g[k]==w[k] for k in ("name","parent","candidate","candidate_minus_parent")),"all raw signed pair phase differences independently derived")
    if "layout_checks" in state:check(state["layout_checks"]==[x.get("layout_checks") for x in result["pairs"]],"recorded actual layout gate results independently recomputed")
    if "complete_traces" in state:check(state["complete_traces"]==sum(r["complete"] for r in result["trace"]),"any recorded complete-trace count independently recomputed")
    result["all_required_original_gates_verified"]=a.inventory_complete and not result["unknown"] and not result["command_failures"] and len(aliases)==2
    result["complete_private_facet"]=declared_complete and result["all_required_original_gates_verified"] and result["complete_collection"] and result["all_layout_invariants"] is True
    if declared_complete:
        check(result["all_required_original_gates_verified"],"complete source/inventory/actual ELF gates")
        check(result["complete_collection"] and result["all_layout_invariants"] is True,"claimed complete private study has whole original roster/replay/layout evidence")
        check(not result["command_failures"],"claimed complete private study contains no failed or orphan command")
        check(state["complete_traces"]==8,"original complete trace count")
    elif not a.inventory_complete:result["unknown"].append("original complete output inventory unavailable")
    result["audit_verified"]=True
    return result


def audit(args,report=None):
    if report is None:report={}
    report.update(schema="session-g.ts-bind.private-allocation-outer-audit.v1",started_at_utc=datetime.now(timezone.utc).isoformat(),stage="input_identity",requested_study=args.study,requested_repo=str(args.repo),requested_cache_output=str(args.cache_output) if args.cache_output else None,requested_source_cache={"path":str(args.source_cache),"sha256":args.source_cache_sha256} if args.source_cache else None,requested_objects_alternate=str(args.objects_alternate) if args.objects_alternate else None,candidate_accepted=False,endpoint_or_performance_acceptance=False)
    raw=args.metadata.read_bytes();report["metadata_input"]={"path":str(args.metadata),**record(raw)};metadata=json.loads(raw)
    report.update(study=metadata.get("head_sha"),run_id=metadata.get("run_id"),run_attempt=metadata.get("run_attempt"),original_artifact_inputs=metadata.get("artifacts"))
    if args.cache_output:check(not args.cache_output.exists(),"new source-cache destination must be available before source or ZIP reads")
    check(args.study==STUDY and metadata["head_sha"]==STUDY,"externally supplied exact original study HEAD")
    check(set(x["profile"] for x in metadata["artifacts"])<=set(PROFILES) and len({x["profile"] for x in metadata["artifacts"]})==len(metadata["artifacts"]),"at most the two distinct frozen original profile artifacts")
    check(len({str(x["id"]) for x in metadata["artifacts"]})==len(metadata["artifacts"]),"original artifact identifiers are unique")
    report["stage"]="native_source_identity_and_digests"
    sources=load("private_allocation_native_sources",HERE/"outer-native-objects.py",HELPERS["outer-native-objects.py"])
    compiler=load("private_allocation_compiler",HERE/"outer_compiler.py",HELPERS["outer_compiler.py"])
    model=load("private_allocation_independent_raw",HERE/"outer-raw-replay.py",HELPERS["outer-raw-replay.py"])
    cache={"path":str(args.source_cache),"sha256":args.source_cache_sha256} if args.source_cache else None
    if cache:check(re.fullmatch("[0-9a-f]{64}",cache["sha256"] or ""),"explicit native source cache digest required")
    objects=sources.Objects(args.repo,full_digests=True,cached=cache)
    if args.objects_alternate:
        check(args.objects_alternate.is_dir(),"existing independently supplied native object alternate")
        objects.env["GIT_ALTERNATE_OBJECT_DIRECTORIES"]=str(args.objects_alternate.resolve())
    check(objects.git("rev-parse",STUDY+"^").decode().strip()==PREPARED and objects.git("rev-parse",PREPARED+"^").decode().strip()=="7c6d34a2a6ebe1e12f362c3289da954a7e6b61e3","exact active/prepared study ancestry")
    check(objects.git("rev-parse",STUDY+"^{tree}").decode().strip()=="b1ad9ad7599d1da5bf7b34bd6958d02311989ab4" and objects.git("rev-parse",PREPARED+"^{tree}").decode().strip()=="0681349759dbe190fcfb68b5ba554ce7d34955ec","exact active/prepared published study trees")
    check(objects.git("rev-parse",CANDIDATE+"^").decode().strip()==BASE,"independent G candidate exact direct parent")
    check(objects.git("rev-parse",CANDIDATE+"^{tree}").decode().strip()=="b41bcea0478c1f4f5d6b47a397b7eed027243897","exact published independent G candidate tree")
    for name,wanted in RUNTIME.items():check(sha(objects.blob(args.study,PREFIX+name))==wanted,"reviewed runtime source: "+name)
    check(sha(objects.blob(args.study,WRAPPER))==WRAPPER_SHA,"frozen actual compiler wrapper source")
    check(sha(objects.blob(args.study,"research/pr158-session-g/ts-bind-study-20261211/study.py"))=="cc843554c65f096ac144303e3d83de8f9768753055cd3f9eb9d841af36a6342e","unchanged inherited source/proof helper")
    contract=json.loads(objects.blob(args.study,PREFIX+"contract.json"))
    check(contract["baseline"]==BASE and contract["candidate"]==CANDIDATE and contract["profiles"]==PROFILES and contract["pair_orders"]==list(map(list,ORDERS)),"exact frozen published product/profile/pair contract")
    check(contract["execution_enabled"] is True and isinstance(contract["activation_receipt"],dict),"original run was deliberately enabled with recorded review")
    check(contract["ledger_tests"]==list(LEDGER_TESTS) and contract["trace_test"]==MAIN_TEST and contract["per_profile_exact_processes"]=={"ledger":12,"private_trace":8,"total":20},"frozen 24+16 exact process contract")
    check(contract["ledger_capacity"]==131072 and contract["event_capacity"]==32768 and contract["test_timeout_seconds"]==90,"frozen instrument bounds")
    check(contract["candidate_accepted"] is False and contract["endpoint_or_performance_acceptance"] is False,"no general adoption from private facet")
    for name,expected in contract["payload_sha256"].items():check(sha(objects.blob(args.study,PREFIX+name))==expected,"full declared research payload identity: "+name)
    objects.prepare_digests((BASE,CANDIDATE,args.study))
    report.update({"schema":"session-g.ts-bind.private-allocation-outer-audit.v1","started_at_utc":datetime.now(timezone.utc).isoformat(),"study":args.study,"baseline":BASE,"candidate":CANDIDATE,"metadata":record(raw),"run_id":metadata["run_id"],"run_attempt":metadata["run_attempt"],"profiles":[],"candidate_accepted":False,"endpoint_or_performance_acceptance":False,"independent_full_source_SHA256_verified":True,"original_source_objects":{"cache":cache,"cached_entries":objects.cached_entries,"new_entries":objects.new_entries,"alternate":str(args.objects_alternate) if args.objects_alternate else None,"lazy_fetch_enabled":False},"helpers":HELPERS,"scope":"private wrong-arity executor/queue lifecycle and requested allocation lineage; not valid-query, cross-node, pure product attribution or physical/PSS/performance acceptance"})
    report["stage"]="original_artifact_stream_and_profile_audit"
    for item in sorted(metadata["artifacts"],key=lambda x:x["profile"]):
        row={"profile":item["profile"]}
        report["profiles"].append(row)
        try:
            evidence=Evidence(item)
            row["original_zip_members_verified_once"]=len(evidence.proofs)
            row["original_zip_member_proofs"]={n:p for n,p in evidence.proofs.items() if "/elf/" in "/"+n}
            profile_audit(evidence,objects,args.study,metadata,compiler,model,row)
        except Exception as error:
            row.update(audit_verified=False,validation_error=repr(error),complete_collection=False)
    report["missing_profile_artifacts"]=sorted(set(PROFILES)-{r["profile"] for r in report["profiles"]})
    report["audit_verified"]=bool(report["profiles"]) and all(r.get("audit_verified") is True for r in report["profiles"])
    report["complete_private_facet"]=report["audit_verified"] and not report["missing_profile_artifacts"] and all(r.get("complete_private_facet") is True for r in report["profiles"])
    report["observed"]={"original_ledger_launch_receipts":sum((r.get("original_launch_counts") or {}).get("ledger",0) for r in report["profiles"]),"original_trace_launch_receipts":sum((r.get("original_launch_counts") or {}).get("trace",0) for r in report["profiles"]),"launch_counts_unknown_profiles":[r["profile"] for r in report["profiles"] if r.get("original_launch_counts") is None],"parsed_ledger_processes":sum(len(r.get("ledger",[])) for r in report["profiles"]),"verified_ledger_passes":sum(sum(x["exact_one_test_passed"] for x in r.get("ledger",[])) for r in report["profiles"]),"parsed_trace_processes":sum(len(r.get("trace",[])) for r in report["profiles"]),"verified_complete_trace_windows":sum(sum(t["complete"] for t in r.get("trace",[])) for r in report["profiles"]),"verified_logical_elf_aliases":sum(len(r.get("elf_aliases",{})) for r in report["profiles"]),"verified_unique_elf_bodies_within_each_profile":sum(r.get("unique_elf_bodies",0) for r in report["profiles"]),"command_failures_or_orphans":sum(len(r.get("command_failures",[])) for r in report["profiles"])}
    if report["complete_private_facet"]:check(report["observed"]["original_ledger_launch_receipts"]==report["observed"]["parsed_ledger_processes"]==report["observed"]["verified_ledger_passes"]==24 and report["observed"]["original_trace_launch_receipts"]==report["observed"]["parsed_trace_processes"]==report["observed"]["verified_complete_trace_windows"]==16 and report["observed"]["verified_logical_elf_aliases"]==4,"whole two-profile exact 24/16/4 roster")
    if args.cache_output:
        check(not args.cache_output.exists(),"never overwrite independently computed source cache")
        with args.cache_output.open("x") as out:out.write(json.dumps({"schema":"pr158.session-g.native-git-blob-digests.v1","entries":objects.digests},sort_keys=True)+"\n")
        report["new_native_source_cache"]={"path":str(args.cache_output),**digest(args.cache_output)}
    report["stage"]="finished_offline_audit"
    return report


def self_check(directory):
    module=load("private_allocation_outer_synthetic",HERE/"outer-self-check-v3.py","2a5d824a43095a437de2af69f928553f92adac54b9d679156bb62b09576fb1e2")
    return module.run(sys.modules[__name__],directory)


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--metadata",type=Path)
    parser.add_argument("--study")
    parser.add_argument("--repo",type=Path)
    parser.add_argument("--objects-alternate",type=Path)
    parser.add_argument("--source-cache",type=Path)
    parser.add_argument("--source-cache-sha256")
    parser.add_argument("--cache-output",type=Path)
    parser.add_argument("--output",type=Path,required=True)
    parser.add_argument("--self-check",action="store_true")
    parser.add_argument("--synthetic-study-directory",type=Path)
    args=parser.parse_args()
    if args.output.exists():raise SystemExit("Refusing to overwrite original audit output")
    report={"audit_verified":False,"candidate_accepted":False}
    try:
        if args.self_check:report=self_check(args.synthetic_study_directory)
        else:
            check(args.metadata is not None and args.study is not None and args.repo is not None,"explicit metadata, exact study and native repository are mandatory")
            audit(args,report)
    except Exception as error:report.update(audit_verified=False,error=repr(error))
    report.update(assertions=CHECKS,verifier=record(Path(__file__).read_bytes()),completed_at_utc=datetime.now(timezone.utc).isoformat(),product_execution=False,measurement_performed=False)
    args.output.parent.mkdir(parents=True,exist_ok=True)
    with args.output.open("x") as f:f.write(json.dumps(report,indent=2,sort_keys=True)+"\n")
    print(json.dumps({k:report.get(k) for k in ("audit_verified","complete_private_facet","assertions","observed","self_check","negative_models_rejected","error","candidate_accepted")}))
    if report["audit_verified"] is not True:raise SystemExit(1)


if __name__=="__main__":
    main()
