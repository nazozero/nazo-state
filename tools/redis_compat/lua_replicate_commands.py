"""Verify the deprecated EVAL-only replicate_commands compatibility no-op."""
from contextlib import ExitStack, closing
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
        assert c.request("EVAL_RO", "return redis.replicate_commands('legacy', false)", 0) == [":", "1"]
        body = """
        local before = redis.replicate_commands()
        redis.call('SET', KEYS[1], 'kept')
        return {before, redis.replicate_commands(), redis.call('GET', KEYS[1])}
        """
        assert c.request("EVAL", body, 1, "k") == ["*", [[":", "1"], [":", "1"], ["$", "6b657074"]]]
        assert c.request("GET", "k") == ["$", "6b657074"]
        body = "#!lua name=compat\nredis.register_function('compat', function() return type(redis.replicate_commands) end)"
        assert c.request("FUNCTION", "LOAD", body) == ["$", b"compat".hex()]
        assert c.request("FCALL", "compat", 0) == ["$", b"nil".hex()]
        print("EVAL only; no-op before and after a write")


if __name__ == "__main__":
    run(str(Path(sys.argv[1]).resolve()), "--redis" in sys.argv)
