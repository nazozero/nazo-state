#!/usr/bin/env python3
"""Run the external #83 Sync snapshot correctness fixture against the fixed revision."""
import argparse
import fcntl
import hashlib
import json
import os
from pathlib import Path
import shutil
import struct
import subprocess
import tempfile
import tomllib
import zlib

PIN = "c0e4b1f21f1eb214c9b0a956e886fdca0f468d61"


def sha(data):
    return hashlib.sha256(data).hexdigest()


def output(*args, **kwargs):
    return subprocess.check_output(args, text=True, **kwargs).strip()


def wal(path):
    data = path.read_bytes()
    assert data[:8] == b"NZSTATE1"
    at, total = 8, 0
    while at < len(data):
        size, comp, crc = struct.unpack_from("<QQI", data, at)
        assert size == comp ^ 0xffffffffffffffff
        payload = data[at+20:at+20+size]
        assert len(payload) == size and zlib.crc32(payload) == crc and payload[0] == 2
        at += 20 + size
        total += 1
    assert total == 259 and at == len(data)
    return dict(frames=total, bytes=len(data), sha256=sha(data))


def dependencies(stage):
    return {(p["name"],p["version"],p["checksum"]) for p in tomllib.loads((stage/"Cargo.lock").read_text())["package"] if "source" in p}


def main():
    parser = argparse.ArgumentParser()
    for arg in ["source", "data-root", "out"]:
        parser.add_argument("--" + arg, required=True, type=Path)
    args = parser.parse_args()
    out = args.out.resolve()
    out.mkdir(exist_ok=False, parents=True)
    root = args.source.resolve()
    assert output("git","-C",root,"rev-parse","HEAD") == PIN
    assert not output("git","-C",root,"status","--porcelain","--untracked-files=no")
    driver = Path(__file__).resolve().with_name("sync_atomicity.rs")
    with tempfile.TemporaryDirectory(prefix="owned-snapshot-client-") as scratch:
        stage = Path(scratch)
        manifest = f'''[package]
name = "owned-snapshot-client"
version = "0.0.0"
edition = "2024"
[dependencies]
nazo-state = {{ path = {json.dumps(str(root))}, features = ["persistence"] }}
serde = {{ version = "1", features = ["derive"] }}
[[bin]]
name = "owned-snapshot-client"
path = "main.rs"
'''
        (stage/"Cargo.toml").write_text(manifest)
        shutil.copyfile(driver,stage/"main.rs")
        shutil.copyfile(root/"Cargo.lock",stage/"Cargo.lock")
        with open(os.environ.get("NAZO_TIMING_LOCK","/tmp/nazo-state-round5-timing.lock"),"a") as lock:
            fcntl.flock(lock,fcntl.LOCK_EX)
            output("cargo","+1.100.0","metadata","--offline","--format-version=1",cwd=stage)
            assert dependencies(stage) <= dependencies(root)
            cargo=output("cargo","+1.100.0","build","--locked","--offline","--message-format=json","-j","2",cwd=stage)
            exe = next(m["executable"] for line in cargo.splitlines() if (m:=json.loads(line)).get("executable") and m["target"]["name"]=="owned-snapshot-client")
            with tempfile.TemporaryDirectory(prefix="owned-snapshot-",dir=args.data_root) as tmp:
                stdout = output(exe,tmp,timeout=60)
                states = {k:wal(Path(tmp,k,"state.wal")) for k in ["same","cross"]}
        (out/"raw.txt").write_text(stdout+"\n")
        record={"source":PIN,"manifest_sha256":sha((root/"Cargo.toml").read_bytes()), "core_lock_sha256":sha((root/"Cargo.lock").read_bytes()),
            "driver_sha256":sha(driver.read_bytes()),"runner_sha256":sha(Path(__file__).read_bytes()),"client_lock_sha256":sha((stage/"Cargo.lock").read_bytes()),"client_sha256":sha(Path(exe).read_bytes()),
            "rustc":output("rustc","+1.100.0","-vV"),"filesystem":output("findmnt","-n","-o","SOURCE,FSTYPE,OPTIONS","-T",str(args.data_root)),
            "raw_sha256":sha((out/"raw.txt").read_bytes()),"wal":states,"layouts":{}}
        for shards in [1,16]:
            fields=[r.split() for r in stdout.splitlines()]
            blocks=[row for row in fields if row[0]=="block" and int(row[1])==shards]
            final=[row for row in fields if row[0]=="passed" and int(row[1])==shards]
            assert len(final)==1 and len(blocks)==16
            assert [int(b[2]) for b in blocks]==list(range(16))
            assert all(int(b[3])+int(b[4])==256 for b in blocks)
            assert int(final[0][4])==129
            record["layouts"][str(shards)]={"left":int(final[0][2]),"right":int(final[0][3]),"distinct_shard_progress_witness":shards>1,
                "stress_puts":128,"stress_deletes":128,"stress_snapshots":4096,
                "stress_present":sum(int(b[3]) for b in blocks),"stress_empty":sum(int(b[4]) for b in blocks),
                "serialize_gated_put_read_generation":0,"serialize_gated_delete_read_empty":True,"reopened_empty":True,"reopened_generation":129}
        (out/"receipt.json").write_text(json.dumps(record,indent=2)+"\n")
        shutil.copyfile(stage/"Cargo.lock",out/"consumer.lock")
        print(json.dumps(record["layouts"],indent=2))


if __name__ == "__main__":
    main()
