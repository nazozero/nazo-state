#!/usr/bin/env python3
"""Visibility oracle for MSET / DEL versus a separate connection's ordered MGET."""
import argparse
import collections
from concurrent.futures import ThreadPoolExecutor
import json
import os
from pathlib import Path
import tempfile
from threading import Barrier, Event
import time

from common import redis_client, t

KEYS = [b"", b"ordered\0one", b"\xff\r\ntwo", b"last"]
MISSING = b"never set"
ORDER = [KEYS[3], KEYS[0], MISSING, KEYS[1], KEYS[3], KEYS[2]]


def generation(values):
    first = values[0]
    if values != [first, first, None, first, first, first]:
        raise AssertionError("partial multi-key state")
    if first is None:
        return 0
    assert len(first) == 3 and first[:1] == b"G"
    return int.from_bytes(first[1:], "big")


def read_generation(client):
    return generation(client.mget(ORDER))


def assert_partial(client):
    try:
        read_generation(client)
    except AssertionError as exc:
        assert str(exc) == "partial multi-key state"
    else:
        raise AssertionError("split write escaped the visibility oracle")


def check(port, cycles):
    w = redis_client(port)
    verifier = redis_client(port)
    # An intentionally non-atomic writer must be detected in both directions.
    w.delete(*KEYS)
    w.set(KEYS[0], b"G\0\1")
    assert_partial(verifier)
    w.mset(dict.fromkeys(KEYS, b"G\0\1"))
    w.delete(KEYS[0])
    assert_partial(verifier)
    w.delete(*KEYS)
    ready = Barrier(3, timeout=10)
    stop = Event()

    def reader():
        client = redis_client(port)
        counts = collections.Counter()
        try:
            assert read_generation(client) == 0
            ready.wait()
            while not stop.is_set():
                number = read_generation(client)
                assert 0 <= number <= cycles
                counts[number] += 1
        finally:
            client.close()
        assert counts[0] and len(counts) >= 3, "insufficient observed generations"
        return dict(reads=sum(counts.values()), absent=counts[0], live_generations=len(counts)-1)

    with ThreadPoolExecutor(max_workers=2) as pool:
        readers = [pool.submit(reader) for _ in range(2)]
        try:
            ready.wait()
            for i in range(1, cycles+1):
                val = b"G" + i.to_bytes(2, "big")
                args = [KEYS[0], b"superseded"]
                for k in KEYS[::-1]:
                    args.extend([k, val])
                assert w.execute_command("MSET", *args)
                if i % 17 == 0:
                    time.sleep(.0005)
                assert w.delete(KEYS[2], MISSING, KEYS[0], *KEYS) == len(KEYS)
                if i % 17 == 0:
                    time.sleep(.0005)
        finally:
            stop.set()
        observations = [f.result(timeout=15) for f in readers]
    assert read_generation(verifier) == 0
    w.close()
    verifier.close()
    return dict(cycles=cycles,successful_atomic_writes=2*cycles,
                partial_mset_detected=True,partial_del_detected=True,readers=observations)


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("--arm", required=True, choices=["redis","valkey","candidate"])
    p.add_argument("--mode", choices=["memory","sync"], default="memory")
    p.add_argument("--binary", type=Path)
    p.add_argument("--output", required=True, type=Path)
    p.add_argument("--cycles", type=int, default=500)
    a=p.parse_args()
    assert 2 < a.cycles < 65536
    if a.binary: t.SERVERS[a.arm]=a.binary.resolve()
    if a.mode=="sync": assert a.arm=="candidate"
    os.sched_setaffinity(0,{t.CLIENT})
    with t.timing_lock(), tempfile.TemporaryDirectory() as tmp:
        with t.server(a.arm,a.mode,Path(tmp)) as (port,_):
            result=check(port,a.cycles)
        if a.mode=="sync":
            with t.server(a.arm,a.mode,Path(tmp)) as (port,_):
                r=redis_client(port)
                assert read_generation(r)==0
                r.close()
            result["last_confirmed_deletion_reopened"]=True
    result.update(arm=a.arm,mode=a.mode,elf=t.digest(t.SERVERS[a.arm]))
    with a.output.open("x") as out:
        json.dump(result,out,indent=2)
        out.write("\n")
