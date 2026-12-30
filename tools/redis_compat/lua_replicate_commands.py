"""Verify the deprecated EVAL-only replicate_commands compatibility no-op."""
from contextlib import ExitStack
from pathlib import Path
import sys

from replica import standalone


def run(binary, redis):
    with ExitStack() as stack:
        c, _ = standalone(stack, binary, redis)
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
