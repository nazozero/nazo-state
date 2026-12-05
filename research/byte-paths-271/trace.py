from grid import *
import re
from pathlib import Path
def frame(*args):return b'*%d\r\n'%len(args)+b''.join(b'$%d\r\n'%len(v)+v+b'\r\n' for v in args)
value=bytes(range(256))*16
for arm in ('prior','new'):
 os.environ['LD_PRELOAD']=str(p/'count.so');progs['Nazo']=arm+'-server'
 with tempfile.TemporaryDirectory(dir=p) as td:
  with serve('Nazo',1,Path(td)) as (port,proc,_):
   with socket.create_connection(('127.0.0.1',port)) as s:
    f=s.makefile('rb')
    s.sendall(frame(b'SET',b'trace-key',value));assert f.readline()==b'+OK\r\n'
    query=frame(b'GET',b'trace-key')*16
    for _ in range(64):
     s.sendall(query)
     for i in range(16):
      assert f.readline()==b'$4096\r\n' and f.read(4098)==value+b'\r\n'
  events=[s.split() for s in (Path(td)/'run.log').read_text().splitlines() if re.fullmatch(r'[sv] \d+ -?\d+ \d+',s)]
  print(arm,json.dumps(dict(requests=1024,single=sum(a=='s' for a,*_ in events),vector=sum(a=='v' for a,*_ in events),value_in_iov=sum(int(z) for a,b,c,z in events if a=='v'),partial=sum(int(b)!=int(c) for a,b,c,z in events),sent=sum(int(c) for a,b,c,z in events))))
