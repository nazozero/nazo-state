"""Check actual immutable Git objects, manifest, build inputs and Linux ELF segments."""
import argparse
import hashlib
import json
import struct
import subprocess
from pathlib import Path

def digest(data):
    return hashlib.sha256(data).hexdigest()

def git(root, *args):
    return subprocess.check_output(["git", "-C", str(root), *args])

def elf(path):
    data = path.read_bytes()
    assert data[:6] == b"\x7fELF\x02\x01"
    phoff = struct.unpack_from("<Q", data, 32)[0]
    size, count = struct.unpack_from("<HH", data, 54)
    loads = []
    for i in range(count):
        typ, flags, offset, va, _, length, _, _ = struct.unpack_from("<IIQQQQQQ", data, phoff + i*size)
        if typ == 1:
            loads.append(dict(offset=offset, va=va, flags=flags, size=length, sha256=digest(data[offset:offset+length])))
    return dict(path=str(path), bytes=len(data), sha256=digest(data), segments=loads)

p=argparse.ArgumentParser(description=__doc__)
p.add_argument("root",type=Path)
p.add_argument("f",type=Path)
p.add_argument("v",type=Path)
p.add_argument("service",type=Path)
args=p.parse_args()
r=args.root
head=git(r,"rev-parse","HEAD").decode().strip()
assert head=="ce9613752e4dcde5eaca050302e612e53300a7e2"
manifest="docs/convergence/source-manifest.json"
files=json.loads((r/manifest).read_bytes())["files"]
tracked=set(git(r,"ls-files","-z").decode().strip("\x00").split("\x00"))
assert tracked == set(files) | {manifest}
for path,rec in files.items():
    blob=git(r,"show",f"HEAD:{path}")
    assert blob==(r/path).read_bytes() and rec==dict(bytes=len(blob),sha256=digest(blob)),path
receipt=json.loads((r/"docs/convergence/integration-evidence/build.json").read_bytes())
for path,wanted in receipt["production_and_unit_test_inputs_sha256"].items():
    assert digest((r/path).read_bytes())==wanted,path
actual={name:elf(path) for name,path in vars(args).items() if name!="root"}
assert actual["f"]["sha256"]==receipt["release_elf_sha256"]
assert git(r,"status","--porcelain")==b""
out=dict(candidate=head,tree=git(r,"rev-parse","HEAD^{tree}").decode().strip(),
         parent=git(r,"rev-parse","HEAD^").decode().strip(),git_status="clean",
         manifest_sha256=digest((r/manifest).read_bytes()),files_verified=len(files),
         lock_sha256={str(p):digest((r/p).read_bytes()) for p in ["Cargo.lock","acceptance/Cargo.lock"]},
         f_inputs_verified=len(receipt["production_and_unit_test_inputs_sha256"]),
         cpu_arch="x86_64",actual_elf=actual)
print(json.dumps(out,indent=2))
