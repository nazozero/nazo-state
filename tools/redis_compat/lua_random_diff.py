import tempfile, sys, json
from contextlib import ExitStack, closing
from pathlib import Path
from replica import process
from topology import free_port, request, wait_for
from wire import Connection
with ExitStack() as stack:
 p=free_port()
 d=Path(stack.enter_context(tempfile.TemporaryDirectory()))
 args=[sys.argv[1]]
 if "--redis" in sys.argv:
  args+=["--bind","127.0.0.1","--port",str(p),"--save",""]
 else:
  args+=[f"127.0.0.1:{p}","64"]
 process(stack,args,d)
 wait_for(lambda:request(p,"PING")==["+","PONG"])
 c=stack.enter_context(closing(Connection(p)))
 outputs=[
 c.request("EVAL","return {tostring(math.random()),math.random(1000),math.random(-19, 112)}",0),
 c.request("EVAL","math.randomseed(42); return {math.random(1000),math.random(1,999),math.random(-100,100)}",0),
 c.request("FUNCTION","LOAD","#!lua name=rand\nredis.register_function('rand', function() return {math.random(1000),math.random(1000)} end)"),
 c.request("FCALL","rand",0),
 c.request("SCRIPT","FLUSH","SYNC"),
 c.request("EVAL","return {math.random(1000),math.random(1000)}",0),
 c.request("EVAL","local ok,e=pcall(math.random,0); return {ok and 1 or 0, math.random(1000)}",0),
 c.request("EVAL","local ok,e=pcall(math.random,'bad'); return {ok and 1 or 0, math.random(1000)}",0),
 c.request("EVAL","math.randomseed(-123.75); return {math.random('-33',22.75),math.random('105')}",0),
 c.request("EVAL","local ok,e=pcall(math.random,1,2,3); return {ok and 1 or 0, math.random(1000)}",0),
 c.request("EVAL_RO","return {redis.call('PING').ok,redis.call('PING',ARGV[1]),redis.call('ECHO',ARGV[1])}",0,b"hi\x00\xff"),
 c.request("EVAL_RO","local t=redis.call('TIME'); return {#t,tonumber(t[1])>1700000000 and 1 or 0,tonumber(t[2])<1000000 and 1 or 0}",0)]
 print(json.dumps(outputs))
