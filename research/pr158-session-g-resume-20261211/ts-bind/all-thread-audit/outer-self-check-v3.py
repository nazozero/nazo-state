"""Pure synthetic end-to-end and rejection models; no real run input is read."""
import copy
from datetime import datetime,timezone,timedelta
import hashlib
import json
from pathlib import Path,PurePosixPath
import tempfile
import zipfile


def run(v,study_directory):
    v.check(study_directory is not None,"explicit static payload directory for synthetic models")
    for name in ("instrumented_bind_tests.rs","verify_trace_v2.py"):
        v.check(v.sha((study_directory/name).read_bytes())==v.RUNTIME[name],"synthetic static fixture source identity")
    old=v.load("old_counter_model_synthetic",study_directory/"verify_trace_v2.py",v.RUNTIME["verify_trace_v2.py"])
    raw=v.load("new_independent_counter_model",v.HERE/"outer-raw-replay.py",v.HELPERS["outer-raw-replay.py"])
    compiler=v.load("outer_synthetic_compiler",v.HERE/"outer_compiler.py",v.HELPERS["outer_compiler.py"])
    base=old.synthetic_complete()
    base.update(coordinator_size=64,coordinator_alignment=8,waiters_size=32,waiters_alignment=8,receiver_payload_size=16,receiver_payload_alignment=8,parent_coordinator_model_size=64)
    model=raw.replay(base,v.check)
    v.check(model["complete"] and model["raw_event_rows"]==8,"independent complete raw model")
    abort={"schema":"session-g.ts-bind.private-error-task-allocation-abort.v1","complete":False,"worker_exit_verified":False,"raw_at_abort":base["phases"][-1]["raw"],"raw_trace":copy.deepcopy(base["raw_trace"]),"instrumentation_storage":copy.deepcopy(base["instrumentation_storage"])}
    v.check(raw.replay(abort,v.check)["aborted_prefix"],"independent abort raw model")
    rejected=[]
    def reject(name,fn):
        try:fn()
        except (AssertionError,KeyError,ValueError,TypeError):rejected.append(name)
        else:raise AssertionError("synthetic rejection missing: "+name)
    for name in ("negative-result","boolean-count","wrong-first-index","observer-free-origin","preexisting-free-net-peak","buffer-freed","capacity-product","missing-final-event","duplicate-pointer","zero-alignment","wrong-layout-align","unknown-free"):
        bad=copy.deepcopy(base)
        if name=="negative-result":bad["raw_trace"]["events"][4]["result"]=-8
        elif name=="boolean-count":bad["phases"][0]["raw"]["alloc_calls"]=False
        elif name=="wrong-first-index":bad["phases"][0]["raw"]["raw_events"]=1
        elif name=="observer-free-origin":bad["phases"][-1]["raw"]["product_new_live_bytes"]=64
        elif name=="preexisting-free-net-peak":bad["phases"][-1]["raw"]["new_peak_bytes"]=0
        elif name=="buffer-freed":bad["raw_trace"]["baseline"]=bad["raw_trace"]["baseline"][:-1]
        elif name=="capacity-product":bad["instrumentation_storage"]["trace_heap_capacity_bytes"]+=1
        elif name=="missing-final-event":bad["raw_trace"]["events"].pop()
        elif name=="duplicate-pointer":bad["raw_trace"]["events"][0]["result"]=4096
        elif name=="zero-alignment":bad["raw_trace"]["events"][0]["align"]=0
        elif name=="wrong-layout-align":bad["waiters_alignment"]=3
        else:bad["raw_trace"]["events"][5]["pointer"]=912392
        reject(name,lambda bad=bad:raw.replay(bad,v.check))
    for field in ("complete","worker_exit_verified"):
        bad=copy.deepcopy(abort);bad[field]=True
        reject("abort-claims-"+field,lambda bad=bad:raw.replay(bad,v.check))
    # Independent producer Replay supplies expectations only for synthetic models.
    # The model includes observer realloc requests freeing a product birth on an
    # observer thread, prior-epoch shrink/growth, failures, and pointer reuse.
    events=[(1,0,8192,64,64,False),(4,8192,16384,64,128,True),(3,16384,0,128,0,True),(4,4096,4096,1024,512,False),(4,4096,4096,512,2048,True),(2,0,8192,16,16,True),(4,8192,0,16,32,False),(3,8192,0,16,0,False),(1,0,0,32,32,True)]
    old_model=old.Replay(base["raw_trace"]["baseline"]);records=[]
    for op,pointer,result,size,requested,observer in events:
        e=dict(operation=op,pointer=pointer,result=result,size=size,requested=requested,align=8,observer=observer)
        records.append(e);old_model.apply(e)
    other=dict(abort,raw_trace={"baseline":copy.deepcopy(base["raw_trace"]["baseline"]),"events":records},raw_at_abort=dict(old_model.state))
    compared=raw.replay(other,v.check)
    v.check(compared["final_counters"]==old_model.state and compared["final_counters"]["product_new_live_bytes"]==0,"second implementation agrees on cross-scope birth/resize/free/failure semantics")
    common=(study_directory/"instrumented_bind_tests.rs").read_text().removesuffix('\n#[cfg(target_os = "linux")]\ninclude!("full_first_use_fixture.rs");\n')
    for new,original in (("alloc::{GlobalAlloc, Layout},","alloc::{GlobalAlloc, Layout, System},"),("super::first_use_meter::system_alloc(layout, false)","System.alloc(layout)"),("super::first_use_meter::system_alloc(layout, true)","System.alloc_zeroed(layout)"),("super::first_use_meter::system_dealloc(pointer, layout)","System.dealloc(pointer, layout)"),("super::first_use_meter::system_realloc(pointer, layout, size)","System.realloc(pointer, layout, size)")):
        common=common.replace(new,original,1)
    v.check(v.sha(common.encode())=="50c430ede1f4f770b63aa96819c99c77fe19a7bf59b967e29f5502f7084ff380","synthetic fixture uses exact static original common bytes")
    study="f"*40
    class Objects:
        def __init__(self):
            self.files={v.BASE:{v.SOURCE:b"// synthetic original parent\n",v.MANIFEST:b"{}\n"},v.CANDIDATE:{v.SOURCE:b"// synthetic original candidate\n",v.MANIFEST:b"{}\n",v.COMMON:common.encode(),v.WITNESS:b"// synthetic parent witness\n"},study:{v.PREFIX+"contract.json":b'{"scope":"synthetic private scope"}\n' ,v.WRAPPER:b"// synthetic wrapper\n"}}
            for name in ("first_use_meter_v2.rs","full_first_use_fixture_v2.rs","instrumented_bind_tests.rs","study.py"):
                self.files[study][v.PREFIX+name]=(study_directory/name).read_bytes()
        def blob(self,commit,path):return self.files[commit][path]
        def tree(self,commit):return {path:{"mode":"100644","git_blob":hashlib.sha1(b"blob "+str(len(body)).encode()+b"\0"+body).hexdigest()} for path,body in self.files[commit].items()}
        def git(self,*args):
            assert args[0]=="rev-parse"
            return (hashlib.sha1(args[1].encode()).hexdigest()+"\n").encode()
        def original(self,commit):
            return {"sha":commit,"tree":self.git("rev-parse",commit+"^{tree}").decode().strip(),"clean":True,"files":[{"path":path,**self.tree(commit)[path],**v.record(body)} for path,body in sorted(self.files[commit].items())]}
        def receipt(self,value,commit):
            v.check({k:x for k,x in value.items() if k!="path"}==self.original(commit),"synthetic original full source receipt binding")
            return {path:v.record(body) for path,body in self.files[commit].items()}
    objects=Objects()
    def source_state(commit,mapping,changes=None):
        status="\n".join(sorted(((" M " if p in objects.tree(commit) else "?? ")+p for p in (changes or {})),key=lambda s:s[3:])).strip()
        return {"sha":commit,"status":status,"files":[{"path":p,**r} for p,r in sorted(mapping.items())],"includes_ignored_untracked_files":True}
    def build(profile):
        members={};stamp=[0]
        source_repo="/synthetic/study";out="/synthetic/output";work="/synthetic/work";source=work+"/source";fixtures=work+"/fixtures";target=work+"/target";runtime=work+"/runtime"
        def put(path,value):members[path]=(json.dumps(value,sort_keys=True)+"\n").encode() if not isinstance(value,bytes) else value
        def get(path):return json.loads(members[path])
        def cmd(folder,argv,cwd=source_repo,stdout=b"",stderr=b"",timeout=180,env=None,exit_code=0):
            tick=datetime(2026,1,1,tzinfo=timezone.utc)+timedelta(seconds=stamp[0]);stamp[0]+=2
            start={"argv":argv,"cwd":cwd,"started_at":tick.isoformat(),"timeout_seconds":timeout,"environment":env or {}}
            end=start|{"ended_at":(tick+timedelta(seconds=1)).isoformat(),"wall_seconds":1.0,"exit_code":exit_code}
            put(folder+"/command.json",start);put(folder+"/completion.json",end);put(folder+"/stdout.log",stdout);put(folder+"/stderr.log",stderr)
            return end
        state={"schema":"session-g.ts-bind.private-error-task-allocation-study.v1","baseline":v.BASE,"candidate":v.CANDIDATE,"profile":profile,"features":v.PROFILES[profile],"pair_orders":list(map(list,v.ORDERS)),"candidate_accepted":False,"endpoint_or_performance_acceptance":False,"state":"completed_private_allocation_evidence_only","study_sha":study,"logical_runner":{"GITHUB_RUN_ID":"1","GITHUB_RUN_ATTEMPT":"1","RUNNER_OS":"Linux","RUNNER_ARCH":"X64"},"toolchain":"release: 1.100.0\nhost: x86_64-unknown-linux-gnu\n","expected_rustc":{"path":"/synthetic/rustc","bytes":100,"sha256":"a"*64},"wrapper":v.record(objects.blob(study,v.WRAPPER)),"contract":v.record(objects.blob(study,v.PREFIX+"contract.json")),"ledger_tests":[],"trace_executions":[],"complete_traces":8}
        for label,commit,path in (("study",study,"study"),("fixtures",v.CANDIDATE,"fixture")):
            put(path+"-source.json",objects.original(commit)|{"path":source_repo if label=="study" else fixtures})
            m={p:v.record(body) for p,body in objects.files[commit].items()}
            put(path+"-source-before.json",source_state(commit,m));put(path+"-source-after.json",source_state(commit,m))
        state.update(scope="synthetic private scope",physical_host_exclusivity_claimed=False,affinity=[0,1],kernel=["Linux","synthetic","version","release","x86_64"],started_at="2026-01-01T00:00:00+00:00",ended_at="2026-01-01T01:00:00+00:00",layout_checks=[])
        put("cpuinfo.txt",b"synthetic CPU\n");put("meminfo.before.txt",b"synthetic memory\n")
        for commit in (v.BASE,v.CANDIDATE):put("object-existing-"+commit[:8]+".json",{"sha":commit,"tree":objects.git("rev-parse",commit+"^{tree}").decode().strip(),"exact_git_object_already_present":True})
        cmd("fixture-checkout",["git","worktree","add","--detach",fixtures,v.CANDIDATE])
        elfs={}
        for arm,commit in (("parent",v.BASE),("candidate",v.CANDIDATE)):
            cmd(arm+"/checkout",["git","worktree","add","--detach",source,commit])
            original=objects.original(commit);put(arm+"/original-source.json",original|{"path":source})
            original_map={p:v.record(body) for p,body in objects.files[commit].items()}
            expected,changes,suffix,receiver=v.expected_overlay(objects,study,arm,original_map)
            cmd(arm+"/original-manifest-check",["python3","tools/source_manifest.py","check"],source)
            put(arm+"/test-overlay.json",{"schema":"session-g.ts-bind.private-error-task-overlay.v1","arm":arm,"baseline":v.BASE,"candidate":v.CANDIDATE,"source_original_head":commit,"source_original_tree":original["tree"],"source_path":source,"source_is_clean_after_overlay":False,"original_production_module_prefix_unchanged":True,"original_production_module":v.record(objects.blob(commit,v.SOURCE)),"original_manifest_unchanged":v.record(objects.blob(commit,v.MANIFEST)),"common_original":v.record(objects.blob(v.CANDIDATE,v.COMMON)),"instrumented_common":changes[v.COMMON],"appended_private_test_declarations":v.record(suffix),"actual_receiver_type_measured":receiver,"overlay_files":changes,"instrument_files":{name:v.record(objects.blob(study,v.PREFIX+name)) for name in ("first_use_meter_v2.rs","full_first_use_fixture_v2.rs","instrumented_bind_tests.rs")},"compiled":False,"executed":False})
            if arm=="parent":put(arm+"/test-overlay.common-parent.json",{"schema":"session-g.ts-bind.parent-test-overlay.v1","parent_commit":v.BASE,"candidate_commit":v.CANDIDATE,"parent_original_tree":objects.original(v.BASE)["tree"],"candidate_tree":objects.original(v.CANDIDATE)["tree"],"parent_repository":source,"candidate_fixture_repository":fixtures,"source_clean_after_overlay":False,"production_prefix_byte_identical":True,"compiled_or_executed":False,"production_prefix":v.record(objects.blob(v.BASE,v.SOURCE)),"appended_test_module_declarations":v.record(v.COMMON_SUFFIX),"overlay_paths":sorted((v.SOURCE,v.COMMON,v.TARGET)),"fixtures":[{"source":s,"target":t,**v.record(objects.blob(v.CANDIDATE,s))} for s,t in ((v.COMMON,v.COMMON),(v.WITNESS,v.TARGET))]})
            cmd(arm+"/install-overlay",["python3",source_repo+"/"+v.PREFIX+"install_overlay.py","--source",source,"--candidate-fixtures",fixtures,"--arm",arm,"--receipt",out+"/"+arm+"/test-overlay.json"])
            for path in ("source-before-build.json","source-after-build.json","source-after-tests.json"):put(arm+"/"+path,source_state(commit,expected,changes))
            env={"CARGO_TARGET_DIR":target,"RUSTC_WORKSPACE_WRAPPER":work+"/rustc-receipt"}
            outdir=target+"/release/build/service/out";executable=outdir+"/nazo_state_server-abcd"
            artifact={"reason":"compiler-artifact","target":{"name":"nazo_state_server","src_path":source+"/crates/nazo-state-server/src/lib.rs"},"manifest_path":source+"/crates/nazo-state-server/Cargo.toml","executable":executable,"filenames":[executable],"fresh":False,"features":v.PROFILES[profile].split(","),"profile":{"test":True,"opt_level":"3","debuginfo":1,"debug_assertions":False}}
            argv=["/synthetic/rustc","--crate-name","nazo_state_server","crates/nazo-state-server/src/lib.rs","--test","-C","opt-level=3","-C","lto=thin","-C","codegen-units=1","-C","debuginfo=1","-C","extra-filename=-abcd","--out-dir",outdir]
            for feature in v.PROFILES[profile].split(","):argv +=["--cfg",'feature="'+feature+'"']
            invocation={"cwd":source,"argv":argv,"environment":env};put(arm+"/rustc-argv/actual.json",invocation)
            parsed=compiler.compiler_argv(invocation,state,v.PROFILES[profile],source,target,artifact["target"]["src_path"])
            body=b"\x7fELFsynthetic-not-executable-"+profile.encode()+b"-"+arm.encode();elf=v.record(body);elf["retained_body"]="elf/"+elf["sha256"]
            elfs[arm]=elf;put(elf["retained_body"],body)
            put(arm+"/elf.json",elf|{"cargo_artifact":artifact,"compiler":{"receipt":"actual.json","receipt_sha256":v.sha(members[arm+"/rustc-argv/actual.json"]),"actual_codegen_options":parsed["codegen_options"],"actual_cfg":parsed["cfg"],"executable":executable},"source_binding":{"rustc_cwd":source,"rustc_source_argument":"crates/nazo-state-server/src/lib.rs","cargo_source":artifact["target"]["src_path"],"cargo_manifest":artifact["manifest_path"],"target_root":target,"rustc_out_dir":outdir,"cargo_and_rustc_executable":executable,"source_and_output_bound":True}})
            cargo=["cargo","+1.100.0","test","--release","--locked","-p","nazo-state-server","--lib","--no-default-features","--features",v.PROFILES[profile],"--no-run","--message-format=json-render-diagnostics","-j","2"]
            cmd(arm+"/build",cargo,source,(json.dumps(artifact)+"\n").encode(),timeout=3600,env=env)
            cmd(arm+"/list-tests",[executable,"--list","--format","terse"],source,("\n".join(x+": test" for x in (*v.LEDGER_TESTS,v.MAIN_TEST))+"\n").encode(),timeout=90)
            cmd(arm+"/move-source",["git","worktree","move",source,work+"/finished-source-"+arm])
            put(arm+"/relocation.json",{"source_before":source,"source_after":work+"/finished-source-"+arm,"target_before":target,"target_after":work+"/finished-target-"+arm})
        def exact(arm,folder,name,extra=b""):
            stdout=b"running 1 test\n"+extra+b"test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n"
            cmd(folder,[runtime+"/test-elf","--exact",name,"--nocapture","--test-threads=1","--color=never"],runtime,stdout,timeout=90)
            receipt={"test":name,"exact_one_test_passed":True,"error":None,"elf_before_and_after":{k:elfs[arm][k] for k in ("bytes","sha256")},"elf_unchanged":True,"stdout":"stdout.log","stderr":"stderr.log"}
            put(folder+"/exact-test.json",receipt);return receipt
        for arm in ("parent","candidate"):
            for i,name in enumerate(v.LEDGER_TESTS):
                folder=f"{arm}/ledger-tests/{i:02d}";r=exact(arm,folder,name);state["ledger_tests"].append({"arm":arm,"folder":folder,**r})
        for pair,order in enumerate(v.ORDERS):
            for arm in order:
                folder=f"pairs/{pair:02d}/{arm}";trace=copy.deepcopy(base)
                if arm=="candidate":trace["coordinator_size"]=56;trace["receiver_payload_size"]=32
                r=exact(arm,folder,v.MAIN_TEST,("TS_BIND_ALL_THREADS "+json.dumps(trace)+"\n").encode())
                args=["python3",source_repo+"/"+v.PREFIX+"verify_trace_v2.py","--log",out+"/"+folder+"/stdout.log","--log",out+"/"+folder+"/stderr.log","--output",out+"/"+folder+"/audit.json"]
                cmd(folder+"/raw-audit",args,timeout=180)
                put(folder+"/audit.json",{"audit_verified":True,"complete":True,"verifier_sha256":v.RUNTIME["verify_trace_v2.py"],"input_logs":[{"path":args[i],**v.record(members[folder+"/"+channel])} for i,channel in ((3,"stdout.log"),(5,"stderr.log"))]})
                state["trace_executions"].append({"pair":pair,"arm":arm,"order":list(order),"folder":folder,"exact":r,"complete":True,"audit_exit_success":True})
        comparisons=[]
        for pair in range(4):
            parent=copy.deepcopy(base);candidate=copy.deepcopy(base);candidate["coordinator_size"]=56;candidate["receiver_payload_size"]=32
            comparisons.append(v.pair_comparison(parent,candidate,pair,raw))
        state["layout_checks"]=[r["layout_checks"] for r in comparisons]
        put("all-pair-phases.json",{"pairs":comparisons,"all_raw_counters_and_signed_deltas_retained":True,"all_failures_retained":True,"candidate_accepted":False})
        put("state.json",state)
        return members
    meta={"run_id":1,"run_attempt":1}
    def write_zip(root,members,profile,tag):
        # Fresh synthetic bytes only; never access a real artifact.
        out=root/(tag+".zip");all_=dict(members)
        all_["inventory.json"]=(json.dumps([{"path":n,**v.record(b)} for n,b in sorted(members.items())])+"\n").encode()
        with zipfile.ZipFile(out,"w",compression=zipfile.ZIP_DEFLATED) as z:
            for n,b in sorted(all_.items()):z.writestr("output/"+n,b)
            z.writestr("ts-bind-allocation-preflight-"+profile+".json",json.dumps({"passed":True,"execution_enabled":True,"checks":[{"passed":True}],"assertions":1,"controller":v.record(objects.blob(study,v.PREFIX+"study.py")),"contract":v.record(objects.blob(study,v.PREFIX+"contract.json")),"product_execution":False,"measurement_performed":False}))
        return {"profile":profile,"id":tag,"path":str(out),**v.digest(out)}
    def check_profile(root,members,profile,tag):
        e=v.Evidence(write_zip(root,members,profile,tag));r={}
        v.profile_audit(e,objects,study,meta,compiler,raw,r)
        return r
    with tempfile.TemporaryDirectory(prefix="private-allocation-outer-model-") as directory:
        root=Path(directory)
        panels={}
        for profile in v.PROFILES:
            panels[profile]=build(profile)
            result=check_profile(root,panels[profile],profile,profile)
            v.check(result["audit_verified"] and result["complete_collection"] and result["all_layout_invariants"],"complete synthetic two-arm profile acceptance only in evidence scope")
            v.check(len(result["ledger"])==12 and len(result["trace"])==8 and len(result["elf_aliases"])==2,"synthetic whole exact profile roster")
        def change_json(m,path,fn):
            d=json.loads(m[path]);fn(d);m[path]=(json.dumps(d)+"\n").encode()
        cases=("wrong-cwd","wrong-Cargo-source","tail-profile-override","source-after-ignored-file","missing-ELF","bad-ELF-magic","wrong-manifest-cwd","audit-nonzero-after-JSON","orphan-command","extra-exact-process","omitted-window","out-of-order-pairs","wrong-study-head")
        for name in cases:
            m=copy.deepcopy(panels["timeseries-only"])
            if name=="wrong-cwd":change_json(m,"parent/rustc-argv/actual.json",lambda d:d.update(cwd="/wrong/source"))
            elif name=="wrong-Cargo-source":
                d=json.loads(m["parent/build/stdout.log"]);d["target"]["src_path"]="/wrong/source/lib.rs";m["parent/build/stdout.log"]=(json.dumps(d)+"\n").encode()
            elif name=="tail-profile-override":change_json(m,"parent/rustc-argv/actual.json",lambda d:d["argv"].append("-Clto=off"))
            elif name=="source-after-ignored-file":change_json(m,"candidate/source-after-tests.json",lambda d:d["files"].append({"path":"ignored/unexpected.rs",**v.record(b"x")}))
            elif name in ("missing-ELF","bad-ELF-magic"):
                body=json.loads(m["parent/elf.json"])["retained_body"]
                if name=="missing-ELF":del m[body]
                else:m[body]=b"NOELF"+m[body][5:]
            elif name=="wrong-manifest-cwd":
                for f in ("command.json","completion.json"):change_json(m,"parent/original-manifest-check/"+f,lambda d:d.update(cwd="/wrong/source"))
            elif name=="audit-nonzero-after-JSON":change_json(m,"pairs/00/parent/raw-audit/completion.json",lambda d:d.update(exit_code=1))
            elif name=="orphan-command":del m["pairs/00/parent/raw-audit/completion.json"]
            elif name=="extra-exact-process":
                for f in ("command.json","completion.json","stdout.log","stderr.log"):m["pairs/04/parent/"+f]=m["pairs/00/parent/"+f]
            elif name=="omitted-window":
                for f in list(m):
                    if f.startswith("pairs/03/parent/"):del m[f]
            elif name=="out-of-order-pairs":
                for f in ("command.json","completion.json"):change_json(m,"pairs/01/candidate/"+f,lambda d:d.update(started_at="2025-01-01T00:00:00+00:00"))
            else:change_json(m,"state.json",lambda d:d.update(study_sha="e"*40))
            reject(name,lambda m=m,name=name:check_profile(root,m,"timeseries-only","reject-"+name))
        required_deletions=("parent/original-manifest-check","parent/checkout","parent/move-source","fixture-checkout")
        for removed in required_deletions:
            m=copy.deepcopy(panels["timeseries-only"])
            for key in list(m):
                if key.startswith(removed+"/"):del m[key]
            reject("missing-required-command-"+removed,lambda m=m,removed=removed:check_profile(root,m,"timeseries-only","delete-"+removed.replace("/","-")))
        for field in ("toolchain","logical_runner","wrapper","contract"):
            m=copy.deepcopy(panels["timeseries-only"]);change_json(m,"state.json",lambda d,field=field:d.pop(field))
            reject("missing-state-"+field,lambda m=m,field=field:check_profile(root,m,"timeseries-only","delete-state-"+field))
        for path in ("parent/relocation.json","candidate/source-after-tests.json"):
            m=copy.deepcopy(panels["timeseries-only"]);del m[path]
            reject("missing-required-file-"+path,lambda m=m,path=path:check_profile(root,m,"timeseries-only","delete-file-"+path.replace("/","-")))
        for path in ("study-source.json","fixture-source.json","parent/original-source.json","candidate/original-source.json"):
            m=copy.deepcopy(panels["timeseries-only"]);change_json(m,path,lambda d:d.update(path="/wrong/source"))
            reject("source-receipt-path-"+path,lambda m=m,path=path:check_profile(root,m,"timeseries-only","wrong-path-"+path.replace("/","-")))
        m=copy.deepcopy(panels["timeseries-only"])
        change_json(m,"state.json",lambda d:d.update(state="failed",error="synthetic late controller failure"))
        m["failure.log"]=b"synthetic late controller failure\n"
        result=check_profile(root,m,"timeseries-only","complete-data-original-failed")
        v.check(result["complete_collection"] and result["all_required_original_gates_verified"] and not result["complete_private_facet"],"complete raw collection never overrides original failed controller state")
        v.check(result["original_launch_counts"]=={"ledger":12,"trace":8,"unexpected_exact":0},"original launches counted separately from parsed evidence")
        m=copy.deepcopy(panels["timeseries-only"])
        # A fully preserved panel with one audit process failing after it wrote
        # true JSON remains a valid failed study, never a completed facet.
        change_json(m,"pairs/00/parent/raw-audit/completion.json",lambda d:d.update(exit_code=1))
        def failed_state(d):
            d["state"]="failed";d["complete_traces"]=7
            d["trace_executions"][0]["complete"]=False;d["trace_executions"][0]["audit_exit_success"]=False;d["layout_checks"][0]=None
        change_json(m,"state.json",failed_state)
        change_json(m,"all-pair-phases.json",lambda d:d["pairs"].__setitem__(0,{"pair":0,"complete":False}))
        result=check_profile(root,m,"timeseries-only","preserved-negative-process")
        v.check(result["audit_verified"] and not result["complete_collection"] and len(result["trace"])==8 and len(result["command_failures"])==1,"all eight original windows retained after failed audit process")
        # Failed ledger prevents traces while still retaining both builds and all
        # twelve actual ledger outcomes; absence of traces cannot pass full scope.
        m=copy.deepcopy(panels["timeseries-only"])
        for key in list(m):
            if key.startswith("pairs/"):del m[key]
        folder="parent/ledger-tests/00"
        change_json(m,folder+"/completion.json",lambda d:d.update(exit_code=101))
        change_json(m,folder+"/exact-test.json",lambda d:d.update(exact_one_test_passed=False,error="failed"))
        def ledger_failed(d):
            d["state"]="failed";d.pop("complete_traces");d.pop("layout_checks");d["trace_executions"]=[];d["ledger_tests"][0]["exact_one_test_passed"]=False;d["ledger_tests"][0]["error"]="failed"
        change_json(m,"state.json",ledger_failed)
        del m["all-pair-phases.json"]
        result=check_profile(root,m,"timeseries-only","preserved-ledger-failure")
        v.check(result["audit_verified"] and not result["complete_collection"] and len(result["ledger"])==12 and len(result["trace"])==0,"failed ledger prefix remains original incomplete evidence")
        # Front-load a conflicting new-cache destination before any Git or ZIP
        # read, retaining the exact requested metadata identity on failure.
        import argparse
        original_meta=root/"meta.json";original_meta.write_text(json.dumps({"head_sha":v.STUDY,"run_id":1,"run_attempt":1,"artifacts":[]}))
        occupied=root/"occupied-cache.json";occupied.write_text("occupied")
        arguments=argparse.Namespace(metadata=original_meta,study=v.STUDY,repo=Path("/synthetic/no-repo"),cache_output=occupied,source_cache=None,source_cache_sha256=None,objects_alternate=None)
        preserved={}
        reject("existing-cache-output-before-source-or-ZIP",lambda:v.audit(arguments,preserved))
        v.check(preserved["run_id"]==1 and preserved["study"]==v.STUDY and preserved["metadata_input"]["sha256"]==v.sha(original_meta.read_bytes()) and preserved["stage"]=="input_identity","source/front-gate failure retains original metadata identity without ZIP access")
        # No root state means no defensible original launch count.
        empty=type("EmptyEvidence",(),{"metadata":{"profile":"timeseries-only","id":"no-state","bytes":0,"sha256":"a"*64,"path":"synthetic"},"commands":{},"prefix":None,"inventory_complete":False})()
        missing={};v.profile_audit(empty,objects,study,meta,compiler,raw,missing)
        v.check(missing["original_launch_counts"] is None and not missing["complete_private_facet"],"missing-state launch counts remain unknown")
    return {"audit_verified":True,"self_check":"passed","pure_synthetic_only":True,"real_artifacts_read":False,"raw_models":["complete","abort","cross-scope observer birth/resize/free/failures"],"whole_synthetic_profiles":2,"synthetic_exact_processes":40,"negative_models_rejected":rejected,"failure_prefix_models":["one failed audit with all eight original windows","ledger failure with no trace","complete raw collection plus original failed state","no state means launch unknown","front-gate failure retains metadata"],"candidate_accepted":False,"complete_private_facet":False}
