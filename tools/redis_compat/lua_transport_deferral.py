#!/usr/bin/env python3
"""Check cancellation without an extra idle reactor, including a contended row."""
import argparse
import concurrent.futures
from contextlib import ExitStack, closing
import json
from pathlib import Path
import socket
import tempfile
import threading
import time

from replica import process
from topology import free_port, wait_for, request
from wire import Connection

BODY = ("redis.log(redis.LOG_NOTICE,'deferred-active'); "
        "for i=1,220 do redis.call('GET',KEYS[1]) end; while true do end")
VALUE = b"a" * 65536
GET = b"*2\r\n$3\r\nGET\r\n$5\r\nprobe\r\n"


def run(binary, mode, invocation, trial, traffic=False):
    with ExitStack() as stack:
        root = Path(stack.enter_context(tempfile.TemporaryDirectory()))
        port = free_port()
        # One reactor even on a many-core or durable instance. Increase the
        # connection limit after startup without changing the reactor count.
        argv = [binary, f"127.0.0.1:{port}", "1"]
        if mode != "memory":
            argv += [str(root / "store"), "--appendfsync",
                     "always" if mode == "sync" else "no"]
        process(stack, argv, root, log_name="server.log")
        wait_for(lambda: request(port, "PING") == ["+", "PONG"])
        source = stack.enter_context(closing(Connection(port)))
        assert source.request("CONFIG", "SET", "maxclients", 64 if traffic else 8) == ["+", "OK"]
        blocker, operator = [stack.enter_context(closing(Connection(port))) for _ in range(2)]
        assert source.request("SET", "probe", VALUE) == ["+", "OK"]
        for peer in (source, blocker, operator):
            peer.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        assert blocker.request("PING") == operator.request("PING") == ["+", "PONG"]
        peers = []
        hot = b"b" * 64
        if traffic:
            assert source.request("SET", "hot", hot) == ["+", "OK"]
            peers = [stack.enter_context(closing(Connection(port))) for _ in range(16)]
            for peer in peers:
                peer.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
                assert peer.request("PING") == ["+", "PONG"]
        if invocation == "fcall":
            library = ("#!lua name=deferred_probe\n"
                       "redis.register_function('spin',function(keys,args) "
                       "local KEYS=keys; " + BODY + " end)")
            assert source.request("FUNCTION", "LOAD", library) == ["$", b"deferred_probe".hex()]
            command, cancellation = ("FCALL", "spin", 1, "probe"), "FUNCTION"
        elif invocation == "exec":
            assert source.request("MULTI") == ["+", "OK"]
            assert source.request("EVAL", BODY, 1, "probe") == ["+", "QUEUED"]
            command, cancellation = ("EXEC",), "SCRIPT"
        else:
            command, cancellation = ("EVAL", BODY, 1, "probe"), "SCRIPT"
        pool = stack.enter_context(concurrent.futures.ThreadPoolExecutor(max_workers=1 + len(peers)))
        # Start the readers before the script spends its instruction budget.
        # Release them only after the contended GET has been sent.
        barrier = threading.Barrier(len(peers) + 1, timeout=5)

        def read_many(peer):
            barrier.wait()
            barrier.wait()
            for _ in range(1000):
                assert peer.request("GET", "hot") == ["$", hot.hex()]
            return 1000

        ordinary = [pool.submit(read_many, peer) for peer in peers]
        barrier.wait()
        pending = pool.submit(source.request, *command)
        log = root / "server.log"
        deadline = time.monotonic() + 3
        while b"deferred-active" not in log.read_bytes():
            if time.monotonic() >= deadline or pending.done():
                raise AssertionError("script did not reach its active marker")
            time.sleep(0.0005)
        blocker.sock.sendall(GET)

        barrier.wait()
        time.sleep(0.0001)
        start = time.monotonic_ns()
        kill = operator.request(cancellation, "KILL")
        elapsed = (time.monotonic_ns() - start) / 1_000_000
        reply = pending.result(timeout=5)
        assert blocker.read() == ["$", VALUE.hex()]
        child = reply[1][0] if invocation == "exec" and reply[0] == "*" else reply
        # Validate the real outcome in addition to the control ACK.
        valid = kill == ["+", "OK"] and child[0] == "-" and "killed by user" in child[1]
        result = {"mode": mode, "invocation": invocation, "trial": trial,
                  "kill": kill, "script": reply, "kill_ms": elapsed,
                  "contended_read_intact": True, "cancelled": valid}
        if traffic:
            start = time.monotonic_ns()
            assert operator.request("PING") == ["+", "PONG"]
            result["post_script_ping_ms"] = (time.monotonic_ns() - start) / 1_000_000
            result["ordinary_peers_still_running"] = sum(not row.done() for row in ordinary)
            result["ordinary_reads"] = sum(row.result(timeout=10) for row in ordinary)
            assert result["ordinary_peers_still_running"] > 0
            assert result["ordinary_reads"] == len(peers) * 1000
        return result


