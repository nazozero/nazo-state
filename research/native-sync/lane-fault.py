#!/usr/bin/env python3
from pathlib import Path
import hashlib
import json
import os
import subprocess
import sys
import time


def sha(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


test, shim, area = (Path(v).resolve() for v in sys.argv[1:])
area.mkdir()
receipt = dict(elf_sha256=sha(test),shim_sha256=sha(shim),runner_sha256=sha(__file__),cases=[])
for phase,expected in (("partial","0 0"), ("eio","1 1"), ("ack","1 1"), ("dependency","1 2"), ("root","1 1"), ("lane2","1 1")):
    db=area/phase
    mode=dict(os.environ,LD_PRELOAD=str(shim),NAZO_LANE_FAULT_DIR=str(db),NAZO_LANE_FAULT_PHASE=phase)
    writer=subprocess.Popen([test,db,phase],env=mode,stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True)
    try:
        end=time.monotonic()+15
        event=db/"event"
        while not event.is_file() or not event.read_bytes():
            assert writer.poll() is None and time.monotonic()<end, (phase,writer.poll())
            time.sleep(.01)
        if phase!="eio":
            writer.kill()
        stdout,stderr=writer.communicate(timeout=15)
        assert not stderr and writer.returncode==(0 if phase=="eio" else -9), (phase,stdout,stderr)
        if phase=="eio":
            assert stdout.strip()=="EIO fail-stop"
        old=[(db/f"lane-{i}/state.wal").stat().st_size for i in range(4)]
        reopened=subprocess.run([test,db,"read"],capture_output=True,text=True,check=True,timeout=15)
        assert reopened.stdout.strip()==expected and not reopened.stderr
        new=[(db/f"lane-{i}/state.wal").stat().st_size for i in range(4)]
        if phase=="partial":
            assert sum(new)<sum(old)
        outcome=dict(phase=phase,recovered=reopened.stdout.strip(),status=writer.returncode,
                     before_bytes=old,after_bytes=new,event=event.read_text().strip(),
                     actual_key_groups=list(map(int,(db/"pair").read_text().split()[2:])))
        receipt["cases"].append(outcome)
    finally:
        if writer.poll() is None:
            writer.kill()
            writer.communicate()
(area/"receipt.json").write_text(json.dumps(receipt,indent=2)+"\n")

