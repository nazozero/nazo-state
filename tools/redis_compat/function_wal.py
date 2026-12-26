#!/usr/bin/env python3
"""Qualify the Lua function catalog and staged hash edits in Write and Sync modes."""
import argparse
from contextlib import closing
import json
import os
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory

from function_standalone import NAME_REPLY, SOURCE
from matrix import running
from wire import Connection, recording

REPLACEMENT = b"""#!lua name=loop
redis.register_function('tick',function(keys,args)
    redis.call('SET',keys[1],args[1])
    return 100
end)
"""
OK = ["+", "OK"]


def stage(port, protocol, commands):
    with recording() as rows:
        client = Connection(port, protocol)
        try:
            for args, expected in commands:
                reply = client.request(*args)
                if expected is None:
                    assert reply[0] == "-", (args, reply)
                else:
                    assert reply == expected, (args, reply, expected)
        finally:
            client.close()
    return rows


def bulk(text):
    return ["$", text.encode().hex()]


def lifecycle(command, directory, protocol):
    result = {}
    with running(command, directory, crash=True) as port:
        result["create"] = stage(port, protocol, (
            (("FUNCTION", "LOAD", SOURCE), NAME_REPLY),
            (("FCALL", "tick", 1, "marker", "first"), [":", "1"]),
            (("FCALL", "tick", 1, "marker", "second"), [":", "2"]),
        ))
    assert not (directory / "dump.rdb").exists()
    with running(command, directory, crash=True) as port:
        result["reopen-replace"] = stage(port, protocol, (
            (("GET", "marker"), bulk("second")),
            (("FCALL", "tick", 1, "marker", "recovered"), [":", "1"]),
            (("FUNCTION", "LOAD", "REPLACE", REPLACEMENT), NAME_REPLY),
        ))
    with running(command, directory, crash=True) as port:
        result["reopen-delete"] = stage(port, protocol, (
            (("GET", "marker"), bulk("recovered")),
            (("FCALL", "tick", 1, "marker", "new"), [":", "100"]),
            (("FUNCTION", "DELETE", "loop"), OK),
        ))
    with running(command, directory, crash=True) as port:
        result["reopen-deleted"] = stage(port, protocol, (
            (("GET", "marker"), bulk("new")),
            (("FCALL", "tick", 1, "marker", "must-not-run"), None),
            (("FUNCTION", "LIST"), ["*", []]),
            (("GET", "marker"), bulk("new")),
        ))
    assert not (directory / "dump.rdb").exists()
    return result


def failure(command, directory, protocol, store, probe, mutation, queued=False):
    env = dict(os.environ, LD_PRELOAD=str(probe), NAZO_WRITE_DIR=str(store),
               NAZO_WRITE_PHASE="eio")
    with running(command, directory, crash=True, env=env) as port:
        with closing(Connection(port, protocol)) as peer:
            # A different, valid bundle lets RESTORE change the live owner, not
            # just rewrite the same bytes. Build it while the writer is healthy.
            assert peer.request("FUNCTION", "LOAD", REPLACEMENT) == NAME_REPLY
            tag, replacement = peer.request("FUNCTION", "DUMP")
            assert tag == "$" and replacement
            assert peer.request("FUNCTION", "LOAD", "REPLACE", SOURCE) == NAME_REPLY
            assert peer.request("FCALL", "tick", 1, "marker", "committed") == [":", "1"]
            request = {
                "load": ("LOAD", "REPLACE", REPLACEMENT),
                "restore": ("RESTORE", bytes.fromhex(replacement), "FLUSH"),
                "delete": ("DELETE", "loop"),
                "flush-sync": ("FLUSH", "SYNC"),
                "flush-async": ("FLUSH", "ASYNC"),
            }[mutation]
            original = peer.request("FUNCTION", "LIST", "WITHCODE")
            assert original[0] == "*" and len(original[1]) == 1
            (store / "armed").touch()
            with recording() as failed, closing(Connection(port, protocol)) as client:
                if queued:
                    assert client.request("MULTI") == OK
                    assert client.request("SET", "marker", "must-not-publish") == ["+", "QUEUED"]
                    assert client.request("FUNCTION", *request) == ["+", "QUEUED"]
                try:
                    reply = client.request("EXEC") if queued else client.request("FUNCTION", *request)
                except (EOFError, ConnectionResetError):
                    pass
                else:
                    assert reply[0] == "-", reply
            event = (store / "events").read_text()
            assert event == "header-fault\n", event
            # LIST is served by the live VM owner, not from the fenced WAL.
            # Reopening alone would miss an unacknowledged live publication.
            live = peer.request("FUNCTION", "LIST", "WITHCODE")
            assert live == original, (
                f"FUNCTION {mutation} changed the live owner before WAL confirmation",
                protocol,
            )
    with running(command, directory, crash=True) as port:
        after = stage(port, protocol, (
            (("GET", "marker"), bulk("committed")),
            (("FUNCTION", "LIST", "WITHCODE"), original),
            (("FCALL", "tick", 1, "marker", "old-source"), [":", "1"]),
        ))
    return dict(original=original, failed=failed, live=live, after=after, injection=event.strip())


