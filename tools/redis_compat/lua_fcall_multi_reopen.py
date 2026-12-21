"""Test queued function effects across process kill and reopen, without an oracle."""
import argparse
from contextlib import closing
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from lua_fcall_multi import SOURCE
from matrix import running
from wire import Connection

def reopen(binary, mode, version):
    with TemporaryDirectory() as tmp:
        directory = Path(tmp)
        command = [str(binary), "127.0.0.1:0", "32", str(directory / "db")]
        if mode == "write":
            command += ["--appendfsync", "no", "--ack-after-write", "yes"]
        with running(command, directory, crash=True) as port, closing(Connection(port, version)) as client:
            assert client.request("FUNCTION", "LOAD", SOURCE) == ["$", "717565756564"]
            assert client.request("MULTI") == ["+", "OK"]
            assert client.request("SET", "f:input", "before") == ["+", "QUEUED"]
            assert client.request("FCALL", "q_write", 2, "f:input", "f:out", "after") == ["+", "QUEUED"]
            assert client.request("EXEC") == ["*", [["+", "OK"], ["-", "TEST queued function error"]]]
        with running(command, directory) as port, closing(Connection(port, version)) as client:
            # The first post-restart FCALL lazily restores the library outside row locks.
            assert client.request("MULTI") == ["+", "OK"]
            assert client.request("FCALL_RO", "q_read", 1, "f:out") == ["+", "QUEUED"]
            assert client.request("EXEC") == ["*", [["$", "6166746572"]]]


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--nazo-server", required=True, type=lambda path: Path(path).resolve(strict=True))
    options = parser.parse_args()
    for mode in ("write", "sync"):
        for version in (2, 3):
            reopen(options.nazo_server, mode, version)
            print(json.dumps({"mode": mode, "protocol": version, "process_reopen": "pass"}))
