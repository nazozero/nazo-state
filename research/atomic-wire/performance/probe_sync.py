#!/usr/bin/env python3
"""Count real userspace fsync/fdatasync calls in an isolated, untimed ACK window."""
import argparse
import fcntl
import json
import os
from pathlib import Path
import signal
import struct
import tempfile
import time

from fixtures import ROOT, BINARIES, Peer, apply, check_state, keys_for, prefill, server

CELLS = ("mset2", "set2_split", "del2", "del2_split")
LOCK = "/tmp/nazo-state-round5-timing.lock"


def read_count(path):
    deadline = time.monotonic() + 5
    while time.monotonic() < deadline:
        try:
            data = path.read_bytes()
        except FileNotFoundError:
            data = b""
        if len(data) == 24:
            return struct.unpack("=QQQ", data)
        time.sleep(0.001)
    raise RuntimeError(f"missing counter receipt {path}")


def probe(arm, cell, rep):
    groups = [keys_for(i) for i in range(16)]
    kind = "nazo" if arm in ("baseline", "candidate") else arm
    contract = "Sync-before-publish" if kind == "nazo" else "AOF appendfsync always"
    state = "deleted" if cell in ("del2", "del2_split") else "changed"
    with tempfile.TemporaryDirectory(dir=ROOT/"run-sync") as directory:
        marker = Path(directory) / "counter.bin"
        env = dict(os.environ, NAZO_ATOMIC_SYNC_RECEIPT=str(marker), LD_PRELOAD=str(ROOT/"sync_count.so"))
        with server(kind, str(BINARIES[arm]), 4, directory=directory, sync=True, env=env) as (addr, process), Peer(addr) as peer:
            effective = {}
            if kind != "nazo":
                for key, expected in (("appendonly", "yes"), ("appendfsync", "always"), ("io-threads", "1"),
                                      ("auto-aof-rewrite-percentage", "0")):
                    assert peer.call(b"CONFIG", b"GET", key.encode()) == [key.encode(), expected.encode()]
                    effective[key] = expected
            # Include real durable prefill before measuring, and exclude startup, prefill and shutdown.
            prefill(peer, groups)
            check_state(peer, groups, "initial")
            process.send_signal(signal.SIGRTMIN + 6)
            assert read_count(marker) == (0, 0, 0)
            # Remove the start receipt so the finish uses a distinct file creation signal.
            marker.unlink()
            acks = apply(peer, groups, cell)
            process.send_signal(signal.SIGRTMIN + 7)
            data_calls, meta_calls, sync_errors = read_count(marker)
            check_state(peer, groups, state)
        with server(kind, str(BINARIES[arm]), 4, directory=directory, sync=True) as (addr, _), Peer(addr) as peer:
            check_state(peer, groups, state)
    return dict(arm=arm, cell=cell, rep=rep, contract=contract, effective=effective,
                affected_keys=32, verified_after_reopen=32, acks=acks, fdatasync_calls=data_calls, fsync_calls=meta_calls,
                sync_errors=sync_errors)


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--upstream-only", action="store_true")
    args = p.parse_args()
    arms = ["redis", "valkey"] if args.upstream_only else ["candidate", "redis", "valkey"]
    (ROOT/"run-sync").mkdir(exist_ok=True)
    with open(LOCK, "a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        for rep in range(1, 2 if args.upstream_only else 4):
            for cell in CELLS:
                for arm in arms:
                    print(json.dumps(probe(arm, cell, rep), sort_keys=True), flush=True)


if __name__ == "__main__":
    main()



