"""Observe Lua debugger stack and scopes over the actual TCP conversation."""
from contextlib import ExitStack, closing
import json
from pathlib import Path
import sys
import tempfile

from replica import process
from topology import free_port, request, wait_for
from wire import Connection

SOURCE = """local start = 4
local function inner(n)
  local x = n + 1
  redis.breakpoint()
  return x + 2
end
local function outer(n)
  local y = inner(n)
  return y + 3
end
local result = outer(start)
return result
"""


def run(binary, redis):
    with ExitStack() as stack:
        directory = Path(stack.enter_context(tempfile.TemporaryDirectory()))
        port = free_port()
        config = (["--bind", "127.0.0.1", "--port", str(port), "--save", ""]
                  if redis else [f"127.0.0.1:{port}", "64"])
        process(stack, [binary] + config, directory)
        wait_for(lambda: request(port, "PING") == ["+", "PONG"])
        c = stack.enter_context(closing(Connection(port)))
        assert c.request("SCRIPT", "DEBUG", "SYNC") == ["+", "OK"]
        first = c.request("EVAL", SOURCE, 0)
        assert first[0] == "*", first
        stopped = c.request("continue")
        assert stopped[0] == "*" and "Stopped at 5" in stopped[1][0][1], stopped
        trace = c.request("trace")
        assert trace[0] == "*" and len(trace[1]) >= 6, trace
        value = c.request("print", "x")
        assert value == ["*", [["+", "<value> 5"]]], value
        assert c.request("continue") == ["*", [["+", "<endsession>"]]]
        assert c.read() == [":", "10"]
        return trace


if __name__ == "__main__":
    print(json.dumps(run(str(Path(sys.argv[1]).resolve()), "--redis" in sys.argv)))
