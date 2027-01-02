#!/usr/bin/env python3
"""Targeted standalone FUNCTION/FCALL and cross-process RDB verification."""
import argparse
import json
import shutil
import socket
from pathlib import Path
from tempfile import TemporaryDirectory

from servers import running
from wire import Connection

SOURCE = b"""#!lua name=loop
local n = 0
local c
redis.register_function('tick',function(keys,args)
    c=c or redis.call
    n=n+1
    c('SET',keys[1],args[1])
    return n
end)
"""
NAME_REPLY = ["$", "6c6f6f70"]


def start(binary, directory, redis):
    if not redis:
        return running([binary, "127.0.0.1:0", "32"], directory)
    with socket.socket() as reservation:
        reservation.bind(("127.0.0.1", 0))
        port = reservation.getsockname()[1]
    return running([binary, "--bind", "127.0.0.1", "--port", str(port),
                    "--save", "", "--logfile", str(directory / "redis.log")],
                   directory, port)


def test_pair(source, target, protocol, source_redis, target_redis):
    with TemporaryDirectory() as tmp:
        base = Path(tmp)
        src = base / "source"
        dst = base / "target"
        src.mkdir()
        dst.mkdir()
        with start(source, src, source_redis) as port:
            a, b = Connection(port, protocol), Connection(port, protocol)
            try:
                help_reply = a.request("SCRIPT", "HELP")
                assert help_reply[0] == "*" and len(help_reply[1]) > 1, help_reply
                assert all(line[0] == "+" for line in help_reply[1]), help_reply
                info = a.request("COMMAND", "INFO", "SCRIPT|HELP")
                assert info[0] == "*" and info[1][0][0] == "*", info
                for verb in ("FCALL", "FCALL_RO"):
                    missing = a.request(verb, "absent", 0)
                    assert missing == ["-", "ERR Function not found"], missing
                invalid = b"#!lua name=wrong\nlocal get=redis.call\nredis.register_function('never',function() return get end)"
                registration_error = a.request("FUNCTION", "LOAD", invalid)
                assert registration_error[0] == "-", registration_error
                assert a.request("FUNCTION", "LOAD", SOURCE) == NAME_REPLY
                function_list = a.request("FUNCTION", "LIST", "LIBRARYNAME", "LO*", "WITHCODE")
                def bulk(s):
                    return ["$", s.hex()]
                def mapping(pairs):
                    if protocol == 3:
                        return ["%", sorted([[bulk(k), v] for k, v in pairs], key=lambda pair: pair[0][1])]
                    return ["*", [part for k, v in pairs for part in (bulk(k), v)]]
                callback = mapping([
                    (b"name", bulk(b"tick")),
                    (b"description", ["_", ""] if protocol == 3 else ["$", None]),
                    (b"flags", ["~" if protocol == 3 else "*", []]),
                ])
                library = mapping([
                    (b"library_name", bulk(b"loop")),
                    (b"engine", bulk(b"LUA")),
                    (b"functions", ["*", [callback]]),
                    (b"library_code", bulk(SOURCE)),
                ])
                assert function_list == ["*", [library]], function_list
                first = a.request("FCALL", "tick", 1, "marker", "first")
                second = b.request("FCALL", "tick", 1, "marker", "second")
                assert first == [":", "1"] and second == [":", "2"], (first, second)
                failure = a.request("FUNCTION", "LOAD", "REPLACE",
                                    b"#!lua name=loop\nerror('no publish')")
                assert failure[0] == "-", failure
                third = b.request("FCALL", "tick", 1, "marker", "persisted")
                assert third == [":", "3"], third
                assert a.request("ACL", "SETUSER", "blocked", "on", ">test-password",
                                 "~*", "-@all", "+fcall", "+get") == ["+", "OK"]
                restricted = Connection(port, 2)
                try:
                    assert restricted.request("AUTH", "blocked", "test-password") == ["+", "OK"]
                    denied = restricted.request("FCALL", "tick", 1, "marker", "must-not-write")
                    retained = restricted.request("GET", "marker")
                    assert denied[0] == "-" and retained == ["$", b"persisted".hex()], (denied, retained)
                finally:
                    restricted.close()
                dump = a.request("FUNCTION", "DUMP")
                assert dump[0] == "$" and dump[1], dump
                assert a.request("SAVE") == ["+", "OK"]
            finally:
                a.close()
                b.close()
        shutil.copyfile(src / "dump.rdb", dst / "dump.rdb")
        with start(target, dst, target_redis) as port:
            c = Connection(port, protocol)
            try:
                value = c.request("GET", "marker")
                after = c.request("FCALL", "tick", 1, "marker", "post-restart")
                assert value == ["$", b"persisted".hex()] and after == [":", "1"], (value, after)
            finally:
                c.close()
        return {"consecutive": [first, second, third], "replaced": False, "nested_acl_denied": denied, "registration_guard": registration_error,
                "after_restore": after, "prior_key": value,
                "function_list": function_list, "dump_hex": dump[1], "snapshot_bytes": (src / "dump.rdb").stat().st_size}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--redis-server", type=lambda p: str(Path(p).resolve()), required=True)
    parser.add_argument("--nazo-server", type=lambda p: str(Path(p).resolve()), required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    rows = {}
    for protocol in (2, 3):
        rows[protocol] = {
            "nazo-to-nazo": test_pair(args.nazo_server, args.nazo_server, protocol, False, False),
            "nazo-to-redis": test_pair(args.nazo_server, args.redis_server, protocol, False, True),
            "redis-to-nazo": test_pair(args.redis_server, args.nazo_server, protocol, True, False),
        }
    args.output.write_text(json.dumps(rows, indent=2) + "\n")
    print(f"{sum(map(len, rows.values()))} standalone function lifecycle checks passed")


if __name__ == "__main__":
    main()
