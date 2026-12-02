"""Verify exact Git inputs, frozen file hashes and the subset projection."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess

BASE = "726dd6b3df635eb7407cbf7cc44fd8f9c6a06f63"
PR_BASE = "8529bbace6ad1b7e3a16c861f1477c2ae316d866"
HEAD = "72ea102a234ff3d11a4771ef25be9a549d0eed10"
TESTED = "63c27c6d0ec4bc9d240355889f85066121b46ede"
EVIDENCE = "1756e09dbb55aa1af71165dbf1ad9f0662a22722"
BATCH = "22eaa49923faa7a34523a95a8ee98c4964da17a1"
SUBSET = "75dc6a2240a608556b527d9fc4fec6ce69036890"
PROD = ["src","crates","Cargo.toml","Cargo.lock"]
MANIFEST = "docs/convergence/source-manifest.json"
VERSIONS = {"direct_control":BASE, "pr_base":PR_BASE, "draft":HEAD, "measured_combination":TESTED,
            "engineering_evidence":EVIDENCE, "measured_batch":BATCH, "sweep_projection":SUBSET}


def git(*args, data=None):
    return subprocess.check_output(["git",*args],input=data)


def refs(sha,*paths):
    entries = git("ls-tree","-r","-z",sha,"--",*paths).split(b"\0")
    return {p.decode():m.decode().split()[2] for m,p in (v.split(b"\t",1) for v in entries if v)}


def rev(sha, path=None):
    return git("rev-parse",sha+("^"+"{tree}" if path is None else ":"+path)).decode().strip()


def blob(oid):
    return git("cat-file","blob",oid)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def make_receipt():
    versions = {k:refs(v) for k,v in VERSIONS.items()}
    production = {k:refs(v,*PROD) for k,v in VERSIONS.items()}
    def difference(a,b):
        return sorted(k for k in a.keys() | b.keys() if a.get(k)!=b.get(k))
    assert production["draft"] == production["measured_combination"] == production["engineering_evidence"]
    assert production["direct_control"] == production["pr_base"]
    assert difference(production["draft"],production["direct_control"]) == ["src/durable.rs","src/store.rs","src/store/batch.rs"]
    assert difference(production["draft"],production["measured_batch"]) == ["src/store.rs"]
    assert difference(production["direct_control"],production["sweep_projection"]) == ["src/store.rs"]
    assert production["sweep_projection"]["src/store.rs"] == production["draft"]["src/store.rs"]
    assert difference(versions["sweep_projection"],versions["direct_control"]) == [MANIFEST,"src/store.rs"]
    manifest_receipts={}
    # Engineering intermediate commits may carry the previous manifest. Verify
    # the actual frozen manifests of the baseline, PR, evidence and projection.
    for tag in ("direct_control","pr_base","draft","engineering_evidence","sweep_projection"):
        records=versions[tag]
        raw=blob(records[MANIFEST])
        files=json.loads(raw)["files"]
        mismatches=[]
        paths=set(records)-{MANIFEST}
        for path in sorted(paths | set(files)):
            data=blob(records[path]) if path in paths else None
            actual={"sha256":digest(data),"bytes":len(data)} if data is not None else None
            if actual != files.get(path):
                mismatches.append({"path":path,"expected":files.get(path),"actual":actual})
        if tag in ("draft","engineering_evidence","sweep_projection"):
            assert not mismatches,(tag,mismatches)
        manifest_receipts[tag]={"files_checked":len(paths),"files_declared":len(files),"sha256":digest(raw),
                                "blob":records[MANIFEST],"mismatches":mismatches}
    def parent(s):
        return [line[7:].decode() for line in git("cat-file","commit",s).split(b"\n\n",1)[0].splitlines() if line.startswith(b"parent ")]
    return {"commits":{k:dict(sha=v,parents=parent(v),tree=rev(v),
                       production={p:rev(v,p) for p in PROD},
                       acceptance_tree=rev(v,"acceptance"),rust_toolchain_blob=rev(v,"rust-toolchain.toml"))
                       for k,v in VERSIONS.items()},
            "control_to_draft_production":difference(production["direct_control"],production["draft"]),
            "pr_base_to_head":difference(versions["pr_base"], versions["draft"]),
            "source_manifests":manifest_receipts,"root_lock_sha256":digest(blob(rev(HEAD,"Cargo.lock"))),
            "sweep_rs_sha256":digest(blob(rev(SUBSET,"src/store.rs"))),
            "batch_file_blobs":{name:{p:production[name][p] for p in ("src/store.rs","src/store/batch.rs","src/durable.rs")}
                                for name in ("direct_control","draft","measured_batch","sweep_projection")}}


if __name__ == "__main__":
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--prefetch",action="store_true", help="populate a partial clone before hashing files")
    opts=parser.parse_args()
    if opts.prefetch:
        objects=set()
        for sha in (BASE,PR_BASE,HEAD,EVIDENCE,SUBSET):
            objects.update(refs(sha).values())
        objects=sorted(objects)
        for i in range(0,len(objects),100):
            git("fetch","-q","--no-tags","--filter=blob:none","--stdin","origin",
                data=("\n".join(objects[i:i+100])+"\n").encode())
    print(json.dumps(make_receipt(),indent=2))
