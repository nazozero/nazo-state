"""Exercise Lua 5.1 string formatting with a real Redis reference."""
from contextlib import ExitStack, closing
import json
from pathlib import Path
import sys
import tempfile

from replica import process
from topology import free_port, request, wait_for
from wire import Connection

CASES = {
    "primitives": "return string.format('%s:%d:%05.2f:%#x:%%','hey',-12,1.25,255)",
    "method": "return ('%06d/%-7s/%.3s'):format(19,'ab','abcdef')",
    "floats": "return string.format('%.2e %.4G %7.3g',12345.67,0.00104,3.14159)",
    "integer-byte": "return string.format('%c %o %u %X',65,44,99,255)",
    "negative-uint": "return string.format('%u:%x',-1,-1)",
    "negative-uint-padding": "return string.format('%#025X:%#24.23o:%-23u',-3,-4,-5)",
    "decimal-trunc": "return string.format('%d:%i',1.9,-1.9)",
    "quoted": r'''return string.format('%q', 'a"\n\r\000z')''',
    "binary-s": r'''return string.format('%s', 'a\000z')''',
    "binary-padded-s": r'''return string.format('%5.4s', 'a\000z')''',
    "binary-long-s": r'''return string.format('%s', 'a\000z'..string.rep('x',100))''',
    "c-zero": "return string.format('[%c]',0)",
    "unknown-specifiers": "local a=pcall(string.format,'%p','v'); local b=pcall(string.format,'%a',1); return {a and 1 or 0,b and 1 or 0}",
    "bounds": "local a=pcall(string.format,'%10000s','x'); local b=pcall(string.format,'%.400f',1); return {a and 1 or 0,b and 1 or 0}",
}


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
            output = c.request("EVAL", "return string.format('%q',ARGV[1])", 0, b"z" * 70000)
            assert output[0] == "-" and "budget exceeded" in output[1], output
            assert c.request("EVAL", "return string.format('%d',9)", 0) == ["$", "39"]
            return {"host_allocation_bounded": True}
        results = {}
        for name, source in CASES.items():
            got = c.request("EVAL", source, 0)
            body = "#!lua name=fmttest\nredis.register_function('fmttest', function()\n" + source + "\nend)"
            assert c.request("FUNCTION", "LOAD", "REPLACE", body) == ["$", b"fmttest".hex()]
            via_function = c.request("FCALL", "fmttest", 0)
            assert got[0] == via_function[0], (name, got, via_function)
            if got[0] != "-":
                assert got == via_function, (name, got, via_function)
            results[name] = got
        return results


if __name__ == "__main__":
    print(json.dumps(run(str(Path(sys.argv[1]).resolve()), "--redis" in sys.argv, "--budget" in sys.argv), sort_keys=True))
