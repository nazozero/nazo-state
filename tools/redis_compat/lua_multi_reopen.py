"""Nazo-State: ACKed queued Lua effects survive process kill and reopen."""
import argparse
from contextlib import closing
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from matrix import running
from wire import Connection


def check(binary, mode, version):
    with TemporaryDirectory() as tmp:
        directory = Path(tmp)
        command = [str(binary), "127.0.0.1:0", "32", str(directory / "store")]
        if mode == "write":
            command += ["--appendfsync", "no", "--ack-after-write", "yes"]
        with (running(command, directory, crash=True) as port,
              closing(Connection(port, version)) as client,
              closing(Connection(port, version)) as peer):
            assert client.request("MULTI") == ["+", "OK"]
            assert client.request("SET", "reopen:input", "before") == ["+", "QUEUED"]
            assert client.request("EVAL", """
                if redis.call('GET',KEYS[1]) ~= 'before' then error('missing input') end
                redis.call('SET',KEYS[2],'after')
                return redis.error_reply('TEST script error')
            """, 2, "reopen:input", "reopen:output") == ["+", "QUEUED"]
            assert client.request("GET", "reopen:output") == ["+", "QUEUED"]
            assert client.request("EXEC") == ["*", [
                ["+", "OK"], ["-", "TEST script error"], ["$", "6166746572"]]]
            assert client.request("WATCH", "reopen:watch") == ["+", "OK"]
            assert client.request("MULTI") == ["+", "OK"]
            assert client.request("EVAL", "return redis.call('SET',KEYS[1],'invalid')",
                                  1, "reopen:never") == ["+", "QUEUED"]
            assert peer.request("SET", "reopen:watch", "external") == ["+", "OK"]
            assert client.request("EXEC") == (["*", None] if version == 2 else ["_", ""])
        with running(command, directory) as port, closing(Connection(port, version)) as client:
            null = ["$", None] if version == 2 else ["_", ""]
            assert client.request("MGET", "reopen:input", "reopen:output", "reopen:never",
                                  "reopen:watch") == ["*", [
                                      ["$", "6265666f7265"], ["$", "6166746572"],
                                      null, ["$", "65787465726e616c"]]]
    return {"mode": mode, "protocol": version, "process_reopen": "pass"}


def boundaries(binary):
    with TemporaryDirectory() as tmp:
        directory = Path(tmp)
        command = [str(binary), "127.0.0.1:0", "32"]
        with running(command, directory) as port, closing(Connection(port, 2)) as client:
            assert client.request("MULTI") == ["+", "OK"]
            assert client.request("SET", "other", "queued") == ["+", "QUEUED"]
            assert client.request("EVAL", "return redis.call('GET',ARGV[1])",
                                  0, "other") == ["+", "QUEUED"]
            assert client.request("EVAL_RO", "return redis.call('SET',KEYS[1],'bad')",
                                  1, "other") == ["+", "QUEUED"]
            assert client.request("GET", "other") == ["+", "QUEUED"]
            reply = client.request("EXEC")
            assert reply[0] == "*" and len(reply[1]) == 4, reply
            assert reply[1][1][0] == "-" and "undeclared key" in reply[1][1][1], reply
            assert reply[1][2][0] == "-" and "not allowed" in reply[1][2][1], reply
            assert reply[1][3] == ["$", "717565756564"], reply
            assert client.request("MULTI") == ["+", "OK"]
            assert client.request("SET", "large", b"x" * (1024 * 1024 + 1)) == ["+", "QUEUED"]
            assert client.request("EVAL_RO", "return redis.call('STRLEN',KEYS[1])",
                                  1, "large") == ["+", "QUEUED"]
            assert client.request("EVAL_RO", "return redis.call('GET',KEYS[1])",
                                  1, "large") == ["+", "QUEUED"]
            assert client.request("GET", "absent") == ["+", "QUEUED"]
            reply = client.request("EXEC")
            # STRLEN reads only a fixed-size projection; GET would transfer
            # the oversized value to Lua. The actual data materialization,
            # not the underlying row size alone, controls admission.
            assert reply[0] == "*" and len(reply[1]) == 4, reply
            assert reply[1][:2] == [["+", "OK"], [":", "1048577"]], reply
            assert reply[1][2][0] == "-" and reply[1][2][1].startswith(
                "ERR script key exceeds the configured value limit"), reply
            assert reply[1][3] == ["$", None], reply


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--nazo-server", required=True, type=lambda p: Path(p).resolve(strict=True))
    args = parser.parse_args()
    boundaries(args.nazo_server)
    print(json.dumps({"boundaries": "pass", "reopen": [
        check(args.nazo_server, mode, version)
        for mode in ("write", "sync") for version in (2, 3)]}))
