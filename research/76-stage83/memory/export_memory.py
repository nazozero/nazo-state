import hashlib,json,subprocess,gzip,shutil,sys
from pathlib import Path
ROOT=Path(__file__).resolve().parent
campaign=ROOT/"campaign-v2"
to=ROOT/"export"
to.mkdir(exist_ok=True)
sha=lambda f:hashlib.sha256(f.read_bytes()).hexdigest()
ref=ROOT/"refs-good/reference-build.json"
full=json.loads(ref.read_text())
servers={}
for name,data in full["servers"].items():
    sources=json.dumps(data["tracked_sha256"],sort_keys=True,separators=(",",":")).encode()
    servers[name]={k:v for k,v in data.items() if k!="tracked_sha256"}
    servers[name].update(tracked_entries=len(data["tracked_sha256"]),tracked_sorted_json_sha256=hashlib.sha256(sources).hexdigest())
ident=json.loads((ROOT/"evidence/build-identities.json").read_text())
ident["harness_elf_sha256"]=sha(ROOT/"build-harness/release/acceptance-closed")
ident.update(reference_build_receipt_sha256=sha(ref),reference_build_receipt_path=str(ref),reference_servers=servers)
old=ROOT/"campaign"
attempt=next((old/"raw").glob("*.json"))
ident["earlier_failed_capture"]={"plan_sha256":sha(old/"plan.json"),"raw_stdout_sha256":sha(attempt),"raw_file":str(attempt),"reason":"runner referenced stale result variable after one candidate process; no accepted row; replacement plan changed metadata capture only"}
(to/"memory-identities.json").write_text(json.dumps(ident,indent=2)+"\n")
for n in ["memory_panel.py","patch_harness.py","summarize_memory.py","export_memory.py","REPRODUCE_MEMORY.md"]:
    shutil.copyfile(ROOT/n,to/n)
shutil.copyfile(campaign/"environment.json",to/"memory-environment.json")
plan=campaign/"plan.json"
(to/"memory-plan.json.gz").write_bytes(gzip.compress(plan.read_bytes(),mtime=0))
rows=[json.loads(x) for x in (campaign/"rounds.jsonl").read_text().splitlines()]
configs={}
for r in rows:
    if not r.get("correct"):continue
    cfg=r["effective_config"]
    cfg={k:v for k,v in cfg.items() if k not in ["server_info","child_pid"]}
    key=r["arm"]
    configs.setdefault(key,cfg)
    assert configs[key]==cfg,(key,"conflicting effective configuration")
(to/"memory-configs.json").write_text(json.dumps(configs,indent=2)+"\n")
subprocess.run([sys.executable,str(ROOT/"summarize_memory.py"),str(campaign),str(to)],check=True)
print(len(rows),"/",len(json.loads(plan.read_text())["jobs"]))
