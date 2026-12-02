#!/usr/bin/env python3
"""Offline final audit: immutable blobs, event causality, and retained WAL images.

No candidate builds, benchmark execution, or fault reruns. Optional artifacts are
read in place. This verifies receipts, not independent experimental authorship.
"""
import argparse
import hashlib
import io
import json
from pathlib import Path
import struct
import subprocess
import tarfile
import zipfile
import zlib

ROOT = Path(__file__).resolve().parents[2]
FROZEN = "3c439011f05ada6fac7a11abcede1ac4f17c712d"
EVIDENCE = "fe836dc19fd18530ec070e8b8954ff755b4ee3fa"
BASE = "5498d2ee9c779de99644a19342225681ce82d7e4"
PREFIX = "research/reliability-acceptance-92/"


def git(*args):
    return subprocess.check_output(["git", *args], cwd=ROOT)


def sha(data):
    return hashlib.sha256(data).hexdigest()


def tree(ref):
    with tarfile.open(fileobj=io.BytesIO(git("archive", ref))) as t:
        return {m.name: t.extractfile(m).read() for m in t if m.isfile()}


def causal(case):
    events = sorted(case["events"], key=lambda e: e["ns"])
    def one(name):
        found = [e for e in events if e["event"] == name]
        assert len(found) == 1, name
        return found[0]
    held, released, ready = one("held"), one("released"), one("ready")
    assert held["tid"] == released["tid"] and held["ns"] < released["ns"]
    assert len({one(f"key{i}")["extra"] for i in range(3)}) == 3
    waits = [e for e in events if e["event"].endswith("-kernel-wait")]
    for wait in waits:
        label = wait["event"].removesuffix("-kernel-wait")
        start, done = one(label + "-start"), one(label + "-done")
        assert start["tid"] == wait["tid"] == done["tid"]
        assert held["ns"] < start["ns"] <= wait["ns"] < released["ns"] < done["ns"]
        fields = wait["syscall"].split()
        assert fields[0] == "202" and (int(fields[2], 0) & 127) in (0, 9)
    assert waits and case["passed"] and case["reopen_exit"] == 0
    for end in [e for e in events if e["event"].endswith("barrier-done") or e["event"].startswith("barrier") and e["event"].endswith("-done")]:
        start = one(end["event"].removesuffix("-done") + "-start")
        calls = [e for e in events if e["event"] == "fdatasync-return" and e["tid"] == end["tid"]]
        assert len(calls) == 1 and calls[0]["result"] == 0
        assert start["value"] == end["value"] and start["ns"] < calls[0]["ns"] < end["ns"]
    name = case["case"]
    if name.endswith("before-publish"):
        read = one("read-done")
        assert (read["value"], read["extra"]) == (2, 2)
        assert held["ns"] < one("cold-done")["ns"] < released["ns"] < one("put1-done")["ns"]
        if case["contract"] == "sync":
            synced = one("fdatasync-return")
            assert synced["result"] == 0 and synced["ns"] < min(read["ns"], one("put1-done")["ns"])
    if name == "fixed-completed-prefix":
        captures = [e for e in events if e["event"] == "capture"]
        assert captures[0]["value"] == ready["value"] < captures[1]["value"]
        assert captures[0]["ns"] < released["ns"] < one("put1-done")["ns"] < captures[1]["ns"]
        assert one("barrier2-done")["value"] == ready["value"]
    if "checkpoint" in name:
        checkpoint = one("checkpoint-done")
        assert checkpoint["extra"] != ready["extra"]
        assert one("directory-fsync-return")["ns"] < checkpoint["ns"]
        labels = ["oldbarrier", "barrierfinal"]
        if name == "checkpoint-before-barrier":
            labels.append("barrier1")
        for label in labels:
            done = one(label + "-done")
            call = next(e for e in events if e["event"] == "fdatasync-return" and e["tid"] == done["tid"])
            assert call["inode"] == checkpoint["extra"]
            assert one("directory-fsync-return")["ns"] < call["ns"]
        assert one("oldbarrier-done")["value"] == ready["value"] < one("barrierfinal-done")["value"]
    return {"case": name, "events": len(events), "observed_kernel_waits": len(waits), "passed": True}


