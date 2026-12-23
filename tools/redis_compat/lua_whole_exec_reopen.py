"""Check scoped EVAL guards and the acknowledged WAL prefix after process exit."""
import argparse
from contextlib import closing
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from lua_boundary import server
from lua_whole_exec import WRITE_PREFIX
from matrix import running
from wire import Connection


def reopen(binary, mode, version):
    with TemporaryDirectory() as tmp:
        directory = Path(tmp)
        argv = [binary, "127.0.0.1:0", "32", str(directory / "db")]
        if mode == "write":
            argv += ["--appendfsync", "no", "--ack-after-write", "yes"]
        with running(argv, directory, crash=True) as port, closing(Connection(port, version)) as client:
            assert client.request("MULTI") == ["+", "OK"]
            assert client.request("SET", "whole:in", "prefix") == ["+", "QUEUED"]
            assert client.request("DBSIZE") == ["+", "QUEUED"]
            assert client.request("EVAL", WRITE_PREFIX, 2, "whole:in", "whole:out") == ["+", "QUEUED"]
            assert client.request("EXEC") == ["*", [["+", "OK"], [":", "1"],
                                                    ["-", "TEST whole-store script error"]]]
        with running(argv, directory) as port, closing(Connection(port, version)) as client:
            assert client.request("MGET", "whole:in", "whole:out") == [
                "*", [["$", "707265666978"], ["$", "707265666978"]]]


def guards(binary, version):
    with TemporaryDirectory() as tmp, server(binary, Path(tmp), None) as port:
        with closing(Connection(port, version)) as client:
            assert client.request("FT.CREATE", "idx", "ON", "HASH", "PREFIX", 1, "ix:", "SCHEMA",
                                  "title", "TEXT") == ["+", "OK"]
            assert client.request("HSET", "ix:1", "title", "original") == [":", "1"]
            assert client.request("SET", "plain:large", b"x" * (1024 * 1024 + 1)) == ["+", "OK"]
            assert client.request("MULTI") == ["+", "OK"]
            operations = (
                ("DBSIZE",),
                ("EVAL", "return redis.call('HSET',KEYS[1],'title','changed')", 1, "ix:1"),
                ("EVAL", "return redis.call('SET',ARGV[1],'bad')", 0, "plain:missing"),
                ("EVAL_RO", "return redis.call('SET',KEYS[1],'bad')", 1, "plain:readonly"),
                ("EVAL_RO", "return redis.call('STRLEN',KEYS[1])", 1, "plain:large"),
                ("HGET", "ix:1", "title"),
            )
            for call in operations:
                assert client.request(*call) == ["+", "QUEUED"], call
            result = client.request("EXEC")
            assert result[0] == "*" and len(result[1]) == 6, result
            assert result[1][1] == [":", "0"], result
            for reply, reason in zip(result[1][2:4], ("undeclared key", "not allowed"), strict=True):
                assert reply[0] == "-" and reason in reply[1], result
            # Metadata-only reads do not materialize a large declared value.
            assert result[1][4] == [":", "1048577"], result
            assert result[1][5] == ["$", "6368616e676564"], result
            null = ["$", None] if version == 2 else ["_", ""]
            assert client.request("MGET", "plain:missing", "plain:readonly") == ["*", [null, null]]

            assert client.request("MULTI") == ["+", "OK"]
            assert client.request("FT.CREATE", "newidx", "ON", "HASH", "PREFIX", 1,
                                  "fresh:", "SCHEMA", "title", "TEXT") == ["+", "QUEUED"]
            assert client.request("EVAL", "return redis.call('HSET',KEYS[1],'title','new')",
                                  1, "fresh:1") == ["+", "QUEUED"]
            result = client.request("EXEC")
            assert result[0] == "*" and result[1][0] == ["+", "OK"], result
            assert result[1][1] == [":", "1"], result
            assert client.request("HGET", "fresh:1", "title") == ["$", "6e6577"]
            # The index created in the same EXEC must see the script's write.
            assert client.request("EVAL_RO",
                "return redis.call('FT.SEARCH','newidx','new','NOCONTENT')", 0) == [
                    "*", [[":", "1"], ["$", "66726573683a31"]]]


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--nazo-server", required=True, type=lambda path: str(Path(path).resolve(strict=True)))
    args = parser.parse_args()
    for version in (2, 3):
        guards(args.nazo_server, version)
        print(json.dumps({"guards": "passed", "protocol": version}))
        for mode in ("write", "sync"):
            reopen(args.nazo_server, mode, version)
            print(json.dumps({"reopen": "passed", "protocol": version, "mode": mode}))
