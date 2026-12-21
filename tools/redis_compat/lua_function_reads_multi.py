"""Compare queued read-only FUNCTION controls with Redis 8.12."""
import argparse
from contextlib import closing
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from function_standalone import start
from lua_boundary import server
from wire import Connection

SOURCE = b"#!lua name=loop\nredis.register_function('tick',function() return 7 end)"
OK = ["+", "OK"]
QUEUED = ["+", "QUEUED"]
READS = (
    ("FUNCTION", "LIST", "WITHCODE", "LIBRARYNAME", "Lo*"),
    ("FUNCTION", "LIST", "LIBRARYNAME", "not-here"),
    ("FUNCTION", "STATS"),
    ("FUNCTION", "DUMP"),
    ("FUNCTION", "HELP"),
    ("FUNCTION", "LIST", "LIBRARYNAME"),
    ("FUNCTION", "LIST", "WITHCODE", "WITHCODE"),
    ("FUNCTION", "LIST", "bad\r\nflag"),
    ("FCALL", "tick", 0),
)


def load(client):
    assert client.request("FUNCTION", "LOAD", SOURCE) == ["$", b"loop".hex()]


def exercise(port, version, whole):
    with closing(Connection(port, version)) as client, closing(Connection(port, version)) as peer:
        cold_help = client.request("FUNCTION", "HELP")
        for verb in ("HELP", "STATS", "DUMP"):
            assert client.request("MULTI") == OK
            bad = client.request("FUNCTION", verb, "extra")
            assert bad == ["-", f"ERR wrong number of arguments for 'function|{verb.lower()}' command"], bad
            assert client.request("EXEC") == ["-", "EXECABORT Transaction discarded because of previous errors."]
        assert client.request("MULTI") == OK
        for read in ("DUMP", "HELP", "STATS"):
            assert client.request("FUNCTION", read) == QUEUED
        assert client.request("EXEC") == ["*", [
            client.request("FUNCTION", "DUMP"), cold_help, client.request("FUNCTION", "STATS"),
        ]]
        load(client)
        assert client.request("SET", "watched", "old") == OK
        assert client.request("WATCH", "watched") == OK
        assert client.request("MULTI") == OK
        if whole:
            assert client.request("DBSIZE") == QUEUED
        assert client.request("FUNCTION", "DUMP") == QUEUED
        assert peer.request("SET", "watched", "new") == OK
        assert client.request("EXEC") == (["*", None] if version == 2 else ["_", ""])
        assert cold_help[0] == "*" and all(item[0] == "+" for item in cold_help[1])
        assert client.request("MULTI") == OK
        commands = ([("DBSIZE",)] if whole else []) + [
            ("SET", "same-transaction", "before"), *READS, ("GET", "same-transaction"),
        ]
        for request in commands:
            got = client.request(*request)
            assert got == QUEUED, (request, got)
        # A peer replaces the library after queue admission. Reads and FCALL
        # must observe the owner at EXEC time, not a queue-time snapshot.
        replacement = SOURCE.replace(b"return 7", b"return 11")
        assert peer.request("FUNCTION", "LOAD", "REPLACE", replacement) == ["$", b"loop".hex()]
        tag, actual = client.request("EXEC")
        assert tag == "*" and len(actual) == len(commands), actual
        if whole:
            assert actual.pop(0) == [":", "1"]
        assert actual.pop(0) == OK
        assert actual.pop() == ["$", b"before".hex()]
        assert actual[-1] == [":", "11"], actual[-1]
        assert actual[4] == cold_help
        actual[4] = "help matches standalone"
        return actual


def acl(port, version, whole):
    with closing(Connection(port, version)) as admin, closing(Connection(port, version)) as client:
        assert admin.request("ACL", "SETUSER", "reader", "on", ">demo", "~*", "-@all",
                             "+multi", "+exec", "+dbsize", "+function|list", "+function|dump") == OK
        assert client.request("AUTH", "reader", "demo") == OK
        assert client.request("MULTI") == OK
        if whole:
            assert client.request("DBSIZE") == QUEUED
        assert client.request("FUNCTION", "LIST") == QUEUED
        assert client.request("FUNCTION", "DUMP") == QUEUED
        assert admin.request("ACL", "SETUSER", "reader", "-function|dump") == OK
        tag, actual = client.request("EXEC")
        assert tag == "*" and len(actual) == (3 if whole else 2), actual
        if whole:
            assert actual.pop(0) == [":", "0"]
        assert actual[0] == ["*", []], actual
        assert actual[1][0] == "-" and actual[1][1].startswith("NOPERM"), actual
        return ["empty list", "ACL denied revoked dump"]


def collect(binary, for_redis, modes, exercise_case, rows):
    for version in (2, 3):
        for whole in (False, True):
            for mode in modes:
                with TemporaryDirectory() as root:
                    directory = Path(root)
                    launch = (start(binary, directory, True) if for_redis
                              else server(binary, directory, None if mode == "memory" else mode))
                    with launch as port:
                        value = exercise_case(port, version, whole)
                        rows[str((version, whole, mode, exercise_case.__name__))] = value


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--redis-server", required=True, type=lambda x: str(Path(x).resolve(strict=True)))
    parser.add_argument("--nazo-server", type=lambda x: str(Path(x).resolve(strict=True)))
    parser.add_argument("--output", required=True, type=Path)
    args = parser.parse_args()
    reference, candidate = {}, {}
    for case in (exercise, acl):
        collect(args.redis_server, True, ("reference",), case, reference)
        if args.nazo_server is not None:
            collect(args.nazo_server, False, ("memory", "write", "sync"), case, candidate)
    if candidate:
        for key, got in candidate.items():
            for mode in ("memory", "write", "sync"):
                key = key.replace(f"'{mode}'", "'reference'")
            want = reference[key]
            assert want == got, (key, want, got)
    args.output.write_text(json.dumps(dict(reference=reference, candidate=candidate), indent=2) + "\n")
    print(f"Lua FUNCTION read controls: {len(reference)} Redis, {len(candidate)} Nazo cases")


if __name__ == "__main__":
    main()
