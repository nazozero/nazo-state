#!/usr/bin/env python3
"""Use an actual Redis upstream to exercise full sync, PSYNC resume, ACK and promotion."""
import argparse
from contextlib import ExitStack
import json
from pathlib import Path
import subprocess
import tempfile
import time
from topology import free_port, wait_for, request
from wire import Connection


def fields(port, section):
    return dict(line.split(":", 1) for line in bytes.fromhex(
        request(port, "INFO", section)[1]).decode().splitlines() if ":" in line)


def process(stack, cmd, directory):
    log = stack.enter_context((directory / (Path(cmd[0]).name + ".log")).open("ab"))
    proc = subprocess.Popen(cmd, cwd=directory, stdout=log, stderr=log)
    def stop():
        if proc.poll() is None:
            proc.kill()
        proc.wait()
    stack.callback(stop)
    return proc


def run(redis, candidate):
    with ExitStack() as stack:
        primary, replica = free_port(), free_port()
        root = Path(stack.enter_context(tempfile.TemporaryDirectory()))
        process(stack, [redis, "--port", str(primary), "--save", "", "--appendonly", "no",
                        "--repl-diskless-sync-delay", "0"], root)
        wait_for(lambda: request(primary, "PING") == ["+", "PONG"])
        a = Connection(primary)
        stack.callback(a.close)
        assert a.request("SET", "int", "2147483647") == ["+", "OK"]
        large = b"x\0great " * 4096
        assert a.request("SET", "compressed", large, "PX", "60000") == ["+", "OK"]
        deadline = a.request("PEXPIRETIME", "compressed")
        assert a.request("SELECT", 4) == ["+", "OK"]
        assert a.request("SET", b"\xffdb-key", b"pre\0sync") == ["+", "OK"]
        folder = root / "durable"
        proc = process(stack, [candidate, f"127.0.0.1:{replica}", "8", str(folder), "sync",
                              "--replicaof", "127.0.0.1", str(primary)], root)
        wait_for(lambda: request(replica, "GET", "int") == ["$", b"2147483647".hex()])
        b = Connection(replica, 3)
        stack.callback(b.close)
        assert b.request("GET", "compressed") == ["$", large.hex()]
        assert b.request("PEXPIRETIME", "compressed") == deadline
        assert b.request("SELECT", 4) == ["+", "OK"]
        assert b.request("GET", b"\xffdb-key") == ["$", b"pre\0sync".hex()]
        assert b.request("SET", "x", "rejected")[1].startswith("READONLY ")
        for row in (["MULTI"], ["SET", "tx", 1], ["INCR", "tx"], ["EXEC"]):
            assert a.request(*row)[0] != "-"
        assert a.request("WAIT", 1, 3000) == [":", "1"]
        assert b.request("GET", "tx") == ["$", b"2".hex()]
        before = fields(primary, "stats")
        assert a.request("CLIENT", "KILL", "TYPE", "replica") == [":", "1"]
        assert a.request("INCR", "tx") == [":", "3"]
        wait_for(lambda: b.request("GET", "tx") == ["$", b"3".hex()])
        assert a.request("WAIT", 1, 3000) == [":", "1"]
        after = fields(primary, "stats")
        assert int(after["sync_partial_ok"]) > int(before["sync_partial_ok"])
        assert after["sync_full"] == before["sync_full"]
        assert b.request("REPLICAOF", "NO", "ONE") == ["+", "OK"]
        assert b.request("ROLE")[1][0] == ["$", b"master".hex()]
        assert b.request("SET", "tx", "promoted") == ["+", "OK"]
        proc.kill()
        proc.wait()
        process(stack, [candidate, f"127.0.0.1:{replica}", "8", str(folder), "sync"], root)
        wait_for(lambda: request(replica, "PING") == ["+", "PONG"])
        c = Connection(replica)
        stack.callback(c.close)
        assert c.request("SELECT", 4) == ["+", "OK"]
        assert c.request("GET", "tx") == ["$", b"promoted".hex()]
        return {"full_sync": "Redis RDB string, integer, LZF", "absolute_deadline": True,
                "binary_key_db": 4, "replica_write_rejected": True, "same_connection_wait": 1,
                "partial_sync_ok": int(after["sync_partial_ok"])-int(before["sync_partial_ok"]),
                "full_sync_after_disconnect": int(after["sync_full"])-int(before["sync_full"]),
                "promotion_and_sync_reopen": True}


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("--redis", required=True, type=Path)
    p.add_argument("--candidate", required=True, type=Path)
    args = p.parse_args()
    print(json.dumps(run(args.redis.resolve(), args.candidate.resolve()), indent=2))
