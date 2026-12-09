#!/usr/bin/env python3
"""Redis authentication, selectors, live rule changes, Lua and EXEC observations."""
import argparse
from contextlib import ExitStack
import json
from pathlib import Path
import tempfile

from replica import process
from topology import Fixture, free_port, request, wait_for
from wire import Connection


def launch(stack, binary, candidate, password=None, aclfile=None):
    root = Path(stack.enter_context(tempfile.TemporaryDirectory()))
    options = []
    if password is not None:
        options += ["--requirepass", password]
    if aclfile is not None:
        path = root / "users.acl"
        path.write_text(aclfile)
        options += ["--aclfile", str(path)]
    if candidate:
        port = free_port()
        process(stack, [binary, f"127.0.0.1:{port}", "16", str(root / "db"), "sync", *options], root)
        wait_for(lambda: request(port, "PING")[0] in ("+", "-"))
    elif password is None:
        port, _ = Fixture(binary, None, stack).start(options, root)
    else:
        port = free_port()
        process(stack, [binary, "--bind", "127.0.0.1", "--port", str(port), "--dir", str(root),
                        "--save", "", *options], root)
        wait_for(lambda: request(port, "PING")[0] in ("+", "-"))
    return port


def exercise(port, protocol):
    admin, client = Connection(port, protocol), Connection(port, protocol)
    observations = []
    def call(connection, *args):
        result = connection.request(*args)
        observations.append(result)
        return result
    try:
        for command in [("ACL",), ("ACL", "GETUSER"), ("ACL", "UNKNOWN"),
                        ("ACL", "WHOAMI"), ("ACL", "GETUSER", "default"),
                        ("AUTH", "anything"), ("AUTH", "default", "anything"),
                        ("ACL", "SETUSER", "reader"), ("ACL", "GETUSER", "reader"),
                        ("ACL", "SETUSER", "reader", "on", ">secret", "+get", "invalid"),
                        ("ACL", "GETUSER", "reader"),
                        ("ACL", "SETUSER", "reader", "reset", "on", ">secret", "~cache:*",
                         "+get", "+set", "+mget", "+multi", "+exec", "+eval", "+acl|whoami", "+ping"),
                        ("ACL", "GETUSER", "reader"),
                        ("SET", "cache:a", "old"), ("SET", "private", "hidden"),
                        ("ACL", "DRYRUN", "reader", "GET", "cache:a"),
                        ("ACL", "DRYRUN", "reader", "GET", "private"),
                        ("ACL", "DRYRUN", "reader", "DEL", "cache:a")]:
            call(admin, *command)
        for command in [("AUTH", "reader", "wrong"), ("AUTH", "reader", "secret"),
                        ("ACL", "WHOAMI"), ("GET", "cache:a"), ("GET", "private"),
                        ("GET", "CACHE:a"), ("DEL", "cache:a"),
                        ("MGET", "cache:a", "private"),
                        ("EVAL", "return redis.pcall('get','private')['err']", 0),
                        ("EVAL", "return redis.pcall('del','cache:a')['err']", 0),
                        ("MULTI",), ("SET", "cache:a", "rejected"), ("GET", "cache:a")]:
            call(client, *command)
        call(admin, "ACL", "SETUSER", "reader", "-set")
        call(client, "EXEC")
        call(admin, "GET", "cache:a")
        call(admin, "ACL", "SETUSER", "reader", "resetkeys", "%R~read:*", "%W~write:*")
        call(admin, "ACL", "SETUSER", "reader", "+set")
        for command in [("GET", "read:key"), ("SET", "read:key", "rejected"),
                        ("GET", "write:key"), ("SET", "write:key", "accepted")]:
            call(client, *command)
        call(admin, "ACL", "SETUSER", "reader", "(+get ~other:*)")
        call(client, "GET", "other:key")
        call(client, "SET", "other:key", "rejected")
        call(admin, "ACL", "GETUSER", "reader")
        call(admin, "ACL", "SETUSER", "reader", "clearselectors")
        call(client, "GET", "other:key")
        call(admin, "ACL", "SETUSER", "reader", "+publish", "&allowed:*")
        call(client, "PUBLISH", "allowed:channel", "value")
        call(client, "PUBLISH", "private:channel", "value")
        call(admin, "ACL", "LOG", "RESET")
        call(admin, "ACL", "LOG")
        call(admin, "ACL", "LOAD")
        call(admin, "ACL", "SAVE")
        call(admin, "ACL", "DELUSER", "default")
        call(admin, "ACL", "DELUSER", "missing")
        for bits in (1, 3, 4, 8, 255, 256, 4096):
            reply = admin.request("ACL", "GENPASS", bits)
            value = bytes.fromhex(reply[1])
            assert reply[0] == "$" and len(value) == (bits + 3) // 4
            assert all(chr(c) in "0123456789abcdef" for c in value)
        return observations
    finally:
        client.close()
        admin.close()


def password_case(port):
    client = Connection(port)
    observations = []
    try:
        for command in [("PING",), ("AUTH", "wrong"), ("GET", "key"),
                        ("HELLO", 3), ("AUTH", "secret"), ("PING",),
                        ("ACL", "WHOAMI"), ("SET", "key", "value"), ("GET", "key"),
                        ("RESET",), ("GET", "key"), ("AUTH", "default", "secret"), ("GET", "key")]:
            observations.append(client.request(*command))
        return observations
    finally:
        client.close()


def run(candidate, reference):
    totals = []
    for protocol in (2, 3):
        with ExitStack() as stack:
            expected = exercise(launch(stack, reference, False), protocol)
            actual = exercise(launch(stack, candidate, True), protocol)
            differences = [(i, a, b) for i, (a, b) in enumerate(zip(actual, expected)) if a != b]
            assert not differences, (protocol, differences)
            assert len(actual) == len(expected)
            totals.append({"protocol": protocol, "observations": len(actual)})
    with ExitStack() as stack:
        expected = password_case(launch(stack, reference, False, "secret"))
        actual = password_case(launch(stack, candidate, True, "secret"))
        assert expected == actual, list(enumerate(zip(actual, expected)))
    return {"authorization": totals, "requirepass_and_reset": len(actual),
            "lua_dynamic_key_permissions": True, "exec_live_permissions": True,
            "readonly_writeonly_patterns_and_selectors": True, "secure_genpass_lengths": 7}


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--candidate", type=Path, required=True)
    parser.add_argument("--reference", type=Path, required=True)
    args = parser.parse_args()
    print(json.dumps(run(args.candidate.resolve(), args.reference.resolve()), indent=2))
