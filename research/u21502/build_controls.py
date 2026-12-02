"""Build external controls against an isolated, pinned release checkout; no production edits."""
import json
from pathlib import Path
import subprocess
import sys
candidate,out=map(lambda p:Path(p).resolve(),sys.argv[1:])
assert subprocess.check_output(["git","-C",candidate,"rev-parse","HEAD"],text=True).strip()=="ce422b49ea39d3f22c20fde72a5d0488d942d4a6"
assert "0ef1bc386059596dada8fb65b50425aab2ea637a" in subprocess.check_output(["rustc","-vV"],text=True)
sources=Path(__file__).resolve().parent
target=out/"target"
out.mkdir(parents=True,exist_ok=True)
result=subprocess.run(["cargo","build","--release","--locked","--workspace","--target-dir",target,"--message-format=json"],cwd=candidate,text=True,capture_output=True,check=True)
objects=[json.loads(line) for line in result.stdout.splitlines()]
lib=next(Path(f) for o in objects if o.get("target",{}).get("name")=="nazo_state" for f in o.get("filenames",[]) if f.endswith(".rlib"))
dirs=sorted({p.parent for p in target.rglob("*.rlib")}|{p.parent for p in target.rglob("lib*.so")})
subprocess.run(["rustc","--edition","2024","-C","opt-level=3","-C","codegen-units=1","-C","debuginfo=1",sources/"native.rs","--extern","nazo_state="+str(lib),
                *[item for d in dirs for item in ("-L","dependency="+str(d))],"-o",out/"native"],check=True)
for shim in ["hold","observe"]:
    subprocess.run(["cc","-O2","-Wall","-Wextra","-Werror","-shared","-fPIC",sources/(shim+".c"),"-o",out/(shim+".so")],check=True)
