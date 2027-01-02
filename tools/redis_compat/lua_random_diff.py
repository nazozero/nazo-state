"""Print one engine's Lua random-number observations for manual comparison."""
import argparse
from contextlib import ExitStack, closing
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from replica import process
from topology import free_port, request, wait_for
from wire import Connection


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--redis", action="store_true")
    args = parser.parse_args()
    with ExitStack() as stack:
        port = free_port()
        directory = Path(stack.enter_context(TemporaryDirectory()))
        options = (["--bind", "127.0.0.1", "--port", str(port), "--save", ""] if args.redis else
                   [f"127.0.0.1:{port}", "64"])
        process(stack, [str(args.binary.resolve()), *options], directory)
        wait_for(lambda: request(port, "PING") == ["+", "PONG"])
        with closing(Connection(port)) as client:
            outputs = [
                client.request("EVAL","return {tostring(math.random()),math.random(1000),math.random(-19, 112)}",0),
                client.request("EVAL","math.randomseed(42); return {math.random(1000),math.random(1,999),math.random(-100,100)}",0),
                client.request("FUNCTION","LOAD","#!lua name=rand\nredis.register_function('rand', function() return {math.random(1000),math.random(1000)} end)"),
                client.request("FCALL","rand",0),
                client.request("SCRIPT","FLUSH","SYNC"),
                client.request("EVAL","return {math.random(1000),math.random(1000)}",0),
                client.request("EVAL","local ok,e=pcall(math.random,0); return {ok and 1 or 0, math.random(1000)}",0),
                client.request("EVAL","local ok,e=pcall(math.random,'bad'); return {ok and 1 or 0, math.random(1000)}",0),
                client.request("EVAL","math.randomseed(-123.75); return {math.random('-33',22.75),math.random('105')}",0),
                client.request("EVAL","local ok,e=pcall(math.random,1,2,3); return {ok and 1 or 0, math.random(1000)}",0),
                client.request("EVAL_RO","return {redis.call('PING').ok,redis.call('PING',ARGV[1]),redis.call('ECHO',ARGV[1])}",0,b"hi\x00\xff"),
                client.request("EVAL_RO","local t=redis.call('TIME'); return {#t,tonumber(t[1])>1700000000 and 1 or 0,tonumber(t[2])<1000000 and 1 or 0}",0)
            ]
        print(json.dumps(outputs))


if __name__ == "__main__":
    main()
