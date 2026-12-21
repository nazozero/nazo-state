"""Compare staged Lua bitmap and key commands with the Redis 8.12 oracle."""
from contextlib import ExitStack, closing
import json
from pathlib import Path
import sys
import tempfile

from replica import process
from topology import free_port, request, wait_for
from wire import Connection

PROGRAMS = [
    "return {redis.call('SETBIT',KEYS[1],5,1),redis.call('SETBIT',KEYS[1],33,1),redis.call('SETBIT',KEYS[1],5,1)}",
    "return {redis.call('GETBIT',KEYS[1],5),redis.call('GETBIT',KEYS[1],6),redis.call('BITCOUNT',KEYS[1]),redis.call('BITPOS',KEYS[1],1)}",
    "return {redis.call('BITCOUNT',KEYS[1],5,5,'BIT'),redis.call('BITPOS',KEYS[1],1,1),redis.call('TOUCH',KEYS[1],KEYS[1],KEYS[2])}",
    "return {redis.call('UNLINK',KEYS[1],KEYS[2]),redis.call('GETBIT',KEYS[1],5),redis.call('BITPOS',KEYS[1],1)}",
]


def run(binary, redis, budget):
    with ExitStack() as stack:
        directory = Path(stack.enter_context(tempfile.TemporaryDirectory()))
        port = free_port()
        args = (["--bind", "127.0.0.1", "--port", str(port), "--save", ""]
                if redis else [f"127.0.0.1:{port}", "64"])
        process(stack, [binary] + args, directory)
        wait_for(lambda: request(port, "PING") == ["+", "PONG"])
        c = stack.enter_context(closing(Connection(port)))
        if budget:
            body = "return redis.call('SETBIT',KEYS[1],8388608,1)"
            result = c.request("EVAL", body, 1, "untouched")
            assert result[0] == "-" and "out of range" in result[1], result
            assert c.request("GET", "untouched") == ["$", None]
            assert c.request("EVAL", "return 17", 0) == [":", "17"]
            return {"rejected_before_growth": True}
        forbidden = c.request("EVAL_RO", "return redis.call('SETBIT', KEYS[1], 1, 1)", 1, "read-only")
        assert forbidden[0] == "-" and c.request("GET","read-only") == ["$", None], forbidden
        result = []
        for i, body in enumerate(PROGRAMS):
            verb = "EVAL" if i in (0, 3) else "EVAL_RO"
            response = c.request(verb, body, 2, "e", "unused")
            assert response[0] != "-", (i, response)
            library = "#!lua name=bitcheck\nredis.register_function('run',function(KEYS)\n" + body + "\nend)"
            assert c.request("FUNCTION", "LOAD", "REPLACE", library) == ["$", b"bitcheck".hex()]
            via_func = c.request("FCALL", "run", 2, "f", "unused")
            assert via_func == response, (i, via_func, response)
            result.append(response)
        prefix = "redis.call('SETBIT',KEYS[1],5,1); return redis.call('SETBIT',KEYS[1],7,2)"
        assert c.request("EVAL", prefix, 1, "prefix")[0] == "-"
        assert c.request("GETBIT", "prefix", 5) == [":", "1"]
        assert c.request("GETBIT", "prefix", 7) == [":", "0"]
        return result


if __name__ == "__main__":
    print(json.dumps(run(str(Path(sys.argv[1]).resolve()), "--redis" in sys.argv, "--budget" in sys.argv)))
