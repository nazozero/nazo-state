"""Check the Redis 8.12 Lua CJSON encode_invalid_numbers option."""
from contextlib import ExitStack, closing
import json
from pathlib import Path
import sys
import tempfile

from replica import process
from topology import free_port, request, wait_for
from wire import Connection

BODY = """local out = {}
local function option(name)
  local ok, result = pcall(cjson.encode_invalid_numbers, name)
  out[#out+1] = ok and (type(result)..':'..tostring(result)) or 'rejected'
end
local function encode(v)
  local ok, result=pcall(cjson.encode, v)
  out[#out+1] = ok and result or 'rejected'
end
option(nil)
encode(math.huge)
option('null')
encode({math.huge, 1, -math.huge, 0/0})
option(true)
encode({math.huge, 1, -math.huge, 0/0})
option('bad')
option(nil)
local own = cjson.new()
out[#out+1] = tostring(own.encode_invalid_numbers())
option('off')
encode(math.huge)
return out
"""

def main(binary, redis):
    with ExitStack() as stack:
        p = free_port()
        root = Path(stack.enter_context(tempfile.TemporaryDirectory()))
        args = ["--bind","127.0.0.1","--port",str(p),"--save",""] if redis else [f"127.0.0.1:{p}","64"]
        process(stack, [binary]+args, root)
        wait_for(lambda: request(p, "PING") == ["+","PONG"])
        conn = stack.enter_context(closing(Connection(p)))
        eval_result = conn.request("EVAL", BODY, 0)
        library = "#!lua name=cjnumber\nredis.register_function('cjnumber',function()\n"+BODY+"\nend)"
        assert conn.request("FUNCTION","LOAD",library) == ["$", "cjnumber".encode().hex()]
        assert conn.request("FCALL","cjnumber",0) == eval_result
        assert eval_result[0] == "*", eval_result
        actual = [bytes.fromhex(data).decode() for head, data in eval_result[1] if head == "$"]
        print(json.dumps(actual))
        expected = [
            "boolean:false", "rejected", "string:null", "[null,1,null,null]",
            "boolean:true", "[inf,1,-inf,nan]", "rejected", "boolean:true", "false",
            "boolean:false", "rejected"]
        assert actual == expected, actual

if __name__=="__main__":
    main(str(Path(sys.argv[1]).resolve()), "--redis" in sys.argv)
