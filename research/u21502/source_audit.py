"""Compare the authenticated release's measured sources with final checked-out source."""
import difflib
import hashlib
import io
import json
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile
import zipfile

base, candidate, archive, ci, dest = map(Path,sys.argv[1:])
def digest(data):
    return hashlib.sha256(data).hexdigest()
assert digest(archive.read_bytes())=="bf48e30c43d89aea28f6ad50bdc821da80b7572c9f6fe055e1ffc953f089c6f6"
assert digest(ci.read_bytes())=="e0db096df93ce4f03404d4d471fefee1f145db15e5e536ec85ea98fc64c1ac6e"
result={"files":{},"binary_sections":{},"manifest":{},"ci":{}}
for tree in (base,candidate):
    result["manifest"][tree.name]=json.loads(subprocess.check_output(["python3","tools/source_manifest.py","check"],cwd=tree))
with tarfile.open(archive) as a:
    for e in a:
        if not e.isfile():continue
        name=e.name.removeprefix("./")
        p,rel=name.split("/",1)
        if p not in ("nazo-main5498","nazo-write-contract"):continue
        tree=base if p=="nazo-main5498" else candidate
        data=a.extractfile(e).read()
        if data.startswith(b"\x7fELF"):
            sections={}
            with tempfile.TemporaryDirectory() as td:
                binary=Path(td)/"probe"
                binary.write_bytes(data)
                for section in [".text",".rodata"]:
                    f=Path(td)/section
                    subprocess.run(["objcopy","--dump-section",section+"="+str(f),str(binary)],check=True)
                    sections[section]=digest(f.read_bytes())
            result["binary_sections"][p]=dict(elf=digest(data),sections=sections)
            continue
        f=tree/rel
        if not f.exists() and rel=="examples/reliability_probe.rs":f=candidate/rel
        final=f.read_bytes()
        entry=dict(measured=digest(data),final=digest(final),byte_equal=data==final)
        if data!=final:
            before=data.decode().splitlines();after=final.decode().splitlines()
            entry["source_diff"]=list(difflib.unified_diff(before,after,n=2,lineterm=""))
            if rel=="src/durable.rs":
                assert data.split(b"#[cfg(test)]")[0]==final.split(b"#[cfg(test)]")[0]
                entry["pre_test_module_identical"]=True
            elif rel=="examples/reliability_probe.rs":
                assert b"".join(data.split())==b"".join(final.split())
                entry["whitespace_stripped_equal"]=True
            else:raise ValueError(name)
        result["files"][name]=entry
with zipfile.ZipFile(ci) as z:
    assert z.testzip() is None
    for info in z.infolist():
        if info.is_dir():continue
        data=z.read(info)
        x=json.loads(data)
        result["ci"][info.filename]=dict(sha256=digest(data),top_keys=sorted(x) if isinstance(x,dict) else None)
dest.mkdir()
(dest/"source-audit.json").write_text(json.dumps(result,indent=2)+"\n")
