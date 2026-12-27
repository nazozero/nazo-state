"""Redis/Nazo live line debugging and YES/SYNC commit contracts."""
import json
import sys
import tempfile
from contextlib import ExitStack, closing
from pathlib import Path
from replica import process
from topology import free_port, request, wait_for
from wire import Connection

def run(binary, redis):
    with ExitStack() as stack:
        root = Path(stack.enter_context(tempfile.TemporaryDirectory()))
        port = free_port()
        argv = ([binary, "--bind", "127.0.0.1", "--port", str(port), "--save", ""]
                if redis else [binary, f"127.0.0.1:{port}", "64"])
        process(stack, argv, root)
        wait_for(lambda: request(port, "PING") == ["+", "PONG"])
        observer = stack.enter_context(closing(Connection(port)))
        results = {}
        for mode in ("YES", "SYNC"):
            caller = stack.enter_context(closing(Connection(port)))
            assert caller.request("SCRIPT", "DEBUG", mode) == ["+", "OK"]
            body = "local n = 4\nn = n + 2\nredis.call('SET',KEYS[1],n)\nreturn n"
            key = "debug:" + mode
            first = caller.request("EVAL", body, 1, key)
            assert first == ["*", [["+", "* Stopped at 1, stop reason = step over"],
                                   ["+", "-> 1   local n = 4"]]], first
            assert caller.request("print", "n") == ["*", [["+", "No such variable."]]]
            second = caller.request("step")
            assert second == ["*", [["+", "* Stopped at 2, stop reason = step over"],
                                    ["+", "-> 2   n = n + 2"]]], second
            observed = caller.request("print", "n")
            assert observed == ["*", [["+", "<value> 4"]]], observed
            end = caller.request("continue")
            final = caller.read()
            assert end == ["*", [["+", "<endsession>"]]], end
            assert final == [":", "6"], final
            assert caller.reader.read(1) == b"", "debugger session socket stayed open"
            stored = observer.request("GET", key)
            assert stored == ["$", None if mode == "YES" else b"6".hex()], stored
            results[mode] = [first, second, end, final, stored]
        caller = stack.enter_context(closing(Connection(port)))
        assert caller.request("SCRIPT", "DEBUG", "YES") == ["+", "OK"]
        body = 'local x = 4\nredis.debug("hello",x)\nredis.breakpoint()\nx = x + 1\nreturn x'
        assert caller.request("EVAL", body, 0)[1][0] == ["+", "* Stopped at 1, stop reason = step over"]
        stopped = caller.request("continue")
        assert stopped == ["*", [["+", '<debug> line 2: "hello", 4'],
                                 ["+", "* Stopped at 4, stop reason = redis.breakpoint() called"],
                                 ["+", "-> 4   x = x + 1"]]], stopped
        trace = caller.request("trace")
        assert trace == ["*", [["+", "In top level:"], ["+", "-> 4   x = x + 1"]]], trace
        assert caller.request("continue") == ["*", [["+", "<endsession>"]]]
        assert caller.read() == [":", "5"]
        results["BREAKPOINT"] = [stopped, trace]
        caller = stack.enter_context(closing(Connection(port)))
        assert caller.request("SCRIPT", "DEBUG", "NO") == ["+", "OK"]
        assert caller.request("EVAL", "return 7", 0) == [":", "7"]
        print(json.dumps(results))

if __name__ == "__main__":
    run(str(Path(sys.argv[1]).resolve()), "--redis" in sys.argv)