def hash_edits(command, directory, protocol, store, probe):
    """A script error keeps its success prefix; WAL failure cannot publish it."""
    first, second = "hash:left", "hash:right"
    env = dict(os.environ, LD_PRELOAD=str(probe), NAZO_WRITE_DIR=str(store),
               NAZO_WRITE_PHASE="eio")
    patch = """
        redis.call('HSET',KEYS[1],'a',ARGV[1])
        redis.call('HSET',KEYS[2],'b',ARGV[1])
    """
    with running(command, directory, crash=True) as port:
        committed = stage(port, protocol, (
            (("EVAL", patch + "error('after edits')", 2, first, second, "committed"), None),
            (("HGET", first, "a"), bulk("committed")),
            (("HGET", second, "b"), bulk("committed")),
        ))
    with running(command, directory, crash=True, env=env) as port:
        before = stage(port, protocol, (
            (("HGET", first, "a"), bulk("committed")),
            (("HGET", second, "b"), bulk("committed")),
        ))
        (store / "armed").touch()
        with recording() as failed:
            client = Connection(port, protocol)
            try:
                try:
                    reply = client.request("EVAL", patch + "return 'success'", 2,
                                           first, second, "must-not-publish")
                except (EOFError, ConnectionResetError):
                    pass
                else:
                    assert reply[0] == "-", reply
            finally:
                client.close()
        event = (store / "events").read_text()
        assert event == "header-fault\n", event
    with running(command, directory, crash=True) as port:
        after = stage(port, protocol, (
            (("HGET", first, "a"), bulk("committed")),
            (("HGET", second, "b"), bulk("committed")),
        ))
    return dict(committed=committed, before=before, failed=failed,
                after=after, injection=event.strip())


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--nazo-server", required=True, type=lambda x: Path(x).resolve())
    parser.add_argument("--output", required=True, type=Path)
    args = parser.parse_args()
    source = Path(__file__).resolve().parents[1] / "acceptance/write_contract_probe.c"
    rows = []
    with TemporaryDirectory(prefix="lua-fn-wal-") as tmp:
        root = Path(tmp)
        probe = root / "probe.so"
        subprocess.run(["cc", "-Wall", "-Wextra", "-Werror", "-shared", "-fPIC",
                        str(source), "-o", str(probe)], check=True)
        for protocol in (2, 3):
            for mode, options in (
                ("write", ["--appendfsync", "no", "--ack-after-write", "yes"]),
                ("sync", []),
            ):
                for case, mutation in (
                    (lifecycle, None),
                    (hash_edits, None),
                    *((failure, m) for m in ("load", "restore", "delete", "flush-sync", "flush-async")),
                    *((failure, f"exec-{m}") for m in ("load", "restore", "delete", "flush-sync", "flush-async")),
                ):
                    label = mutation or case.__name__
                    directory = root / f"{protocol}-{mode}-{label}"
                    directory.mkdir()
                    store = directory / "store"
                    cmd = [args.nazo_server, "127.0.0.1:0", "32", store, *options]
                    if mutation is not None:
                        queued = mutation.startswith("exec-")
                        observed = case(cmd, directory, protocol, store, probe,
                                        mutation.removeprefix("exec-"), queued)
                    elif case is lifecycle:
                        observed = case(cmd, directory, protocol)
                    else:
                        observed = case(cmd, directory, protocol, store, probe)
                    rows.append(dict(mode=mode, protocol=protocol, case=label,
                                     observations=observed))
    args.output.write_text(json.dumps(rows, indent=2) + "\n")
    print(f"{len(rows)} Lua WAL checks passed")


if __name__ == "__main__":
    main()
