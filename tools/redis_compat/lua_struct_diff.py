"""Compare bounded Lua 5.1 struct.pack/unpack/size over real TCP."""
from contextlib import ExitStack, closing
import json
from pathlib import Path
import sys
import tempfile

from replica import process
from topology import free_port, request, wait_for
from wire import Connection


RECIPES = {
    "binary": r"return struct.pack('>bBhHi3I3c3s',-12,253,-32000,65520,-318472,192812,'A\000B','hi')",
    "int-default": "return struct.pack('iI', -2414, 4129294929)",
    "float": "return struct.pack('>f<d', -12.75, 1/3)",
    "mixed": "return struct.pack('>!8bI4<dxc2',1,19212,50.75,'ab')",
    "numeric-string": "return struct.pack('>i4c3', ' 0x12 ', 12345)",
    "large-integer": "return struct.pack('>I16', 4294967298)",
    "native-long": "return struct.pack('lLT', -16, 100, 12)",
    "unsigned-read": r"return {struct.unpack('>I4','\255\234\000\240')}",
    "signed-read": "return {struct.unpack('>i3',struct.pack('>i3',-129))}",
    "float-read": "local x,y,z=struct.unpack('>f<d',struct.pack('>f<d',-12.75,1/3)); return {tostring(x),tostring(y),z}",
    "multiple": "return {struct.unpack('<i2I4c2s',struct.pack('<i2I4c2s',-222,262144,'AB','cd'))}",
    "c0": "return {struct.unpack('<I2c0',struct.pack('<I2c0',3,'abc'))}",
    "position": "return {struct.unpack('!4>I4c2', 'aabb'..struct.pack('>I4c2', 129,'ok'), 3)}",
    "size": "return {struct.size('!8bI4dc5x'),#struct.pack('!8bI4dc5x',1,2,3,'abcde'),struct.size(''),struct.size('iI')}",
    "no-arguments": "return {struct.pack(''),struct.unpack('','')}",
    "embedded-nul": r"return {struct.unpack('s',struct.pack('s','a\000b'))}",
    "errors": r"""
        local out = {}
        local function rejected(fn, ...) local ok = pcall(fn,...); out[#out+1] = ok and 0 or 1 end
        rejected(struct.pack, 'c3', 'x')
        rejected(struct.pack, '!3i', 1)
        rejected(struct.pack, 'i33', 1)
        rejected(struct.pack, 'i')
        rejected(struct.unpack, 'i4', 'abc')
        rejected(struct.unpack, 's', 'abc')
        rejected(struct.unpack, 'c0', 'abc')
        rejected(struct.unpack, 'b', 'abc', 0)
        rejected(struct.size, 's')
        rejected(struct.size, 'c0')
        return out
    """,
}


def run(binary, redis):
    with ExitStack() as stack:
        directory = Path(stack.enter_context(tempfile.TemporaryDirectory()))
        port = free_port()
        args = ([binary, "--bind", "127.0.0.1", "--port", str(port), "--save", ""]
                if redis else [binary, f"127.0.0.1:{port}", "64"])
        process(stack, args, directory)
        wait_for(lambda: request(port, "PING") == ["+", "PONG"])
        client = stack.enter_context(closing(Connection(port)))
        got = {}
        recipes = dict(RECIPES)
        for endian in ("<", ">"):
            for width in range(1, 9):
                for value in (-22, 0, 22, 127, 255, 8195):
                    fmt = f"{endian}i{width}"
                    recipes[f"integer:{fmt}:{value}"] = (
                        f"local s=struct.pack('{fmt}',{value}); "
                        f"return {{s,struct.unpack('{fmt}',s)}}"
                    )
        for name, source in recipes.items():
            standalone = client.request("EVAL", source, 0)
            assert standalone[0] != "-", (name, standalone)
            library = "#!lua name=structtest\nredis.register_function('serialize', function()\n" + source + "\nend)"
            loaded = client.request("FUNCTION", "LOAD", "REPLACE", library)
            assert loaded == ["$", b"structtest".hex()], (name, loaded)
            fcall = client.request("FCALL", "serialize", 0)
            assert fcall == standalone, (name, fcall, standalone)
            got[name] = standalone
        return got


def bound(binary):
    with ExitStack() as stack:
        directory = Path(stack.enter_context(tempfile.TemporaryDirectory()))
        port = free_port()
        process(stack, [binary, f"127.0.0.1:{port}", "64"], directory)
        wait_for(lambda: request(port, "PING") == ["+", "PONG"])
        sources = (
            "return struct.pack('c0', ARGV[1])",
            "return struct.unpack('b', ARGV[1])",
        )
        with closing(Connection(port)) as client:
            for source in sources:
                out = client.request("EVAL", source, 0, b"a" * 300000)
                assert out[0] == "-" and "budget exceeded" in out[1], out
        assert request(port, "EVAL", "return struct.size('>I4')", 0) == [":", "4"]
        print(json.dumps({"allocation_bounded": True, "normal_execution_recovers": True}))


if __name__ == "__main__":
    binary = str(Path(sys.argv[1]).resolve())
    if "--budget" in sys.argv:
        bound(binary)
    else:
        print(json.dumps(run(binary, "--redis" in sys.argv), sort_keys=True))
