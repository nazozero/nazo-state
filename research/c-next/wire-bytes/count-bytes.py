#!/usr/bin/env python3
"""Separate counted control for real WAL bytes, writes and sync requests."""
import importlib.util
import json
import os
from pathlib import Path
import shutil
import tempfile

root=Path(__file__).resolve().parent
def module(name,path):
    p=importlib.util.spec_from_file_location(name,path)
    m=importlib.util.module_from_spec(p)
    p.loader.exec_module(m)
    return m
wire=module("wire_bytes",root/"wire-bytes.py")
probe=module("wire_probe",root.parent/"nazo-next-sync/sync-next.py")
old=wire.old
row=dict(mode="sync",work="replace",value=4096,clients=4,key_count=1024,depth=1,pass_name="throughput",ops=768)
records={}
os.sched_setaffinity(0,{old.CPUS[-1]})
with old.lock(), tempfile.TemporaryDirectory(dir=root/"data") as path:
    area=Path(path)
    for arm in ("vec","bytes"):
        data=area/arm
        shutil.copytree(root/"seed-4096",data)
        receipt=area/f"{arm}.receipt"
        env=os.environ.copy()
        env.pop("NAZO_WIRE_BYTES",None)
        if arm=="vec":
            env["NAZO_WIRE_BYTES"]="legacy"
        env.update(LD_PRELOAD=str(probe.PROBE),NAZO_SYNC_DIAGNOSTIC=str(receipt))
        with probe.receipt_file(receipt) as trace:
            with wire.nazo("nazo",str(wire.STUDY),old.CPUS[0],128,data,True,env) as (addr,p):
                probe.begin(trace,probe.wal_fd(p.pid))
                stats,wanted=old.measure(addr,p.pid,row,wire.keys(1024),b"v"*4096)
                counts=probe.stop(trace)
                old.verify(addr,wanted,wanted)
        assert stats["completed"]==768
        assert counts["wal_sync"]["calls"]==768 and counts["wal_sync"]["fail"]==0
        assert counts["wal_write"]["calls"]==1536
        records[arm]=dict(calls=counts,ops=stats["completed"],elf_sha256=wire.sha(wire.STUDY))
    assert records["vec"]["calls"]["wal_write"]["bytes"]==records["bytes"]["calls"]["wal_write"]["bytes"]
print(json.dumps(records,indent=2))

