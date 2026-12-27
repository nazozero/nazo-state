"""Check active FUNCTION STATS replies on isolated loopback servers."""
import concurrent.futures
import json
from contextlib import ExitStack, closing
from pathlib import Path
import sys
import tempfile

from replica import process
from topology import free_port, request, wait_for
from wire import Connection

def fields(frame):
    tag, body = frame
    assert tag in ("*", "%"), frame
    if tag == "*":
        assert len(body) % 2 == 0
        body = zip(body[::2], body[1::2])
    return {bytes.fromhex(key[1]).decode(): value for key, value in body}

def run(binary, redis):
    with ExitStack() as stack:
        cwd = Path(stack.enter_context(tempfile.TemporaryDirectory()))
        port = free_port()
        argv = ([binary, "--bind", "127.0.0.1", "--port", str(port), "--save", "",
                 "--busy-reply-threshold", "1"]
                if redis else [binary, f"127.0.0.1:{port}", "64"])
        process(stack, argv, cwd)
        wait_for(lambda: request(port, "PING") == ["+", "PONG"])
        pool = stack.enter_context(concurrent.futures.ThreadPoolExecutor(max_workers=1))
        caller = stack.enter_context(closing(Connection(port)))
        observers = [stack.enter_context(closing(Connection(port, proto))) for proto in (2, 3)]
        source = ("#!lua name=stats\nredis.register_function('spin',function(k,a) "
                  "local n=0; for i=1,800000 do n=n+i end; return n end)")
        assert caller.request("FUNCTION", "LOAD", source) == ["$", b"stats".hex()]
        active = {}
        for proto, observer in zip((2, 3), observers):
            idle = fields(observer.request("FUNCTION", "STATS"))
            assert idle["running_script"] == (["$", None] if proto == 2 else ["_", ""]), idle
            args = ("FCALL", "spin", "0", b"abc\x00\xff")
            for _ in range(64):
                pending = pool.submit(caller.request, *args)
                while not pending.done():
                    sample = fields(observer.request("FUNCTION", "STATS"))
                    row = sample["running_script"]
                    if row[0] not in ("$", "_"):
                        assert "name" in fields(row)
                        content = fields(row)
                        assert content["name"] == ["$", b"spin".hex()], content
                        expected = [["$", (x if isinstance(x, bytes) else x.encode()).hex()] for x in args]
                        assert content["command"] == ["*", expected], content
                        assert int(content["duration_ms"][1]) >= 0, content
                        assert fields(fields(sample["engines"])["LUA"]) == {
                            "libraries_count": [":", "1"], "functions_count": [":", "1"]}
                        active[proto] = content
                        break
                pending.result(timeout=4)
                if proto in active:
                    break
            assert proto in active, f"never observed active RESP{proto}"
            idle = fields(observer.request("FUNCTION", "STATS"))
            assert idle["running_script"] == (["$", None] if proto == 2 else ["_", ""]), idle
        print(json.dumps(active))

if __name__ == "__main__":
    run(str(Path(sys.argv[1]).resolve()), "--redis" in sys.argv)
