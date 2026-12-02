#!/usr/bin/env python3
"""Access bucket geometry only in an instrumented copy of the exact source."""
import argparse
import fcntl
import hashlib
import json
import os
from pathlib import Path
import subprocess

MATRIX = (
    ("service_vec", 208192, 64, False),
    ("service_box", 208192, 64, False),
    ("native_vec", 208192, 64, True),
    ("native_box", 208192, 64, True),
    ("native_inline", 208192, 64, True),
    ("native_vec", 8192, 64, True),
    ("native_vec", 225000, 64, True),
    ("native_vec", 229376, 64, True),
    ("native_vec", 240000, 64, True),
    ("native_vec", 524288, 64, True),
)


def main():
    p = argparse.ArgumentParser()
    p.add_argument("test_bin", type=Path)
    args = p.parse_args()
    test = args.test_bin.resolve(strict=True)
    with test.open("rb") as binary:
        digest = hashlib.file_digest(binary, "sha256").hexdigest()
    with open("/tmp/nazo-state-round5-timing.lock", "a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        for rep in range(1, 4):
            for name, n, shards, reserve in MATRIX:
                env = dict(os.environ, LAYOUT_TYPE=name, LAYOUT_KEYS=str(n), LAYOUT_SHARDS=str(shards), LAYOUT_RESERVE=str(int(reserve)))
                result = subprocess.check_output(["taskset", "-c", "4-8", str(test), "--exact",
                    "store::layout_probe::native_and_service_bucket_layout", "--nocapture"], env=env, text=True)
                assert "1 passed; 0 failed" in result
                lines = [s.split(",") for s in result.splitlines() if s.split(",")[0] in ("layout","rss_pss","buckets")]
                k, v, instant, optional_instant, record, alignment, shard = map(int, lines[0][1:])
                scope = {r[1]: dict(rss_kib=int(r[2]),pss_kib=int(r[3])) for r in lines if r[0]=="rss_pss"}
                live, buckets, active_shards, slot_bytes, ctrl_bytes, empty, wall = map(int, lines[-1][1:])
                assert live==n and empty==buckets-live and len(scope)==3 and slot_bytes==buckets*record
                print(json.dumps(dict(rep=rep, case=name, keys=n, shards=shards, reserved=reserve, elf=digest,
                    sizeof_key=k, sizeof_value=v, sizeof_instant=instant, sizeof_optional_instant=optional_instant,
                    sizeof_record=record, align_record=alignment, sizeof_shard=shard,
                    buckets=buckets, empty_buckets=empty, active_shards=active_shards,
                    slots_requested_bytes=slot_bytes, ctrl_requested_bytes=ctrl_bytes, exposures=scope,
                    construction_and_fill_wall_ns=wall)), flush=True)


if __name__=="__main__":
    main()
