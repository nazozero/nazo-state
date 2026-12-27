"""Exercise actual live debugger expression and scoped data operations."""
from contextlib import ExitStack, closing
import json
from pathlib import Path
import sys
import tempfile

from replica import process
from topology import free_port, request, wait_for
from wire import Connection

def test(binary, redis):
    with ExitStack() as stack:
        path = Path(stack.enter_context(tempfile.TemporaryDirectory()))
        port = free_port()
        args = ([binary, "--bind", "127.0.0.1", "--port", str(port), "--save", ""]
                if redis else [binary, f"127.0.0.1:{port}", "64"])
        process(stack, args, path)
        wait_for(lambda: request(port, "PING") == ["+", "PONG"])
        c, obs = [stack.enter_context(closing(Connection(port))) for _ in range(2)]
        body = "local n=4\nn=n+2\nreturn n"
        replies = [
            c.request("SCRIPT", "DEBUG", "SYNC"),
            c.request("EVAL", body, 1, "k"),
            c.request("eval", "2+3"),
            c.request("redis", "SET", "k", "first"),
            c.request("step"),
            c.request("eval", "2+4"),
            c.request("redis", "GET", "k"),
            c.request("continue"),
            c.read(),
        ]
        reply = obs.request("GET", "k")
        assert replies[2] == ["*", [["+", "<retval> 5"]]], replies
        assert replies[5] == ["*", [["+", "<retval> 6"]]], replies
        assert reply == ["$", b"first".hex()], (replies, reply)
        print(json.dumps({"debugger": replies, "committed": reply}))

def budget(binary):
    with ExitStack() as stack:
        directory = Path(stack.enter_context(tempfile.TemporaryDirectory()))
        port = free_port()
        process(stack, [binary, f"127.0.0.1:{port}", "64"], directory)
        wait_for(lambda: request(port, "PING") == ["+", "PONG"])
        c = stack.enter_context(closing(Connection(port)))
        assert c.request("SCRIPT", "DEBUG", "SYNC") == ["+", "OK"]
        assert c.request("EVAL", "local n=4\nn=n+2\nreturn n", 0)[0] == "*"
        assert c.request("step")[0] == "*"
        loop = "local total=0; for i=1,%d do total=total+i end; return total"
        small = c.request("eval", loop % 1000)
        assert small == ["*", [["+", "<retval> 500500"]]], small
        large = c.request("eval", loop % 1000000)
        assert large[0] == "*" and "instruction budget exhausted" in large[1][0][1], large
        assert c.request("continue") == ["*", [["+", "<endsession>"]]]
        assert c.read() == [":", "6"]
        assert request(port, "EVAL", "return 9", 0) == [":", "9"]
        print(json.dumps({"bounded": True, "normal_execution_recovers": True}))

if __name__ == "__main__":
    binary = str(Path(sys.argv[1]).resolve())
    if "--budget" in sys.argv:
        budget(binary)
    else:
        test(binary, "--redis" in sys.argv)