def decode_fixture(data):
    """NZSTATE1 + Postcard Vec<Operation<u64, Vec<u8>>>; fixture has no TTL."""
    assert data[:8] == b"NZSTATE1"
    offset, frames, state = 8, 0, {}
    while offset < len(data):
        length, inverse, crc = struct.unpack_from("<QQI", data, offset)
        assert length ^ inverse == (1 << 64) - 1
        payload = data[offset + 20:offset + 20 + length]
        assert len(payload) == length and zlib.crc32(payload) == crc
        pos = 0
        def number():
            nonlocal pos
            value = shift = 0
            while True:
                b = payload[pos]; pos += 1
                value |= (b & 127) << shift
                if b < 128:
                    return value
                shift += 7
                assert shift < 70
        for _ in range(number()):
            variant, key = number(), number()
            if variant == 0:
                size = number()
                value = payload[pos:pos + size]; pos += size
                assert len(value) == size and number() == 0  # None deadline
                state[key] = value
            else:
                assert variant == 1
                state.pop(key, None)
        assert pos == len(payload)
        offset += 20 + length; frames += 1
    assert offset == len(data)
    return frames, state


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--controls", type=Path)
    p.add_argument("--ci", type=Path)
    p.add_argument("--output", type=Path, required=True)
    a = p.parse_args()
    frozen, evidence, base = tree(FROZEN), tree(EVIDENCE), tree(BASE)
    manifest = json.loads(frozen["docs/convergence/source-manifest.json"])["files"]
    for path, expected in manifest.items():
        assert (sha(frozen[path]), len(frozen[path])) == (expected["sha256"], expected["bytes"]), path
    changed = [x for x in frozen if x.startswith("src/") and frozen[x] != base.get(x)]
    assert set(changed) == {"src/commit.rs", "src/durable.rs", "src/journal.rs", "src/lib.rs"}
    scope = [x for x in frozen if x.startswith(("src/", "crates/", "acceptance/")) or x in ("Cargo.toml", "Cargo.lock", "rust-toolchain.toml")]
    for path in scope:
        working = (ROOT / path).read_bytes()
        assert frozen[path] == evidence[path], path
        # Preserve binary fixtures byte-for-byte; text worktrees may use CRLF.
        assert frozen[path] in (working, working.replace(b"\r\n", b"\n")), path
    controls = json.loads(evidence[PREFIX + "results/controls.json"])
    result = {"candidate": FROZEN, "evidence": EVIDENCE, "verified_frozen_files": len(manifest),
              "production_scope_unchanged": len(scope), "changed_native_files_vs_main": sorted(changed),
              "root_lock_sha256": sha(frozen["Cargo.lock"]), "controls": [causal(c) for c in controls["cases"]],
              "kind": "offline evidence and source audit; no new experiment; same historical author context"}
    if a.controls:
        assert sha(a.controls.read_bytes()) == "4af447492bf4546948b8a79d4b0afa8c418db6276c9af4c4ceb7b65c9d3e86c6"
        with tarfile.open(a.controls) as t:
            assert sha(t.extractfile("accept92-control/target/release/reliability-control").read()) == controls["binary_sha256"]
            assert sha(t.extractfile("accept92-control/hold.so").read()) == controls["probe_sha256"]
            images = []
            for case in controls["cases"]:
                root = "accept92-controls-run3/" + case["case"] + "/"
                data = t.extractfile(root + "original/state.wal").read()
                assert sha(data) == case["wal_sha256_before_reopen"]
                assert data == t.extractfile(root + "reopen-copy/state.wal").read()
                frames, state = decode_fixture(data)
                for key in case["keys"][:2]:
                    assert state[key["value"]] == bytes([case["expected"]]) * 64
                assert state[case["keys"][2]["value"]] == bytes([9]) * 64
                images.append({"case": case["case"], "frames": frames, "bytes": len(data), "sha256": sha(data), "state_verified": True})
        result["retained_archive"] = {"sha256": sha(a.controls.read_bytes()), "images": images}
    if a.ci:
        assert sha(a.ci.read_bytes()) == "84244c30a3593489c0efa3e636cd688e1bab063b809de74d1e189ea5afad92e2"
        with zipfile.ZipFile(a.ci) as z:
            prefix = "accept92-ci-46860268837/"
            run = json.loads(z.read(prefix + "run.json"))
            faults = json.loads(z.read(prefix + "write-faults.json"))
            resp = json.loads(z.read(prefix + "write-service.json"))
            assert run["headSha"] == EVIDENCE and run["conclusion"] == "success"
            assert len(faults["cases"]) == 19 and all(c["passed"] for c in faults["cases"])
            assert len(resp) == 5 and all(c["passed"] for c in resp)
        result["inherited_ci"] = {"run": run["databaseId"], "head": EVIDENCE, "conclusion": "success", "fault_receipts": 19, "resp_receipts": 5, "archive_sha256": sha(a.ci.read_bytes())}
    a.output.parent.mkdir(parents=True, exist_ok=True)
    a.output.write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8", newline="\n")
    print(json.dumps({"passed": True, "frozen_files": len(manifest), "controls_audited": len(result["controls"]), "archive_checked": bool(a.controls), "ci_checked": bool(a.ci)}))


if __name__ == "__main__":
    main()
