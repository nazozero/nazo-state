"""Exercise actual Lua log output and the low-level validation path."""
from contextlib import ExitStack, closing
import json
from pathlib import Path
import sys
import tempfile

from replica import process
from topology import free_port, request, wait_for
from wire import Connection


def run(binary, redis, budget):
    with ExitStack() as stack:
        directory = Path(stack.enter_context(tempfile.TemporaryDirectory()))
        port = free_port()
        args = (["--bind", "127.0.0.1", "--port", str(port), "--save", ""]
                if redis else [f"127.0.0.1:{port}", "64"])
        log_name = "lua.log"
        process(stack, [binary] + args, directory, log_name=log_name)
        wait_for(lambda: request(port, "PING") == ["+", "PONG"])
        c = stack.enter_context(closing(Connection(port)))
        if budget:
            code = "redis.log(redis.LOG_NOTICE,ARGV[1]); return 1"
            reply = c.request("EVAL", code, 0, b"A" * 300000)
            assert reply[0] == "-" and "budget exceeded" in reply[1], reply
            reply = c.request("EVAL", code, 0, b"LOG_SIZE_X\r\n" + b"Z" * 3000)
            assert reply == [":", "1"], reply
            log = directory / log_name
            wait_for(lambda: "LOG_SIZE_X" in log.read_text())
            msg = next(line for line in log.read_text().splitlines() if "LOG_SIZE_X" in line)
            assert "LOG_SIZE_X  Z" in msg and msg.count("Z") < 2048, msg[:80]
            assert c.request("PING") == ["+", "PONG"]
            print(json.dumps({"size_bound": True, "line_breaks_sanitized": True}))
            return
        assert c.request("EVAL", "return {redis.LOG_DEBUG, redis.LOG_VERBOSE, redis.LOG_NOTICE, redis.LOG_WARNING}", 0) == ["*", [[":", "0"], [":", "1"], [":", "2"], [":", "3"]]]
        assert c.request("EVAL", "redis.log(redis.LOG_DEBUG, 'LOG_HIDE_X'); redis.log(redis.LOG_NOTICE, 'LOG_EVAL_X', 17, true, 'done'); return 5", 0) == [":", "5"]
        code = """#!lua name=logtest
redis.log(redis.LOG_NOTICE,'LOG_LOAD_X')
redis.register_function('runlog',function()
    redis.log(redis.LOG_WARNING,'LOG_FCALL_X')
    return 9
end)
"""
        assert c.request("FUNCTION", "LOAD", code) == ["$", b"logtest".hex()]
        assert c.request("FCALL", "runlog", 0) == [":", "9"]
        for code in ("return redis.log(4,'x')", "return redis.log(2)", "return redis.log({},'x')"):
            assert c.request("EVAL", code, 0)[0] == "-"
        log = directory / log_name
        markers = ("LOG_EVAL_X 17 done", "LOG_LOAD_X", "LOG_FCALL_X")
        wait_for(lambda: all(s in log.read_text(errors="replace") for s in markers))
        actual = log.read_text(errors="replace")
        assert "LOG_HIDE_X" not in actual
        print(json.dumps({"markers": [s for s in markers if s in actual], "debug_hidden": True, "invalid_levels_rejected": True}))


if __name__ == "__main__":
    run(str(Path(sys.argv[1]).resolve()), "--redis" in sys.argv, "--budget" in sys.argv)
