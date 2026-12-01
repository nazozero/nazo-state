#!/usr/bin/env python3
"""Single-writer, fixed-address, two-key-group durable representation control.

All methods receive exactly the same operations. For comparability this program
stores a full fixed-size group image in each frame. Aligned layouts put separate
versions on different 4 KiB file blocks. That fact alone gives no device-level
atomicity guarantee. No cross-group transaction or media repair is implemented.
"""
import argparse
import hashlib
import json
import math
import os
import random
import resource
import struct
import sys
import time
import zlib
from collections import Counter
from pathlib import Path

HEADER = struct.Struct("<4sIQB3x")
CRC = struct.Struct("<I")
MAGIC = b"NSR1"
BLOCK = 4096
EMPTY = -1

def align(n):
    return (n + BLOCK - 1) // BLOCK * BLOCK

def frame(group, seq, values, width):
    mask = sum(1 << i for i, v in enumerate(values) if v is not None)
    body = HEADER.pack(MAGIC, group, seq, mask) + b"".join(
        bytes(width) if v is None else v for v in values)
    return body + CRC.pack(zlib.crc32(body))

def decode(data, width, groups):
    if len(data) != HEADER.size + 2 * width + CRC.size:
        return None
    magic, group, seq, mask = HEADER.unpack_from(data)
    if (magic != MAGIC or group >= groups or seq == 0 or mask > 3 or
            CRC.unpack_from(data, len(data)-4)[0] != zlib.crc32(data[:-4])):
        return None
    values = tuple(data[HEADER.size+i*width:HEADER.size+(i+1)*width]
                   if mask & (1 << i) else None for i in range(2))
    return group, seq, values

def write_at(fd, payload, offset):
    view = memoryview(payload)
    while view:
        n = os.pwrite(fd, view, offset)
        if n <= 0:
            raise OSError("short pwrite made no progress")
        offset += n
        view = view[n:]

def pread_at(fd, size, offset):
    data = os.pread(fd, size, offset)
    while 0 < len(data) < size:
        extra = os.pread(fd, size-len(data), offset+len(data))
        if not extra:
            break
        data += extra
    return data

def space(fd):
    st = os.fstat(fd)
    return st.st_size, st.st_blocks * 512

def sync_dir(directory):
    fd = os.open(directory, os.O_RDONLY | os.O_DIRECTORY)
    try:
        os.fsync(fd)
    finally:
        os.close(fd)

