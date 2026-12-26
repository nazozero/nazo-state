"""Exercise cancellation across independent loopback connections."""
import concurrent.futures
import json
from contextlib import ExitStack, closing
from pathlib import Path
import sys
import tempfile
import time

from replica import process
from topology import free_port, request, wait_for
from wire import Connection


LOOP = "local n=0; for i=1,400000 do n=n+i end; return n"
WRITES_FIRST = "redis.call('SET',KEYS[1],'started','NX');" + LOOP


def run(binary, durable):
    with ExitStack() as stack:
        root = Path(stack.enter_context(tempfile.TemporaryDirectory()))
        port = free_port()
        args = [binary, f"127.0.0.1:{port}", "64"]
        if durable:
            args.append(str(root / "store"))
        process(stack, args, root)
        wait_for(lambda: request(port, "PING") == ["+", "PONG"])
        pool = stack.enter_context(concurrent.futures.ThreadPoolExecutor(max_workers=1))
        source, operator = [stack.enter_context(closing(Connection(port))) for _ in range(2)]
        for which in ("SCRIPT", "FUNCTION"):
            assert operator.request(which, "KILL") == ["-", "NOTBUSY No scripts in execution right now."]
        body = "#!lua name=control\nredis.register_function('spin',function() " + LOOP + " end)"
        assert source.request("FUNCTION", "LOAD", body) == ["$", b"control".hex()]
        results = {}
        for name, args, control in (
            ("eval", ["EVAL", LOOP, 0], "SCRIPT"),
            ("function", ["FCALL", "spin", 0], "FUNCTION"),
            ("write-eval", ["EVAL", WRITES_FIRST, 1, "marker"], "SCRIPT"),
        ):
            outcomes = {}
            for attempt in range(64 if name == "write-eval" else 32):
                target = f"marker:{attempt}"
                request_args = [*args[:-1], target] if name == "write-eval" else args
                pending = pool.submit(source.request, *request_args)
                if name == "write-eval" and attempt % 16:
                    time.sleep((attempt % 16) * 0.00013)
                while not pending.done():
                    answer = operator.request(control, "KILL")
                    outcome = answer[1].split()[0]
                    outcomes[outcome] = outcomes.get(outcome, 0) + 1
                    if answer == ["+", "OK"]:
                        break
                result = pending.result(timeout=5)
                tag = ("killed" if result[0] == "-" and "killed by user" in result[1]
                       else "normal-or-budget")
                outcomes[tag] = outcomes.get(tag, 0) + 1
                if name == "write-eval":
                    marker = operator.request("GET", target)
                    assert marker == (["$", None] if tag == "killed" else ["$", b"started".hex()]), (result, marker)
            results[name] = outcomes
            assert operator.request("PING") == ["+", "PONG"]
        print(json.dumps(results, indent=2))
        assert results["eval"].get("killed", 0) > 0
        assert results["function"].get("killed", 0) > 0
        assert results["write-eval"].get("UNKILLABLE", 0) > 0


if __name__ == "__main__":
    run(str(Path(sys.argv[1]).resolve()), "--durable" in sys.argv)