def run_mixed(binary, mode, trial, shared=False):
    """Repeated short active epochs with ordinary requests racing admission."""
    with ExitStack() as stack:
        root = Path(stack.enter_context(tempfile.TemporaryDirectory()))
        port = free_port()
        argv = [binary, f"127.0.0.1:{port}", "128"]
        if mode != "memory":
            argv += [str(root / "store"), "--appendfsync",
                     "always" if mode == "sync" else "no"]
        process(stack, argv, root, log_name="server.log")
        wait_for(lambda: request(port, "PING") == ["+", "PONG"])
        peers = [stack.enter_context(closing(Connection(port))) for _ in range(4)]
        digest = peers[0].request("SCRIPT", "LOAD", "return redis.call('GET',KEYS[1])")[1]
        digest = bytes.fromhex(digest)
        hot = b"m" * 64
        for i, peer in enumerate(peers):
            peer.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
            assert peer.request("SET", "mixed:shared" if shared else f"mixed:{i}", hot) == ["+", "OK"]
        barrier = threading.Barrier(len(peers))

        def mixed(i, peer):
            barrier.wait(timeout=4)
            key = "mixed:shared" if shared else f"mixed:{i}"
            for n in range(1000):
                args = ("EVALSHA", digest, 1, key) if n % 10 == 0 else ("GET", key)
                assert peer.request(*args) == ["$", hot.hex()], (i, n, args)
            return 1000

        with concurrent.futures.ThreadPoolExecutor(max_workers=len(peers)) as pool:
            pending = [pool.submit(mixed, i, peer) for i, peer in enumerate(peers)]
            reads = sum(row.result(timeout=30) for row in pending)
        assert reads == 4000
        return {"mode": mode, "invocation": "mixed", "trial": trial,
                "reads": reads, "scripts": reads // 10, "shared_key": shared}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--nazo-server", required=True)
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("--rounds", type=int, default=3)
    parser.add_argument("--drain-rounds", type=int, default=3,
                        help="additional EXEC runs with sustained ordinary reads")
    parser.add_argument("--mixed-rounds", type=int, default=3)
    options = parser.parse_args()
    binary = str(Path(options.nazo_server).resolve())
    assert options.rounds > 0 and options.drain_rounds >= 0 and options.mixed_rounds >= 0
    observations = []
    for mode in ("memory", "write", "sync"):
        for invocation in ("eval", "exec", "fcall"):
            for trial in range(options.rounds):
                row = run(binary, mode, invocation, trial)
                observations.append(row)
                print(json.dumps(row), flush=True)
        for trial in range(options.mixed_rounds):
            for shared in (False, True):
                row = run_mixed(binary, mode, trial, shared)
                observations.append(row)
                print(json.dumps(row), flush=True)
        for trial in range(options.drain_rounds):
            row = run(binary, mode, "exec", trial, traffic=True)
            observations.append(row)
            print(json.dumps(row), flush=True)
    options.output.write_text(json.dumps(observations, indent=2) + "\n")
    assert all(row["cancelled"] if "cancelled" in row else row["reads"] == 4000
               for row in observations), observations
