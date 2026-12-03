#!/usr/bin/env python3
"""Independent libc sync diagnostics; no interposer is used by scored runs."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

exe=Path(sys.argv[1]).resolve()
data=Path(sys.argv[2]).resolve()
data.mkdir(parents=True,exist_ok=True)
with tempfile.TemporaryDirectory(dir=data) as temp:
    root=Path(temp)
    lib=root/"sync.so"
    subprocess.run(["cc","-Wall","-Wextra","-Werror","-std=c11","-shared","-fPIC",
                    Path(__file__).with_name("sync_probe.c"),"-o",lib],check=True)
    for arm,extra_sync in [(a,True) for a in ["default","rotate","snapshot","disabled","write"]] + [(a,False) for a in ["rotate","snapshot"]]:
        environment=dict(os.environ,LD_PRELOAD=str(lib))
        environment.pop("NAZO_BENCH_OS_ONLY",None)
        if not extra_sync:
            environment["NAZO_BENCH_OS_ONLY"]="1"
        p=subprocess.run([exe,arm,"rotate",root/(arm+str(extra_sync)),"9927","no"],capture_output=True,text=True,
                         env=environment,check=True)
        m={k:int(v) for k,v in (l.split("\t") for l in p.stdout.splitlines())}
        counters={}
        for line in p.stderr.splitlines():
            prefix,label,full,data_only=line.split()
            assert prefix=="sync_probe"
            counters[label]={"fsync":int(full),"fdatasync":int(data_only)}
        assert set(counters)=={"foreground","shard_worker","other"}
        assert sum(counters["foreground"].values())==0
        if arm=="write":
            assert m["writer_syscw"]>0 and sum(counters["other"].values())>0
        else:
            assert m["writer_syscw"]==0 and m["writer_wchar"]==0
        if not extra_sync:
            assert sum(counters["shard_worker"].values())==0, counters
        print(json.dumps({"arm":arm,"explicit_sync":extra_sync,"foreground_data_writes":m["writer_syscw"],
                          "foreground_data_bytes":m["writer_wchar"],"synchronization_calls":counters}))
