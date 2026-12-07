import argparse,csv,os,struct,sys,socket,tempfile
from pathlib import Path
p=argparse.ArgumentParser()
for name in ['repo','base','candidate','output','disk']:
 p.add_argument(name,type=Path)
a=p.parse_args()
sys.path.insert(0,str(a.repo.resolve()/'crates/nazo-state-server/tests/linux'))
from write_contract import server,frame,reply
lib=a.output.resolve().parent/'alloc.so'
with a.output.open('w') as f:
 w=csv.writer(f);w.writerow(('mode','arm','value_digits','malloc_request_bytes','verbs','n','malloc','realloc'))
 for mode in ['memory','write','sync']:
  for label,binary in [('baseline',a.base),('candidate',a.candidate)]:
   for signed_width,request_size in [(w,c) for w in (5,13,18,-5,-13,-18) for c in (19,20)]:
    with tempfile.TemporaryDirectory(dir=a.disk) as tmp:
     root=Path(tmp)
     counts=root/'counts'
     counts.write_bytes(bytes(16))
     env=dict(os.environ,LD_PRELOAD=str(lib),GETEX_COUNT_SIZE=str(request_size),GETEX_COUNT_FILE=str(counts))
     args=[] if mode=='memory' else [str(root/'db'),mode]
     with server(binary.resolve(),args,env) as (proc,addr), socket.create_connection(addr,timeout=10) as sock,sock.makefile('rb') as stream:
      def cmd(*args):
       sock.sendall(frame(*args));return reply(stream)
      key=b'count'
      v=(10**(abs(signed_width)-1)+4)*(1 if signed_width>0 else -1)
      assert cmd(b'SET',key,str(v).encode())==b'+OK\r\n'
      def step(i):
       verb=[b'INCR',b'DECR',b'INCRBY',b'DECRBY'][i%4]
       args=(verb,key) if i%4<2 else (verb,key,b'2')
       want=[v+1,v,v+2,v][i%4]
       assert cmd(*args)==b':'+str(want).encode()+b'\r\n'
      for i in range(16):step(i)
      pre=struct.unpack('=QQ',counts.read_bytes())
      for i in range(128):step(i)
      post=struct.unpack('=QQ',counts.read_bytes())
      assert cmd(b'GET',key)==str(v).encode()
      w.writerow((mode,label,signed_width,request_size,'INCR/DECR/INCRBY/DECRBY',128,post[0]-pre[0],post[1]-pre[1]));f.flush()
