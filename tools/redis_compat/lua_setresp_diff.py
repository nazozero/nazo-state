"""Verify Redis Lua 5.1 setresp arity, coercion and result shape."""
from contextlib import ExitStack
import json
from pathlib import Path
import sys

from replica import standalone


def run(binary, redis):
    with ExitStack() as stack:
        c, _ = standalone(stack, binary, redis, protocol=3)
        body = """local out = {}
for i,v in ipairs({2,3,2.5,3.9,'2','3.9','0x3',1,4,false,'abc'}) do
  local ok = pcall(redis.setresp,v)
  out[#out+1] = ok and 1 or 0
end
local a = pcall(redis.setresp)
local b = pcall(redis.setresp,2,3)
out[#out+1] = a and 1 or 0
out[#out+1] = b and 1 or 0
return out
"""
        r = c.request("EVAL", body, 0)
        expected = ["*", [[":", str(x)] for x in [1]*7 + [0]*6]]
        assert r == expected, r
        assert c.request("EVAL", "redis.setresp('3'); return true", 0) == ["#", "t"]
        assert c.request("EVAL", "redis.setresp(2.9); return true", 0) == [":", "1"]
        library = "#!lua name=rs\nredis.register_function('rs',function()\n" + body + "\nend)"
        assert c.request("FUNCTION", "LOAD", library) == ["$", "7273"]
        assert c.request("FCALL", "rs", 0) == expected
        print(json.dumps({"results": r, "resp2_and_resp3": True, "fcall": True}))


if __name__ == "__main__":
    run(str(Path(sys.argv[1]).resolve()), "--redis" in sys.argv)
