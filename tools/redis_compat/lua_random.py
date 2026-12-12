"""Redis Lua random state, numeric coercion and failure ordering."""
import argparse
import json
from pathlib import Path
from contextlib import ExitStack,closing
from tempfile import TemporaryDirectory
from replica import process
from topology import free_port,request,wait_for
from wire import Connection

def run(binary, mode=None, reference=False):
 rows=[]
 with ExitStack() as stack:
  root=Path(stack.enter_context(TemporaryDirectory()))
  port=free_port()
  argv=[binary,'--port',str(port),'--save','','--appendonly','no'] if reference else [binary,f'127.0.0.1:{port}','4']
  if mode and not reference: argv +=[str(root/'data'),mode]
  process(stack,argv,root)
  wait_for(lambda:request(port,'PING')==['+','PONG'])
  for protocol in (2,3):
   client=stack.enter_context(closing(Connection(port,protocol)))
   def query(*command):
    reply=client.request(*command)
    rows.append([protocol,list(command),reply]);return reply
   query('EVAL','return math.random(1000000)',0)
   query('EVAL','math.randomseed(7); return math.random(1000000)',0)
   query('EVAL','return math.random(1000000)',0)
   for name in ('one','two'):
    query('FUNCTION','LOAD',f"#!lua name={name}\nredis.register_function('{name}',function() return {{math.random(1000000),math.random(1000000)}} end)")
    query('FCALL',name,0)
   query('FCALL','one',0)
   query('EVAL','return math.random(1000000)',0)
   query('SCRIPT','FLUSH');query('EVAL','return math.random(1000000)',0)
   query('FUNCTION','FLUSH');query('EVAL','return math.random(1000000)',0)
   for function,arguments in [('random',x) for x in ('','0','-1','1','1.9','-0.5','"2.9"','1,1','2,1','1.2,4.8','"0x2","0x5"','nil','{}','true','1,2,3','1,2,"bad"','2147483647','2147483648','-2147483649,1','-2147483648,2147483647','math.huge','0/0')]+[('randomseed',x) for x in ('','nil','{}','true','"2.9"','1.9','-1.9','2147483648','4294967296','1,2')]:
    script=f'math.randomseed(7); local ok,n=pcall(math.{function},{arguments})' if arguments else f'math.randomseed(7); local ok,n=pcall(math.{function})'
    query('EVAL',script+'; return {ok,n == nil and "no return" or n,math.random(1000000)}',0)
   query('EVAL','math.randomseed(99); return math.random(1000000)',0)
   name='load_state'
   first=f"#!lua name={name}\nredis.register_function('loaded',function() return math.random(1000000) end)"
   query('FUNCTION','LOAD',first)
   query('FCALL','loaded',0)
   query('FUNCTION','LOAD',first)
   query('EVAL','return math.random(1000000)',0)
   query('FUNCTION','LOAD',"#!lua name=broken\nlocal n=math.random(1000000); error('loading failure')")
   query('EVAL','return math.random(1000000)',0)
   query('FUNCTION','LOAD','REPLACE',first)
   query('FCALL','loaded',0)
   dump=client.request('FUNCTION','DUMP')
   assert dump[0]=='$',dump
   query('FUNCTION','FLUSH')
   restored=client.request('FUNCTION','RESTORE',bytes.fromhex(dump[1]),'FLUSH')
   rows.append([protocol,['FUNCTION RESTORE own DUMP'],restored])
   query('FCALL','loaded',0)
   query('EVAL','return math.random(1000000)',0)
   query('FUNCTION','FLUSH')
 return rows
def main():
 parser = argparse.ArgumentParser(description=__doc__)
 parser.add_argument('--redis-server', required=True, type=lambda p: str(Path(p).resolve()))
 parser.add_argument('--nazo-server', type=lambda p: str(Path(p).resolve()))
 args = parser.parse_args()
 expected = run(args.redis_server, reference=True)
 if args.nazo_server is None:
  print(json.dumps({'reference': expected}), flush=True)
  return
 checks = differences = 0
 for mode in (None, 'sync-group'):
  actual = run(args.nazo_server, mode)
  assert len(expected) == len(actual)
  for index, (reference, candidate) in enumerate(zip(expected, actual)):
   checks += 1
   differences += reference != candidate
   print(json.dumps({'mode': mode or 'memory', 'case': index,
                     'reference': reference, 'candidate': candidate,
                     'equal': reference == candidate}), flush=True)
 print(json.dumps({'lua_random_observations': checks, 'differences': differences}), flush=True)
 assert differences == 0


if __name__ == '__main__':
 main()
