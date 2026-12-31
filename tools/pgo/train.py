"""Local, isolated server workloads for the official release."""
from collections import Counter
from contextlib import ExitStack, closing
from itertools import chain
import json
import os
from pathlib import Path
from threading import Timer
import struct
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools/redis_compat"))
from wire import Connection
from scenarios import commands_for
from geo_cases import cases as geo_cases


def hot(c):
    value = "v" * 64
    for i in range(128):
        if c.request("SET", i, value) != ["+", "OK"]:
            raise RuntimeError(f"SET failed during training at key {i}")
    for i in range(512):
        for op in (("HSET", "h", i, 0), ("SADD", "s", i), ("ZADD", "z", i, i),
                   ("RPUSH", "l", i), ("XADD", "x", "*", "f", i)):
            if c.request(*op)[0] == "-":
                raise RuntimeError(op)
    # Pipeline repeated mixed operations without unbounded collection growth.
    for i in range(2048):
        k = i % 128
        # Train both repeated and changing overwrites, including a shared key.
        update = "w" * 64 if i % 2 else value
        ops = [("GET", k+j) for j in range(4)] + [
            ("SET", k, value), ("MGET", 0, 1, 2, 3), ("MSET", 0, value, 1, update),
            ("EXPIRE", k, 600), ("TTL", k), ("HGET", "h", k), ("HINCRBY", "h", k, 1),
            ("HDEL", "h", k), ("HSET", "h", k, i), ("SISMEMBER", "s", k),
            ("SADD", "s", k), ("SREM", "s", k), ("SADD", "s", k),
            ("ZADD", "z", i, k), ("ZRANGE", "z", k, k+3), ("ZSCORE", "z", k),
            ("LPUSH", "l", k), ("LPOP", "l"), ("LRANGE", "l", 0, 3),
            ("XADD", "x", "*", "f", i), ("XRANGE", "x", "-", "+", "COUNT", 2)]
        pipeline(c, ops)

    # Alternate scans with bursts on many short-lived collections. Destructive
    # commands consume real entries rather than repeatedly hitting empty keys.
    for n in (8, 128, 512):
        fields = [v for i in range(n) for v in (i, i)]
        for i in range(4096 // n):
            key = f"batch:{n}:{i}"
            pipeline(c, [("HSET", key, *fields)])
            for verb in ("HGET", "HINCRBY", "HDEL", "SADD", "SADD", "SREM", "LPUSH", "LPOP"):
                ops = []
                for j in range(n):
                    args = () if verb == "LPOP" else (j, 1) if verb == "HINCRBY" else (j,)
                    ops.append((verb, key, *args))
                    if len(ops) == 32 or j + 1 == n:
                        pipeline(c, ops)
                        ops.clear()


def send_batch(c, ops):
    buf = bytearray()
    for op in ops:
        buf.extend(b"*%d\r\n" % len(op))
        for part in op:
            b = str(part).encode()
            buf.extend(b"$%d\r\n%s\r\n" % (len(b), b))
    c.sock.sendall(buf)


def drain_batch(c, ops):
    for op in ops:
        if c.read()[0] == "-":
            raise RuntimeError(op)


def pipeline(c, ops):
    send_batch(c, ops)
    drain_batch(c, ops)


def common(c):
    # Exercise compact and promoted representations, including type changes.
    for n in (8, 512):
        def send(*op):
            reply = c.request(*op)
            if reply[0] == "-":
                raise RuntimeError((op, reply))
        send("DEL", "h", "s", "t", "z", "l", "x")
        for i in range(n):
            send("XADD", "x", f"{i+1}-0", "f", i)
        send("SADD", "s", *range(n))
        send("SADD", "t", *range(n//2, n+n//2))
        send("LPUSH", "l", *range(n))
        pairs = [v for i in range(n) for v in (i, i)]
        send("ZADD", "z", *pairs)
        send("HSET", "h", *pairs)
        for op in (
            "SET a 1 NX", "SET a 2 XX", "INCR a", "EXISTS a b", "MGET a b",
            "MSET a 1 b 2", "MSETNX a 1 b 2", "APPEND a abc", "GETRANGE a 0 2",
            "SETEX a 60 0", "PERSIST a", "EXPIRE a 60", "TTL a", "GETEX a PERSIST",
            "GETEX a EX 60", "GETDEL a", "SET b 1 NX", "DEL b", "APPEND b x", "MSETNX a 2 z 3", "HGET h 1", "HGETALL h", "HSTRLEN h 1", "HINCRBY h 1 1",
            "HDEL h 1", "SISMEMBER s 1", "SREM s 1", "SCARD s", "SMEMBERS s",
            "SDIFF s t", "SUNION s t", "SINTER s t", "LSET l 1 x", "LLEN l",
            "LPUSH l a", "LRANGE l 0 3", "LPOP l", "RPOP l", "RPUSH l a", "LTRIM l 0 3", "ZSCORE z 1",
            "ZRANK z 1", "ZRANGE z 0 3", "ZREVRANGE z 0 3", "ZCOUNT z 0 3",
            "ZREM z 1", "ZPOPMIN z", "XLEN x", "XRANGE x - + COUNT 4",
            "XREVRANGE x + - COUNT 4", "XRANGE x - +", "XDEL x 1-0",
        ):
            send(*op.split())

    vectors(c)


def vectors(c):
    # Train the full write-scan-link sequence for each vector encoding.
    for mode in ("NOQUANT", "Q8", "BIN"):
        key = f"vec:{mode}"
        for i in range(64):
            row = struct.pack("<32f", *((i * 7 + j * 13) % 127 - 63 for j in range(32)))
            if c.request("VADD", key, "FP32", row, i, mode)[0] != ":":
                raise RuntimeError(f"Vector training failed for {mode}")
        for verb, args in (("VSIM", ("ELE", 0)), ("VLINKS", (0,))):
            if c.request(verb, key, *args)[0] != "*":
                raise RuntimeError(f"Vector training failed for {verb}")


def sweep(c):
    catalog = json.loads((ROOT / "crates/nazo-state-server/src/commands/catalog.json").read_bytes())
    kind, commands = c.request("COMMAND", "LIST")
    if kind != "*" or not commands:
        raise RuntimeError("Cannot enumerate commands for PGO training")
    available = {bytes.fromhex(name).decode("ascii").lower() for _, name in commands}
    groups = {
        "@keyspace", "@string", "@hash", "@set", "@list", "@sortedset", "@stream",
        "@bitmap", "@geo", "@hyperloglog", "@array", "@json", "@bloom", "@cuckoo",
        "@tdigest", "@topk", "@cms", "@timeseries", "@search",
    }
    blocked = {"@admin", "@dangerous", "@blocking"}
    names = {k.split("|")[0] for k, row in catalog.items()
             if (groups.intersection(row[6]) or k.startswith("v") and not row[6])
             and not blocked.intersection(row[6])
             and ("@search" not in row[6] or {"@read", "@write"}.intersection(row[6]) or k == "ft.create")
             and not k.endswith((".debug", ".loadchunk", ".scandump", ".profile"))}
    names.intersection_update(available)
    # Keep dependencies in fixture order. Bound repeated and negative cases.
    seen, ok = Counter(), Counter()
    for _, args in chain(commands_for(2), geo_cases(2, 1)):
        name = str(args[0]).lower()
        if name not in names or (name != "del" and seen[name] >= 32) or len(args) > 512:
            continue
        if any(str(v).upper() == "BLOCK" for v in args):
            continue
        seen[name] += 1
        if c.request(*args)[0] != "-":
            ok[name] += 1
    for op in (
        "SET a abc", "APPEND a x", "PTTL a", "MSETNX b 1 c 2", "SCAN 0", "DUMP a",
        "SADD s a b c", "SADD t b c d", "SDIFF s t", "SUNION s t", "SINTER s t",
        "HSET h f 1", "HGETALL h", "HSTRLEN h f", "LPUSH l a b", "LLEN l",
        "LSET l 0 x", "LTRIM l 0 1", "ZADD z 1 m", "ZCOUNT z 0 2",
        "XADD x 1-0 f v", "XADD x 2-0 f v", "XLEN x", "XREVRANGE x + -",
        "XGROUP CREATE x g 0", "XINFO GROUPS x", "XAUTOCLAIM x g c 0 0-0",
        "XREAD STREAMS x 0", "XREADGROUP GROUP g c STREAMS x >", "XNACK x g SILENT IDS 1 1-0",
        "BLESS GET h", "HEXPIRE h 60 FIELDS 1 f", "LMOVEM l target LEFT RIGHT EXACTLY 1 BULK",
        "SEXPIRE s 60 MEMBERS 1 a", "SEXPIREAT s 2000000000 MEMBERS 1 b", "SPEXPIRE s 60000 MEMBERS 1 c",
        "FT.CREATE pgidx ON HASH PREFIX 1 pg: SCHEMA t TEXT",
        "FT.ADD pgidx pg:a 1 FIELDS t hello", "FT.SAFEADD pgidx pg:b 1 FIELDS t world",
        "FT.CURSOR GC pgidx 0",
        "CF.ADDNX cfset member", "JSON.SET jj $ 5", "JSON.FORGET jj",
        "TS.ADD tss 1 10", "TS.INFO tss", "TS.NRANGE 1 tss - +", "TS.NREVRANGE 1 tss - +",
        "XACKDEL x g IDS 1 1-0", "XDELEX x IDS 1 2-0", "XDEL x 1-0", "XSETID x 3-0",
    ):
        args = op.split()
        if "." in args[0] and args[0].lower() not in available:
            continue
        if (reply := c.request(*args))[0] == "-":
            raise RuntimeError((op, reply))
        ok[args[0].lower()] += 1
    if names.difference(ok):
        print("No successful scenario:", sorted(names.difference(ok)), file=sys.stderr)
    print("Sweep:", len(names & ok.keys()), "/", len(names))


def durable(c):
    # Warm the two journal monomorphizations without weighting disk paths
    # like the CPU-bound Memory loop. Never train on application files.
    value = "v" * 64
    # Exercise the promotion, field-expiry and bulk paths at low weight.
    pipeline(c, [("HSET", "doc", i, value) for i in range(256)])
    # Train both compact and promoted numeric updates, including the first
    # access to the transform path on a durable connection.
    for key in ("counters", "doc"):
        pipeline(c, [("HINCRBY", key, "count", 1) for _ in range(16)])
    pipeline(c, [("HPEXPIRE", "doc", 60000, "FIELDS", 1, i) for i in range(16)])
    pipeline(c, [("SET", i, value * 256) for i in range(16)])
    pipeline(c, [("GETDEL", i) for i in range(16)])
    for i in range(32):
        pipeline(c, [("SET", i, value), ("GET", i), ("HSET", "h", i, i),
                     ("ZADD", "z", i, i), ("LRANGE", "l", 0, 5),
                     ("SADD", "s", i), ("LPUSH", "l", i), ("HGET", "h", i),
                     ("HDEL", "h", i), ("ZREM", "z", i), ("GETDEL", i)])


def train(binary, out):
    for phase, workload in [("startup", None), ("hot", hot), ("common", common), ("warm", sweep)]:
        run(binary, out, workload, phase)
    for mode in ("write", "sync"):
        run(binary, out, durable, mode)


def writers(c):
    with ExitStack() as stack:
        clients = [c] + [stack.enter_context(closing(Connection(c.port))) for _ in range(3)]
        for _ in range(8):
            for op, *args in (("SET", "data"), ("HSET", "field", "data"), ("SADD", "value")):
                batches = [[(op, f"{op}{i}", *args)] * 16 for i in range(len(clients))]
                # Let every connection submit before waiting on any one reply.
                for client, batch in zip(clients, batches, strict=True):
                    send_batch(client, batch)
                for client, batch in zip(clients, batches, strict=True):
                    drain_batch(client, batch)


def train_layout(binary, out):
    # These profiles only order the existing machine code. Keep them out of
    # the weighted compiler profile so they cannot change inlining decisions.
    def point(c):
        for _ in range(8):
            pipeline(c, [("SET", "k", "data"), ("GET", "k")] * 16)

    run(binary, out, point, "point")
    run(binary, out, writers, "writers")
    run(binary, out, writers, "everysec")


def smoke(binary, out):
    run(binary, out, sweep, "check")


class StartupTimeout(TimeoutError):
    """The training server did not start listening within the startup budget."""


def run(binary, out, workload, phase, *, observe=None):
    env = dict(os.environ, LLVM_PROFILE_FILE=str(out / (phase + ".profraw")))
    args = [binary, "127.0.0.1:0", "64"]
    if phase in ("write", "sync"):
        args.extend([out / phase, "--appendfsync", "no" if phase == "write" else "always"])
    elif phase == "everysec":
        args.extend([out / phase, "--appendfsync", "everysec", "--ack-after-write", "no"])
    with subprocess.Popen(args, env=env, cwd=out, stdout=subprocess.PIPE) as proc:
        try:
            timed_out = False

            def expire():
                nonlocal timed_out
                timed_out = True
                proc.kill()

            timer = Timer(15, expire)
            timer.start()
            try:
                address = proc.stdout.readline()
            finally:
                timer.cancel()
                timer.join()
            if timed_out:
                raise StartupTimeout("Training server did not start")
            if not address:
                raise RuntimeError("Training server stopped before announcing its address")
            with closing(Connection(int(address.rsplit(b":", 1)[1]))) as c:
                if c.request("PING")[1] != "PONG":
                    raise RuntimeError("No PONG")
                if observe:
                    observe(proc.pid, False)
                if workload:
                    workload(c)
                if observe:
                    observe(proc.pid, True)
                c.sock.sendall(b"*2\r\n$8\r\nSHUTDOWN\r\n$6\r\nNOSAVE\r\n")
            if proc.wait(15):
                raise RuntimeError("Training server failed")
        finally:
            if proc.poll() is None:
                proc.kill()


if __name__ == "__main__":
    train(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve())
