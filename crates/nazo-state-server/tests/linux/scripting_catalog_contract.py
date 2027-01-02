#!/usr/bin/env python3
"""Exercise native WAL failure before publishing Lua catalog/cache edits."""
import argparse
import json
import os
from pathlib import Path
import socket
import subprocess
import tempfile

from resp import frame, reply
from write_contract import server


SOURCE = b"#!lua name=stable\nlocal n=0\nredis.register_function('tick',function() n=n+1; return n end)"
REPLACEMENT = b"#!lua name=stable\nredis.register_function('tick',function() return 99 end)"
SCRIPT = b"return 7"


def run_case(binary, shim, root, mode, ack, operation):
    directory = root / f"{mode}-{ack}-{operation}"
    args = [str(directory), "--appendfsync", mode, "--ack-after-write", ack]
    env = dict(os.environ, LD_PRELOAD=str(shim), NAZO_WRITE_DIR=str(directory),
               NAZO_WRITE_PHASE="eio")
    with server(binary, args, env) as (_, address), socket.create_connection(address, timeout=5) as sock:
        stream = sock.makefile("rb")

        def request(*command):
            sock.sendall(frame(*command))
            return reply(stream)

        assert request(b"FUNCTION", b"LOAD", SOURCE) == b"stable"
        assert request(b"FCALL", b"tick", b"0") == b":1\r\n"
        assert request(b"SET", b"marker", b"original") == b"+OK\r\n"
        digest = request(b"SCRIPT", b"LOAD", SCRIPT)
        assert len(digest) == 40
        assert request(b"NZSYNC") == b"+OK\r\n"
        if operation != "standalone":
            assert request(b"MULTI") == b"+OK\r\n"
            if operation == "catalog":
                assert request(b"FUNCTION", b"LOAD", b"REPLACE", REPLACEMENT) == b"+QUEUED\r\n"
            else:
                assert request(b"SCRIPT", b"FLUSH") == b"+QUEUED\r\n"
            assert request(b"SET", b"marker", b"changed") == b"+QUEUED\r\n"
            failing = frame(b"EXEC")
        else:
            failing = frame(b"FUNCTION", b"LOAD", b"REPLACE", REPLACEMENT)
        (directory / "armed").touch()
        sock.sendall(failing + frame(b"SET", b"suffix", b"forbidden"))
        failure = stream.read()
        # The fenced storage may reject a pipelined suffix explicitly; it
        # must never acknowledge either the failed publication or the suffix.
        assert failure in tuple(b"-MISCONF storage operation failed\r\n" * n for n in range(3)), failure
        assert (directory / "events").read_text().splitlines()[0] == "header-fault"
        with socket.create_connection(address, timeout=5) as observer:
            observer.sendall(frame(b"GET", b"marker"))
            assert reply(observer.makefile("rb")) == b"-MISCONF storage operation failed\r\n"
    with server(binary, args) as (_, address), socket.create_connection(address, timeout=5) as sock:
        stream = sock.makefile("rb")
        sock.sendall(frame(b"MGET", b"marker", b"suffix") + frame(b"FCALL", b"tick", b"0"))
        assert reply(stream) == [b"original", None]
        assert reply(stream) == b":1\r\n"
    return dict(mode=mode, ack=ack, operation=operation, injected=True, recovered=True)


def run_success(binary, root, mode, ack, operation):
    directory = root / f"ack-{mode}-{ack}-{operation}"
    args = [str(directory), "--appendfsync", mode, "--ack-after-write", ack]
    with server(binary, args) as (_, address), socket.create_connection(address, timeout=5) as sock:
        stream = sock.makefile("rb")

        def request(*command):
            sock.sendall(frame(*command))
            return reply(stream)

        assert request(b"FUNCTION", b"LOAD", SOURCE) == b"stable"
        assert request(b"FCALL", b"tick", b"0") == b":1\r\n"
        assert request(b"SET", b"marker", b"original") == b"+OK\r\n"
        assert request(b"NZSYNC") == b"+OK\r\n"
        if operation == "standalone":
            assert request(b"FUNCTION", b"LOAD", b"REPLACE", REPLACEMENT) == b"stable"
        else:
            assert request(b"MULTI") == b"+OK\r\n"
            if operation == "catalog":
                assert request(b"FUNCTION", b"LOAD", b"REPLACE", REPLACEMENT) == b"+QUEUED\r\n"
            else:
                assert request(b"SCRIPT", b"LOAD", SCRIPT) == b"+QUEUED\r\n"
            assert request(b"SET", b"marker", b"changed") == b"+QUEUED\r\n"
            results = request(b"EXEC")
            assert results[1] == b"+OK\r\n"
            assert (results[0] == b"stable" if operation == "catalog" else len(results[0]) == 40)
        # server() kills without invoking service shutdown or a further WAL barrier.
    with server(binary, args) as (_, address), socket.create_connection(address, timeout=5) as sock:
        stream = sock.makefile("rb")
        sock.sendall(frame(b"GET", b"marker") + frame(b"FCALL", b"tick", b"0"))
        assert reply(stream) == (b"original" if operation == "standalone" else b"changed")
        assert reply(stream) == (b":1\r\n" if operation == "cache" else b":99\r\n")
    return dict(mode=mode, ack=ack, operation=operation, acknowledged=True, recovered=True)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("binary", type=Path)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    records = []
    with tempfile.TemporaryDirectory(prefix="nazo-script-catalog-failure-") as tmp:
        root = Path(tmp)
        shim = root / "probe.so"
        source = Path(__file__).resolve().parents[4] / "tools/acceptance/write_contract_probe.c"
        subprocess.run(["cc", "-Wall", "-Wextra", "-Werror", "-shared", "-fPIC", str(source),
                        "-o", str(shim)], check=True)
        for mode, ack in [("always", "yes"), ("no", "yes"), ("no", "no")]:
            for operation in ["standalone", "catalog", "cache"]:
                records.append(run_case(args.binary.resolve(), shim, root, mode, ack, operation))
                records.append(run_success(args.binary.resolve(), root, mode, ack, operation))
    args.output.write_text(json.dumps(records, indent=2) + "\n")
    print(json.dumps(records))


if __name__ == "__main__":
    main()
