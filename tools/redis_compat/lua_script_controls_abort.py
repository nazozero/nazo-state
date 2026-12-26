"""Verify that failed EXEC does not publish a staged script cache."""
import argparse
from contextlib import closing
from hashlib import sha1
import json
import sys
from pathlib import Path
from tempfile import TemporaryDirectory

from lua_boundary import server
from matrix import running
from wire import Connection


def exercise(binary, version, mode, whole):
    old, new = b"return 1", b"return 2"
    old_id, new_id = sha1(old).hexdigest(), sha1(new).hexdigest()
    with TemporaryDirectory() as tmp, server(binary, Path(tmp), mode) as port:
        with closing(Connection(port, version)) as client, closing(Connection(port, version)) as peer:
            assert client.request("SCRIPT", "LOAD", old) == ["$", old_id.encode().hex()]
            assert client.request("SET", "large", b"x" * (1024 * 1024)) == ["+", "OK"]
            assert client.request("EVAL", "return cjson.encode_number_precision(2)", 0)[0] == ":"
            old_precision = peer.request("EVAL", "return cjson.encode(1.234567)", 0)
            assert old_precision == ["$", b"1.2".hex()], old_precision
            assert client.request("MULTI") == ["+", "OK"]
            queued = [
                ("SCRIPT", "FLUSH", "ASYNC"),
                ("SCRIPT", "LOAD", new),
                ("EVAL", "return cjson.encode_number_precision(4)", 0),
                ("SET", "must-not-commit", "failed"),
            ]
            if whole:
                queued.insert(0, ("DBSIZE",))
            queued.extend([("GET", "large")] * 65)
            for command in queued:
                assert client.request(*command) == ["+", "QUEUED"], command
            client.sock.sendall(b"*1\r\n$4\r\nEXEC\r\n")
            # Never materialize the oversized response if it erroneously escapes.
            try:
                first = client.reader.readline(1024)
            except ConnectionResetError:
                first = b""
            assert first == b"" or first.startswith(b"-"), first
            assert peer.request("PING") == ["+", "PONG"]
            assert peer.request("SCRIPT", "EXISTS", old_id, new_id) == ["*", [[":", "1"], [":", "0"]]]
            assert peer.request("EVAL", "return cjson.encode(1.234567)", 0) == old_precision
            null = ["$", None] if version == 2 else ["_", ""]
            assert peer.request("GET", "must-not-commit") == null


def wal_failure(binary, version, mode, whole):
    """Only the disposable child gets a file-size limit and EFBIG."""
    launch = (
        "import os,resource,signal,sys; "
        "signal.signal(signal.SIGXFSZ,signal.SIG_IGN); "
        "resource.setrlimit(resource.RLIMIT_FSIZE,(65536,65536)); "
        "os.execv(sys.argv[1],sys.argv[1:])"
    )
    old, new = b"return 1", b"return 2"
    old_id, new_id = sha1(old).hexdigest(), sha1(new).hexdigest()
    with TemporaryDirectory() as tmp:
        path = Path(tmp)
        args = [sys.executable, "-c", launch, binary, "127.0.0.1:0", "4", str(path / "store")]
        if mode == "write":
            args.extend(["--appendfsync", "no", "--ack-after-write", "yes"])
        with running(args, path) as port:
            with closing(Connection(port, version)) as client, closing(Connection(port, version)) as peer:
                assert client.request("SET", "control", "healthy") == ["+", "OK"]
                assert client.request("SCRIPT", "LOAD", old) == ["$", old_id.encode().hex()]
                assert client.request("MULTI") == ["+", "OK"]
                ops = [("SCRIPT", "FLUSH"), ("SCRIPT", "LOAD", new),
                       ("SET", "failed", b"x" * (128 * 1024))]
                if whole:
                    ops.insert(0, ("DBSIZE",))
                for command in ops:
                    assert client.request(*command) == ["+", "QUEUED"]
                try:
                    result = client.request("EXEC")
                except (EOFError, ConnectionResetError):
                    result = None
                assert result is None or result[0] == "-", result
                cache = peer.request("SCRIPT", "EXISTS", old_id, new_id)
                assert cache == ["*", [[":", "1"], [":", "0"]]], (
                    result, cache, (path / "server.log").read_text(errors="replace"))
                log = (path / "server.log").read_text(errors="replace")
                caps = [
                    p.relative_to(path).as_posix() for p in (path / "store").rglob("*")
                    if p.is_file() and p.stat().st_size == 65536
                ]
                assert caps, (result, log)
                # The failed writer fences access to persisted data. The script
                # cache stays separately observable without touching the WAL.
                try:
                    fenced = peer.request("GET", "failed")
                except (EOFError, ConnectionResetError):
                    fenced = None
                assert fenced is None or fenced[0] == "-", (fenced, result, log)
        # After the process's file size limit is gone, recovery must see the
        # acknowledged prefix but not the torn frame.
        with server(binary, path, mode) as port, closing(Connection(port, version)) as peer:
            assert peer.request("GET", "control") == ["$", b"healthy".hex()]
            null = ["$", None] if version == 2 else ["_", ""]
            assert peer.request("GET", "failed") == null


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--nazo-server", required=True, type=lambda path: str(Path(path).resolve(strict=True)))
    parser.add_argument("--wal-failure", action="store_true")
    args = parser.parse_args()
    for version in (2, 3):
        for mode in ("write", "sync"):
            for whole in (False, True):
                if args.wal_failure:
                    wal_failure(args.nazo_server, version, mode, whole)
                    check = "wal_write_failure"
                else:
                    exercise(args.nazo_server, version, mode, whole)
                    check = "reply_limit_abort"
                print(json.dumps({"protocol": version, "mode": mode, "whole_store": whole,
                                  check: "pass"}))
