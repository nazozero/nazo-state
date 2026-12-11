"""Capture one CI system runtime for all immutable benchmark ELF roles."""
import hashlib,json,os,platform,re,shutil,subprocess,time
from pathlib import Path
out=Path("runtime-artifact")
out.mkdir(exist_ok=False)
libs=out/"lib"
libs.mkdir()
def sha(p):
    with Path(p).open("rb") as f:return hashlib.file_digest(f,"sha256").hexdigest()
r=dict(schema="pr158-system-runtime-capture-r1",complete=False,product_executed=False,
       platform=dict(platform.uname()._asdict()),captured_unix=time.time(),
       workflow_sha=os.environ["GITHUB_SHA"],run_id=int(os.environ["GITHUB_RUN_ID"]),
       script_sha256=sha(__file__),files={},
       scope="A single current ubuntu-latest runtime is adopted equally by all original immutable main/head/candidate ELF files. It is not a claim of byte-identical libraries from the earlier compiler jobs.")
def save():(out/"manifest.json").write_text(json.dumps(r,indent=2,sort_keys=True)+"\n")
save()
try:
    r["ldd_version"]=subprocess.check_output(["ldd","--version"],text=True)
    assert re.search(r"\b2\.43\b",r["ldd_version"]),r["ldd_version"]
    listing=subprocess.check_output(["ldconfig","-p"],text=True)
    (out/"ldconfig.txt").write_text(listing)
    selected={}
    names=["libc.so.6","libm.so.6","libgcc_s.so.1","libpthread.so.0","libdl.so.2",
           "librt.so.1","libresolv.so.2","libnss_files.so.2","libnss_dns.so.2","libmvec.so.1"]
    for name in names:
        paths=[line.rsplit("=>",1)[1].strip() for line in listing.splitlines()
               if line.strip().startswith(name+" ") and "x86-64" in line]
        if not paths:
            assert name not in ("libc.so.6","libm.so.6","libgcc_s.so.1"),name
            continue
        selected[name]=Path(paths[0]).resolve()
    selected["ld-linux-x86-64.so.2"]=Path("/lib64/ld-linux-x86-64.so.2").resolve()
    for name,source in sorted(selected.items()):
        assert source.is_file()
        target=libs/name
        shutil.copyfile(source,target)
        target.chmod(0o755)
        assert sha(source)==sha(target)
        r["files"][name]=dict(source=str(source),relative_path="lib/"+name,
                              bytes=target.stat().st_size,sha256=sha(target))
    r["package_versions"]=subprocess.check_output(["dpkg-query","-W","libc6","libgcc-s1"],text=True)
    r["loader_version"]=subprocess.check_output([str((libs/"ld-linux-x86-64.so.2").resolve()),"--version"],text=True)
    r["complete"]=True
    save()
except BaseException as error:
    r["error"]=dict(type=type(error).__name__,message=str(error));save();raise
print(json.dumps(dict(complete=True,files=len(r["files"]),bytes=sum(x["bytes"] for x in r["files"].values()))))