class Store:
    def __init__(self, kind, directory, width, groups, create):
        self.kind, self.directory, self.width, self.groups = kind, directory, width, groups
        self.length = HEADER.size + 2 * width + CRC.size
        self.stride = self.length if kind == "packed" else align(self.length)
        self.path = directory / "state"
        self.fd = os.open(self.path, os.O_RDWR | (os.O_CREAT | os.O_EXCL if create else 0), 0o600)
        self.last = [EMPTY] * groups
        self.seqs = [0] * groups
        self.end = 0
        self.stats = Counter()
        if create:
            if kind == "direct":
                os.ftruncate(self.fd, 2 * groups * self.stride)
            os.fdatasync(self.fd)
            sync_dir(directory)
            self.stats.update(setup_data_sync=1, setup_dir_sync=1)
    def read_at(self, off):
        data = pread_at(self.fd, self.length, off)
        self.stats["read_bytes"] += len(data)
        self.stats["read_calls"] += 1
        return data
    def recover_group(self, group):
        valid = []
        for slot in range(2):
            off = (group * 2 + slot) * self.stride
            obj = decode(self.read_at(off), self.width, self.groups)
            if obj:
                g, seq, values = obj
                if g != group or (seq - 1) % 2 != slot:
                    raise ValueError("wrong slot identity")
                valid.append((seq, off, values))
        if len(valid) == 2 and abs(valid[0][0] - valid[1][0]) != 1:
            raise ValueError("impossible generations")
        if valid:
            seq, off, values = max(valid)
            self.seqs[group], self.last[group] = seq, off
            return values
        return (None, None)
    def recover(self):
        if self.kind == "direct":
            if space(self.fd)[0] != 2 * self.groups * self.stride:
                raise ValueError("slot address space length changed")
            return [self.recover_group(g) for g in range(self.groups)]
        size = space(self.fd)[0]
        values = [(None, None)] * self.groups
        for off in range(0, size, self.stride):
            raw = self.read_at(off)
            if len(raw) < self.length:
                # Only a physically short final append is repairable here.
                os.ftruncate(self.fd, off)
                os.fdatasync(self.fd)
                break
            obj = decode(raw, self.width, self.groups)
            if obj is None:
                raise ValueError("complete invalid append")
            g, seq, vals = obj
            if self.last[g] != EMPTY and seq != self.seqs[g] + 1:
                raise ValueError("journal generation discontinuity")
            self.last[g], self.seqs[g], values[g] = off, seq, vals
            self.end = off + self.stride
        return values
    def get(self, g):
        if self.last[g] == EMPTY:
            return (None, None)
        item = decode(self.read_at(self.last[g]), self.width, self.groups)
        if item is None or item[:2] != (g, self.seqs[g]):
            raise ValueError("current image invalid")
        return item[2]
    def apply(self, g, action, rhs):
        if action == "read":
            return self.get(g)
        if action in ("set0", "del0"):
            old = self.get(g)
            vals = (rhs[0] if action == "set0" else None, old[1])
        else:
            vals = rhs
        seq = self.seqs[g] + 1
        off = ((g*2 + (seq-1) % 2) * self.stride if self.kind == "direct" else self.end)
        data = frame(g, seq, vals, self.width)
        write_at(self.fd, data, off)
        os.fdatasync(self.fd)
        self.stats.update(write_bytes=len(data), data_sync=1)
        self.last[g], self.seqs[g] = off, seq
        if self.kind != "direct":
            self.end += self.stride
        return vals
    def compact(self):
        if self.kind == "direct":
            return
        tmp = self.directory / "next"
        # Only "state" is authoritative. Reuse any unreachable temp file left
        # by an interrupted compaction. This control admits a single writer.
        newfd = os.open(tmp, os.O_RDWR | os.O_CREAT | os.O_TRUNC, 0o600)
        offsets = [EMPTY] * self.groups
        end = 0
        try:
            for g, off in enumerate(self.last):
                if off == EMPTY:
                    continue
                raw = self.read_at(off)
                item = decode(raw, self.width, self.groups)
                if item is None or item[:2] != (g, self.seqs[g]):
                    raise ValueError("invalid compacted image")
                if item[2] == (None, None):
                    continue
                write_at(newfd, raw, end)
                self.stats["gc_write_bytes"] += len(raw)
                offsets[g], end = end, end+self.stride
            os.fdatasync(newfd)
            before = space(self.fd)[1] + space(newfd)[1]
            self.stats["gc_double_allocated_peak"] = max(before, self.stats["gc_double_allocated_peak"])
            os.replace(tmp, self.path)
            sync_dir(self.directory)
            os.close(self.fd)
            self.fd = newfd
            newfd = None
            self.last, self.end = offsets, end
            self.stats.update(gc_data_sync=1, gc_dir_sync=1)
        finally:
            if newfd is not None:
                os.close(newfd)

def workload(groups, active, width, n, seed):
    rng = random.Random(seed)
    keys = rng.sample(range(groups), active)
    empty = (None, None)
    state = [empty] * groups
    ops = []
    for i in range(n):
        g = keys[rng.randrange(active)]
        roll = rng.randrange(100)
        action = ("read" if roll < 25 else "set0" if roll < 55 else
                  "setboth" if roll < 80 else "del0" if roll < 90 else "delboth")
        def value(side):
            return hashlib.shake_128(struct.pack("<IIII", seed, i, g, side)).digest(width)
        rhs = ((value(0), value(1)) if action == "setboth" else
               (value(0), None) if action == "set0" else empty)
        if action == "setboth" or action == "delboth":
            state[g] = rhs
        elif action in ("set0", "del0"):
            state[g] = (rhs[0], state[g][1])
        ops.append((g, action, rhs, state[g]))
    return ops, state, keys[0]

def clock():
    return time.perf_counter_ns(), time.process_time_ns()

def elapsed(start):
    now = clock()
    return tuple(n-s for n,s in zip(now, start))

def q(v, p):
    return sorted(v)[math.ceil(p * len(v))-1]

