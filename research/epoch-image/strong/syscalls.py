import json, os, subprocess, sys, tempfile
from pathlib import Path
build=tempfile.TemporaryDirectory()
shim=str(Path(build.name)/"count.so")
subprocess.run(["cc","-std=c11","-Wall","-Wextra","-Werror","-O2","-shared","-fPIC",Path(__file__).with_name("count.c"),"-o",shim],check=True)
results=[]
for a in sys.argv[1:]:
    name, exe = a.split("=",1)
    for mode in ("write", "sync"):
        with tempfile.TemporaryDirectory() as scratch:
            d=Path(scratch)
            trace=d/"counts.json"
            subprocess.run([Path(exe).resolve(),mode,"write","throughput","1","64","64","123","1","no",d/"db"],
                           check=True,capture_output=True,text=True,env=dict(os.environ, LD_PRELOAD=shim,
                           COUNT_WAL=str(d/"db"/"state.wal"), COUNT_OUTPUT=str(trace)))
            counts=json.loads(trace.read_text())
            results.append({"arm":name,"mode":mode,"frames":1088,"counts":dict(counts)})
            assert counts['write']+counts['writev'] == 1+(2176 if name=='base' else 1088), counts
            assert counts["fdatasync"] == (2 if mode=="write" else 1088), counts
print(json.dumps(results,indent=2))
