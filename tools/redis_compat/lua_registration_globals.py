"""Compare Redis 8.12 library registration and callback globals."""
import json
import sys
import tempfile
from contextlib import ExitStack, closing
from pathlib import Path
from replica import process
from topology import free_port, request, wait_for
from wire import Connection

def run(binary, is_redis):
    with ExitStack() as stack:
        cwd = Path(stack.enter_context(tempfile.TemporaryDirectory()))
        port = free_port()
        args = (["--bind", "127.0.0.1", "--port", str(port), "--save", ""]
                if is_redis else [f"127.0.0.1:{port}", "8"])
        process(stack, [binary, *args], cwd)
        wait_for(lambda: request(port, "PING") == ["+", "PONG"])
        conn = stack.enter_context(closing(Connection(port)))

        def load(body):
            return conn.request("FUNCTION", "LOAD", "REPLACE", "#!lua name=compat\n" + body)
        version = ["$", b"8.12.0".hex()]
        assert load("redis.register_function('f',function()return redis.REDIS_VERSION end)") == ["$", b"compat".hex()]
        cases = {
            "'error'": "error('rejected')",
            "'tonumber'": "local n=tonumber('7');redis.register_function('f',function()return n end)",
            "readonly table": "value=2;redis.register_function('f',function()return value end)",
        }
        labels = {}
        for label, source in cases.items():
            result = load(source)
            assert result[0] == "-" and label in result[1], result
            assert conn.request("FCALL", "f", 0) == version
            labels[label] = result
        assert load("local v=redis.REDIS_VERSION;redis.register_function('f',function()return v end)") == ["$", b"compat".hex()]
        assert conn.request("FCALL", "f", 0) == version
        assert conn.request("EVAL", "return redis.REDIS_VERSION_NUM", 0) == [":", "527360"]
        return labels

if __name__ == "__main__":
    for index, binary in enumerate(sys.argv[1:]):
        print(json.dumps({"engine": "nazo" if index else "redis",
                          **run(str(Path(binary).resolve()), not index)}), flush=True)