def run(args):
    directory = Path(args.directory)
    directory.mkdir()
    ops, expected, first = workload(args.groups, args.active, args.width, args.ops, args.seed)
    start = clock()
    store = Store(args.kind, directory, args.width, args.groups, True)
    setup_wall, setup_cpu = elapsed(start)
    lat, mlat, gc_lat = [], [], []
    start = clock()
    for i, (g, action, rhs, answer) in enumerate(ops, 1):
        begin = time.perf_counter_ns()
        observed = store.apply(g, action, rhs)
        if i % args.gc_interval == 0 and args.kind != "direct":
            gc_start = time.perf_counter_ns()
            store.compact()
            gc_lat.append(time.perf_counter_ns()-gc_start)
        duration = time.perf_counter_ns()-begin
        if observed != answer:
            raise ValueError(f"live state mismatch at {i}")
        lat.append(duration)
        if action != "read":
            mlat.append(duration)
    loop_wall, loop_cpu = elapsed(start)
    logical, allocated = space(store.fd)
    os.close(store.fd)
    st = dict(store.stats)
    # Fresh handle, warm OS page cache. Whole-open and targeted-open are two independent trials.
    st2 = clock()
    reopened = Store(args.kind, directory, args.width, args.groups, False)
    results = reopened.recover()
    recovery_wall, recovery_cpu = elapsed(st2)
    if results != expected:
        raise ValueError("reopened state mismatch")
    rbytes = reopened.stats["read_bytes"]
    os.close(reopened.fd)
    st3 = clock()
    targeted = Store(args.kind, directory, args.width, args.groups, False)
    if args.kind == "direct":
        ans = targeted.recover_group(first)
    else:
        ans = targeted.recover()[first]
    first_wall, first_cpu = elapsed(st3)
    if ans != expected[first]:
        raise ValueError("targeted state mismatch")
    first_bytes = targeted.stats["read_bytes"]
    os.close(targeted.fd)
    print(json.dumps(dict(kind=args.kind, width=args.width, groups=args.groups, active=args.active,
        seed=args.seed, ops=len(ops), writes=len(mlat), gc_interval=args.gc_interval,
        setup_wall_ns=setup_wall, setup_cpu_ns=setup_cpu, loop_wall_ns=loop_wall,
        loop_cpu_ns=loop_cpu, recovery_wall_ns=recovery_wall, recovery_cpu_ns=recovery_cpu,
        recovery_bytes=rbytes, first_wall_ns=first_wall, first_cpu_ns=first_cpu,
        first_bytes=first_bytes, logical_bytes=logical, allocated_bytes=allocated,
        p95_ns=q(lat,.95), p99_ns=q(lat,.99), p999_ns=q(lat,.999),
        write_p99_ns=q(mlat,.99), max_ns=max(lat), gc_ns=gc_lat, counters=st,
        maxrss_kib=resource.getrusage(resource.RUSAGE_SELF).ru_maxrss)))
    (directory/"state").unlink()
    directory.rmdir()

def selftest():
    width = 64
    a = (b"a"*width, b"b"*width)
    b = (b"x"*width, b"y"*width)
    fresh, prior, new = frame(0,1,a,width), frame(0,2,a,width), frame(0,3,b,width)
    observed = Counter()
    for cut in range(len(new)+1):
        # Overwrite the inactive slot, leaving its old suffix in place.
        attempted = new[:cut] + fresh[cut:]
        valid = [obj for raw in (attempted,prior) if (obj := decode(raw,width,1)) is not None]
        best = max(valid, key=lambda obj: obj[1])
        assert best[2] == (b if best[1] == 3 else a)
        observed[best[1]] += 1
    # After a successful write, corrupting the newest checksum-valid frame is
    # indistinguishable from an interrupted inactive-slot write in this scheme.
    damaged = bytearray(new)
    damaged[len(damaged)//2] ^= 1
    assert decode(damaged,width,1) is None and decode(prior,width,1)[2] == a
    # Vary every prefix of an append. Exact length but corrupted CRC must fail.
    for cut in range(len(new)):
        assert decode(new[:cut],width,1) is None
    print(json.dumps(dict(prefix_cuts=len(new)+1, recovered_generations=observed,
        latest_corruption="silent fallback counterexample reproduced", checksum="CRC32")))

if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("--selftest",action="store_true")
    p.add_argument("--kind",choices=["direct","aligned","packed"])
    p.add_argument("--groups",type=int,default=128)
    p.add_argument("--active",type=int,default=128)
    p.add_argument("--width",type=int,default=64)
    p.add_argument("--ops",type=int,default=2048)
    p.add_argument("--gc-interval",type=int,default=512)
    p.add_argument("--seed",type=int,default=11)
    p.add_argument("--directory")
    a = p.parse_args()
    if a.selftest:
        selftest()
    else:
        run(a)
