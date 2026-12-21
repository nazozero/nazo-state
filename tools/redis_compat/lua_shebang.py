"""Compare safe Redis Lua shebang flags, caching and queued write rejection."""
from contextlib import ExitStack, closing
import json
from pathlib import Path
import sys
import tempfile

from replica import process
from topology import free_port, request, wait_for
from wire import Connection


def run(binary, redis):
    with ExitStack() as stack:
        directory = Path(stack.enter_context(tempfile.TemporaryDirectory()))
        port = free_port()
        args = (["--bind", "127.0.0.1", "--port", str(port), "--save", ""]
                if redis else [f"127.0.0.1:{port}", "64"])
        process(stack, [binary] + args, directory)
        wait_for(lambda: request(port, "PING") == ["+", "PONG"])
        c = stack.enter_context(closing(Connection(port)))
        assert c.request("SET", "k", "before") == ["+", "OK"]
        get = "#!lua flags=no-writes\nreturn redis.call('GET',KEYS[1])"
        put = "#!lua flags=no-writes\nreturn redis.call('SET',KEYS[1],'unexpected')"
        plain = "#!lua\nreturn 7"
        local = "#!lua flags=no-writes,no-cluster\nreturn 9"
        evidence = {
            "readonly": c.request("EVAL_RO", get, 1, "k"),
            "unrestricted_header": c.request("EVAL", plain, 0),
            "no_cluster_standalone": c.request("EVAL_RO", local, 0),
            "readonly_variant_rejects_write_header": c.request("EVAL_RO", plain, 0),
            "no_write_rejects_set": c.request("EVAL", put, 1, "k")[0],
            "still_before": c.request("GET", "k"),
        }
        loaded = c.request("SCRIPT", "LOAD", get)
        assert loaded[0] == "$" and len(bytes.fromhex(loaded[1])) == 40, loaded
        evidence["cached_digest"] = loaded
        digest = bytes.fromhex(loaded[1])
        evidence["cached_readonly"] = c.request("EVALSHA_RO", digest, 1, "k")
        assert c.request("MULTI") == ["+", "OK"]
        assert c.request("EVAL", put, 1, "k") == ["+", "QUEUED"]
        assert c.request("EVALSHA_RO", digest, 1, "k") == ["+", "QUEUED"]
        reply = c.request("EXEC")
        assert reply[0] == "*", reply
        evidence["queued_denial_and_read"] = [reply[1][0][0], reply[1][1]]
        assert evidence["readonly"] == evidence["still_before"] == ["$", b"before".hex()]
        assert evidence["cached_readonly"] == ["$", b"before".hex()]
        assert evidence["queued_denial_and_read"] == ["-", ["$", b"before".hex()]]
        assert evidence["no_write_rejects_set"] == "-"
        for bad in ("#!other\nreturn 1", "#!lua", "#!lua flags=unknown\nreturn 1"):
            assert c.request("EVAL", bad, 0)[0] == "-"
        if "--function-flags" in sys.argv:
            body = """#!lua name=localflag
redis.register_function{function_name='local_only', flags={'no-cluster','no-writes'}, callback=function() return 71 end}
"""
            assert c.request("FUNCTION", "LOAD", body) == ["$", b"localflag".hex()]
            evidence["local_function_flags"] = c.request("FUNCTION", "LIST", "LIBRARYNAME", "localflag")
            evidence["local_function_call"] = c.request("FCALL_RO", "local_only", 0)
            assert evidence["local_function_call"] == [":", "71"]
            dump = c.request("FUNCTION", "DUMP")
            assert dump[0] == "$" and dump[1]
            assert c.request("FUNCTION", "DELETE", "localflag") == ["+", "OK"]
            assert c.request("FUNCTION", "RESTORE", bytes.fromhex(dump[1])) == ["+", "OK"]
            restored = c.request("FUNCTION", "LIST", "LIBRARYNAME", "localflag")
            assert restored == evidence["local_function_flags"], restored
            assert c.request("FCALL_RO", "local_only", 0) == [":", "71"]
            evidence["local_function_flags_restored"] = True
        print(json.dumps(evidence, sort_keys=True))


if __name__ == "__main__":
    run(str(Path(sys.argv[1]).resolve()), "--redis" in sys.argv)
