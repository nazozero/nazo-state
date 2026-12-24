"""Test queued function effects across process kill and reopen, without an oracle."""
import argparse
from contextlib import closing
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from lua_boundary import server
from lua_fcall_multi import SOURCE
from matrix import running
from wire import Connection

def reopen(binary, mode, version, *, whole=False):
    with TemporaryDirectory() as tmp:
        directory = Path(tmp)
        command = [str(binary), "127.0.0.1:0", "32", str(directory / "db")]
        if mode == "write":
            command += ["--appendfsync", "no", "--ack-after-write", "yes"]
        with running(command, directory, crash=True) as port, closing(Connection(port, version)) as client:
            assert client.request("FUNCTION", "LOAD", SOURCE) == ["$", "717565756564"]
            assert client.request("MULTI") == ["+", "OK"]
            if whole:
                assert client.request("DBSIZE") == ["+", "QUEUED"]
            assert client.request("SET", "f:input", "before") == ["+", "QUEUED"]
            assert client.request("FCALL", "q_write", 2, "f:input", "f:out", "after") == ["+", "QUEUED"]
            prefix = [[":", "0"]] if whole else []
            assert client.request("EXEC") == ["*", prefix + [["+", "OK"], ["-", "TEST queued function error"]]]
        with running(command, directory) as port, closing(Connection(port, version)) as client:
            # The first post-restart FCALL lazily restores the library outside row locks.
            assert client.request("MULTI") == ["+", "OK"]
            if whole:
                assert client.request("DBSIZE") == ["+", "QUEUED"]
            assert client.request("FCALL_RO", "q_read", 1, "f:out") == ["+", "QUEUED"]
            prefix = [[":", "2"]] if whole else []
            assert client.request("EXEC") == ["*", prefix + [["$", "6166746572"]]]


def checkpoint_reopen(binary, mode, version):
    # The function catalog and user writes must both survive the FIX1 cut and
    # acknowledged suffix, without requiring an additional explicit sync.
    library = """#!lua name=checkpoint_suffix
redis.register_function('suffix_write', function(keys,args)
    return redis.call('SET',keys[1],args[1])
end)
"""
    with TemporaryDirectory() as tmp:
        directory = Path(tmp)
        command = [str(binary), "127.0.0.1:0", "32", str(directory / "db")]
        if mode == "write":
            command += ["--appendfsync", "no", "--ack-after-write", "yes"]
        with running(command, directory, crash=True) as port, closing(Connection(port, version)) as client:
            assert client.request("FUNCTION", "LOAD", SOURCE) == ["$", "717565756564"]
            assert client.request("FCALL", "q_write", 1, "f:before", "first") == ["-", "TEST queued function error"]
            assert client.request("NZCHECKPOINT") == ["+", "OK"]
            assert client.request("FUNCTION", "LOAD", library) == ["$", "636865636b706f696e745f737566666978"]
            assert client.request("MULTI") == ["+", "OK"]
            assert client.request("FCALL", "suffix_write", 1, "f:after", "second") == ["+", "QUEUED"]
            assert client.request("EXEC") == ["*", [["+", "OK"]]]
        with running(command, directory) as port, closing(Connection(port, version)) as client:
            assert client.request("FCALL_RO", "q_read", 1, "f:before") == ["$", "6669727374"]
            assert client.request("FCALL_RO", "q_read", 1, "f:after") == ["$", "7365636f6e64"]
            assert client.request("FCALL", "suffix_write", 1, "f:third", "third") == ["+", "OK"]
            assert client.request("GET", "f:third") == ["$", "7468697264"]


def guards(binary, version):
    source = """#!lua name=guards
redis.register_function('g_write',function(keys,args)
    return redis.call('SET',keys[1] or args[1],'changed')
end)
redis.register_function('g_hash',function(keys,args)
    return redis.call('HSET',keys[1],'title','changed')
end)
redis.register_function{function_name='g_read',flags={'no-writes'},
callback=function(keys) return redis.call('STRLEN',keys[1]) end}
"""
    with TemporaryDirectory() as tmp, server(str(binary), Path(tmp), None) as port:
        with closing(Connection(port, version)) as client:
            assert client.request("FUNCTION", "LOAD", source) == ["$", "677561726473"]
            assert client.request("FT.CREATE", "idx", "ON", "HASH", "PREFIX", 1, "ix:", "SCHEMA",
                                  "title", "TEXT") == ["+", "OK"]
            assert client.request("HSET", "ix:1", "title", "original") == [":", "1"]
            assert client.request("SET", "huge", b"x" * (1024 * 1024 + 1)) == ["+", "OK"]
            assert client.request("MULTI") == ["+", "OK"]
            for call in (
                ("DBSIZE",),
                ("FCALL", "g_hash", 1, "ix:1"),
                ("FCALL", "g_write", 0, "missing"),
                ("FCALL_RO", "g_write", 1, "readonly"),
                ("FCALL_RO", "g_read", 1, "huge"),
                ("HGET", "ix:1", "title"),
            ):
                assert client.request(*call) == ["+", "QUEUED"], call
            result = client.request("EXEC")
            assert result[0] == "*" and len(result[1]) == 6, result
            assert result[1][1] == [":", "0"], result
            for item, reason in zip(result[1][2:4], ("undeclared key", "write flag"), strict=True):
                assert item[0] == "-" and reason in item[1], result
            assert result[1][4] == [":", "1048577"], result
            assert result[1][5] == ["$", "6368616e676564"], result

            assert client.request("MULTI") == ["+", "OK"]
            assert client.request("FT.CREATE", "newidx", "ON", "HASH", "PREFIX", 1,
                                  "fresh:", "SCHEMA", "title", "TEXT") == ["+", "QUEUED"]
            assert client.request("FCALL", "g_hash", 1, "fresh:1") == ["+", "QUEUED"]
            result = client.request("EXEC")
            assert result[0] == "*" and result[1][0] == ["+", "OK"], result
            assert result[1][1] == [":", "1"], result
            assert client.request("HGET", "fresh:1", "title") == ["$", "6368616e676564"]
            null = ["$", None] if version == 2 else ["_", ""]
            assert client.request("MGET", "missing", "readonly") == ["*", [null] * 2]
            assert client.request("EVAL_RO",
                "return redis.call('FT.SEARCH','newidx','changed','NOCONTENT')", 0) == [
                    "*", [[":", "1"], ["$", "66726573683a31"]]]


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--nazo-server", required=True, type=lambda path: Path(path).resolve(strict=True))
    parser.add_argument("--whole", action="store_true")
    options = parser.parse_args()
    if options.whole:
        for version in (2, 3):
            guards(options.nazo_server, version)
            print(json.dumps({"protocol": version, "guards": "pass"}))
    for mode in ("write", "sync"):
        for version in (2, 3):
            reopen(options.nazo_server, mode, version, whole=options.whole)
            print(json.dumps({"mode": mode, "protocol": version, "process_reopen": "pass"}))
            checkpoint_reopen(options.nazo_server, mode, version)
            print(json.dumps({"mode": mode, "protocol": version, "checkpoint_reopen": "pass"}))
