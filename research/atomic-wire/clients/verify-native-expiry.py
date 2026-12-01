#!/usr/bin/env python3
"""Bind the physical-expiry native receipt to decoded, checksummed WAL frames."""
import argparse
import importlib.util
import json
from pathlib import Path

q=Path(__file__).resolve().parent
spec=importlib.util.spec_from_file_location("ttl_tombstone",q/"ttl-tombstone.py")
m=importlib.util.module_from_spec(spec)
spec.loader.exec_module(m)
p=argparse.ArgumentParser()
p.add_argument("stdout",type=Path)
p.add_argument("wal",type=Path)
p.add_argument("elf",type=Path)
p.add_argument("out",type=Path)
a=p.parse_args()
info=json.loads(a.stdout.read_text())
raw=a.wal.read_bytes()
p0,at=m.decode_delete_frame(raw,info["before_delete"])
assert at==info["after_expired_delete"] and sorted(p0)==["expired","missing"]
p1,at=m.decode_delete_frame(raw,at)
assert at==info["after_live_delete"]==len(raw) and sorted(p1)==["live","missing"]
info.update(physical_native_no_background_sweep=True,expired_frame=p0,live_frame=p1,
            wal=m.c.full_wal(a.wal),fixture_elf=m.c.t.digest(a.elf))
m.c.old.out(a.out,info)

