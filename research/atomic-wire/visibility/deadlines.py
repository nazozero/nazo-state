#!/usr/bin/env python3
"""DEL must count all or none of distinct keys with one absolute expiry."""
import argparse
import json
import os
from pathlib import Path
import tempfile
import time

from common import redis_client, t

KEYS = [("t%02d" % i).encode() for i in range(16)]
MISSING = b"unwritten"


def prime(r):
    # Identical absolute millisecond deadline removes per-call SET latency
    # from the expiry relation; a local loopback client shares the guest clock.
    at = time.time_ns() // 1_000_000 + 35
    with r.pipeline(transaction=False) as q:
        for k in KEYS:
            q.execute_command("SET", k, b"x", "PXAT", at)
        assert q.execute() == [True] * len(KEYS)
    return at


def until(at_ms):
    diff = at_ms / 1000 - time.time()
    if diff > 0:
        time.sleep(diff)


def exercise(r):
    rows = []
    for offset in [-10, 9, -3, 3, -1, 1, 0] * 3:
        at = prime(r)
        until(at + offset)
        before = time.time_ns()
        count = r.delete(*KEYS[::-1], KEYS[1], MISSING, KEYS[0])
        after = time.time_ns()
        assert count in [0, len(KEYS)], ("partial same-deadline count", count)
        assert r.mget(KEYS) == [None] * len(KEYS)
        rows.append(dict(offset_ms=offset,before_minus_deadline_us=(before-at*1_000_000)//1000,
                         after_minus_deadline_us=(after-at*1_000_000)//1000,count=count))
    assert {k["count"] for k in rows} == {0, len(KEYS)}
    at = prime(r)
    first = r.delete(KEYS[0])
    until(at + 5)
    rest = r.delete(*KEYS[1:])
    assert first+rest == 1, (first, rest)
    return dict(trials=rows, deliberately_split_count=first+rest)


if __name__ == "__main__":
    p=argparse.ArgumentParser()
    p.add_argument("--arm", choices=["redis","valkey","candidate"],required=True)
    p.add_argument("--mode", choices=["memory","sync"],default="memory")
    p.add_argument("--binary",type=Path)
    p.add_argument("--output",type=Path,required=True)
    a=p.parse_args()
    if a.binary: t.SERVERS[a.arm]=a.binary.resolve()
    if a.mode=="sync": assert a.arm=="candidate"
    os.sched_setaffinity(0,{t.CLIENT})
    with t.timing_lock(), tempfile.TemporaryDirectory() as tmp:
        with t.server(a.arm,a.mode,Path(tmp)) as (port,_):
            client=redis_client(port)
            result=exercise(client)
            client.close()
    result.update(arm=a.arm,mode=a.mode,elf=t.digest(t.SERVERS[a.arm]))
    with a.output.open("x") as out:
        json.dump(result,out,indent=2)
        out.write("\n")
