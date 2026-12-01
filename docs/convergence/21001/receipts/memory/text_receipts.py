"""Capture actual linked .text SHA-256 without modifying the measured ELFs."""
import argparse, hashlib, json, subprocess, tempfile
from pathlib import Path
p=argparse.ArgumentParser()
p.add_argument("out",type=Path)
args=p.parse_args()
plan=json.loads((args.out/"plan.json").read_bytes())
results={}
with tempfile.TemporaryDirectory() as d:
    work=Path(d)
    for arm,src in plan["sources"].items():
        for name,identity in src["elfs"].items():
            elf=Path(identity["elf"])
            raw=work/"text"
            copy=work/"copied"
            subprocess.run(["objcopy","--dump-section",".text="+str(raw),str(elf),str(copy)],check=True)
            digest=lambda path:hashlib.sha256(path.read_bytes()).hexdigest()
            assert digest(elf)==identity["sha256"]
            assert raw.stat().st_size==identity["text_bytes"]
            results[f"{arm}-{name}"]={"source":src["source"],"elf_sha256":digest(elf),"file_bytes":elf.stat().st_size,
                                     "text_bytes":raw.stat().st_size,"text_sha256":digest(raw)}
(args.out/"text-receipts.json").write_text(json.dumps(results,indent=2)+"\n")
