#!/usr/bin/env python3
"""Run the witnessed public-store fault cases with real files and child SIGKILL."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import signal
import struct
import subprocess
import time
import zlib

a = argparse.ArgumentParser()
a.add_argument("binary", type=Path)
a.add_argument("fault", type=Path)
a.add_argument("out", type=Path)
p = a.parse_args()
p.out.mkdir()
root, elf, fault = p.out.resolve(), p.binary.resolve(), p.fault.resolve()
results = {}

def keep(name, **data):
    results[name] = data
    (root / "evidence.json").write_text(json.dumps(results, indent=2) + "\n")

def digest(data):
    return hashlib.sha256(data).hexdigest()

def call(dir, mode, *args):
    r = subprocess.run([elf, dir, mode, *map(str,args)], check=True,
                       text=True, capture_output=True, timeout=18)
    return json.loads(r.stdout) if r.stdout.strip() else None

def cloned(src, name):
    dst = root / name
    shutil.copytree(src, dst)
    return dst

def lane(dir, n):
    return dir / f"lane-{n}" / "state.wal"

def checked_frames(path, partial=False):
    data = path.read_bytes()
    assert data[:8] == b"NZSTATE1"
    pos, frames = 8, []
    while pos + 20 <= len(data):
        size, inverse, crc = struct.unpack_from("<QQI", data, pos)
        assert (size ^ inverse) == (1 << 64)-1
        end = pos + 20 + size
        if end > len(data):
            break
        payload = data[pos+20:end]
        assert zlib.crc32(payload) == crc, f"{path}: CRC at {pos}"
        frames.append((pos,end,payload))
        pos = end
    assert partial or pos == len(data)
    return data, frames, len(data)-pos

def captures(dir, partial_lane=None):
    result = []
    for i in range(4):
        data,frames,partial = checked_frames(lane(dir,i), i==partial_lane)
        hdr=frames[0][2]
        assert hdr[:8] == b"\0NZPLN02" and len(hdr)==48
        assert struct.unpack_from("<Q",hdr,24)[0]==i
        prev = struct.unpack_from("<Q",hdr,32)[0]
        row=dict(sha256=digest(data), bytes=len(data), base=prev, partial=partial, records=[])
        for start,end,body in frames[1:]:
            *prior,seq=struct.unpack("<5Q",body[-40:])
            assert prior[i] == prev and all(x<seq for x in prior)
            row["records"].append(dict(seq=seq,prior=prior,start=start,end=end))
            prev=seq
        result.append(row)
    return result

def cutoff(dir):
    _,frames,_=checked_frames(dir/"state.wal")
    assert len(frames)==1 and frames[0][2][:8]==b"\0NZPRT02"
    return struct.unpack_from("<Q",frames[0][2],32)[0]

def fail(name, dir, message):
    result=call(dir,"read")
    keep(name, result=result)
    assert result["ok"] is False and result["decoded"]==0 and result["kind"]=="InvalidData", result
    assert message in result["error"], result

def accepted(dir, expected, extra=100):
    r=call(dir,"read",extra)
    assert r["ok"] and r["values"]==expected, r
    return r

def owned_kill(dir, point, phase, marker):
    env=dict(os.environ, LD_PRELOAD=str(fault), NAZO_WITNESS_POINT=point,
             NAZO_WITNESS_ARMED=str(dir/"audit-armed"), NAZO_WITNESS_EVENT=str(dir/"audit-event"))
    proc=subprocess.Popen([elf,dir,phase], env=env, text=True,
                          stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    try:
        until=time.monotonic()+15
        marker=dir/marker
        while not marker.is_file() or marker.stat().st_size==0:
            if proc.poll() is not None or time.monotonic()>=until:
                raise RuntimeError(f"failed before {marker.name}")
            time.sleep(.002)
    finally:
        if proc.poll() is None:
            proc.kill()
        log,error=proc.communicate(timeout=5)
        if proc.returncode!=-signal.SIGKILL:
            raise RuntimeError((proc.returncode,log,error))
    return dict(signal="SIGKILL", event=(dir/"audit-event").read_text())

def trim(dir, i, end):
    wal=lane(dir,i)
    wal.write_bytes(wal.read_bytes()[:end])

keep("identity", elf_sha256=digest(elf.read_bytes()), fault_elf_sha256=digest(fault.read_bytes()),
     kernel=os.uname().release)

gap = root / "gap"
gap.mkdir()
detail = owned_kill(gap,"partial","gap","audit-ack")
key=int((gap/"audit-key").read_text())
partial = captures(gap, 0)
assert partial[0]["partial"] > 20 and partial[0]["records"]==[]
assert len(partial[1]["records"])==1
assert partial[1]["records"][0]["seq"]==2 and partial[1]["records"][0]["prior"][0]==0
r=accepted(gap,[None,None,None,None,55],key)
assert captures(gap)[0]["bytes"]==partial[0]["bytes"]-partial[0]["partial"]
keep("gap_ack_survives", **detail, independent_key=key, before=partial, recovered=r)

base=root/"before"
base.mkdir()
call(base,"prefix")
assert cutoff(base)==1
pair=cloned(base,"pair")
ack=call(pair,"pair")
good=captures(pair)
a0=good[0]["records"][-1]
b1=good[1]["records"][-1]
assert b1["prior"][0]==a0["seq"]==2 and b1["seq"]==3
keep("dependency", ack=ack, lanes=good, result=accepted(pair,[10,11,None,70,None]))

for label,end in [("truncated_ack",a0["start"]),("incomplete_ack",a0["start"]+25)]:
    broken=cloned(pair,label)
    trim(broken,0,end)
    fail(label,broken,"missing durable predecessor")
for label,at in [("bad_payload_crc",a0["start"]+20),("bad_witness_crc",a0["end"]-1)]:
    broken=cloned(pair,label)
    wal=lane(broken,0)
    blob=bytearray(wal.read_bytes())
    blob[at] ^= 1
    wal.write_bytes(blob)
    fail(label,broken,"journal frame checksum mismatch")
old=cloned(pair,"old_lane")
shutil.copyfile(lane(base,0),lane(old,0))
fail("valid_older_lane",old,"missing durable predecessor")

joint=cloned(pair,"joint")
for i in (0,1):
    shutil.copyfile(lane(base,i),lane(joint,i))
r=accepted(joint,[None,None,None,70,None])
keep("joint_tail_loss_unobservable", recovered=r, checkpoint=cutoff(joint),
     lanes_equal_to_before=all(lane(base,i).read_bytes()==lane(joint,i).read_bytes() for i in range(4)))

# Both histories are real public API output with the same inherited identity.
fork=cloned(joint,"fork")
r=call(fork,"refork")
fresh=captures(fork)
assert fresh[0]["records"][-1]["seq"]==a0["seq"]
assert fresh[1]["records"][-1]["prior"][0]==a0["seq"]
assert digest(lane(fork,0).read_bytes()) != digest(lane(pair,0).read_bytes())
shutil.copyfile(lane(pair,0),lane(fork,0))
keep("valid_old_file_after_joint_loss", refork_acks=r,
     recovered=accepted(fork,[10,41,None,70,None]), reused_seq=a0["seq"])

two=cloned(base,"two_lane_zero")
call(two,"two")
both=cloned(pair,"duplicate_global")
shutil.copyfile(lane(two,0),lane(both,0))
spliced=captures(both)
assert spliced[0]["records"][-1]["seq"]==spliced[1]["records"][-1]["seq"]==3
r=call(both,"read")
keep("duplicate_global_during_merge", lanes=spliced, result=r)
assert not r["ok"] and "duplicate or unordered" in r["error"] and r["decoded"]>0, r

intermediate=cloned(base,"middle")
call(intermediate,"middle")
wal=lane(intermediate,0)
data,frames,_=checked_frames(wal)
assert len(frames)==4
start,end,_=frames[2]
wal.write_bytes(data[:start]+data[end:])
checked_frames(wal)
fail("complete_middle_removed",intermediate,"broken local journal sequence link")

restart=cloned(pair,"restart")
call(restart,"resume")
continued=captures(restart)
later=continued[0]["records"][-1]
assert later["seq"]>b1["seq"] and later["prior"][1]==b1["seq"]
keep("recovered_frontier_used", lanes=continued, recovered=accepted(restart,[10,11,12,70,None]))
trim(restart,1,b1["start"])
fail("lost_ack_after_restart",restart,"missing durable predecessor")

cut=cloned(base,"cut")
c=owned_kill(cut,"checkpoint","cut","audit-event")
checkpoint=cutoff(cut)
mixed=captures(cut)
assert checkpoint==4 and [r["base"] for r in mixed]==[4,1,1,1]
assert mixed[0]["records"]==[] and mixed[1]["records"][-1]["seq"]==3
keep("mixed_checkpoint_kill", **c, cutoff=checkpoint, lanes=mixed,
     recovered=accepted(cut,[10,11,None,71,None]))
covered=cloned(cut,"covered")
trim(covered,1,mixed[1]["records"][-1]["start"])
keep("cutoff_covers_old_physical_tail", recovered=accepted(covered,[10,11,None,71,None]))

stale=cloned(cut,"stale_control")
shutil.copyfile(base/"state.wal",stale/"state.wal")
fail("older_control_after_lane_reset",stale,"control is older than a cleared lane")

call(cut,"cut_resume")
out=captures(cut)
source=out[0]["records"][-1]
dependent=out[1]["records"][-1]
assert source["seq"]==5 and source["prior"][0]==source["prior"][1]==checkpoint
assert dependent["seq"]==6 and dependent["prior"][0]==source["seq"]
assert dependent["prior"][1]==3   # physical, not snapshot, local predecessor
keep("checkpoint_frontier_used_after_restart", lanes=out,
     recovered=accepted(cut,[10,13,12,71,None]))
trim(cut,0,source["start"])
fail("post_checkpoint_dependency_lost",cut,"missing durable predecessor")
print(f"{len(results)-1} proof cases passed")
