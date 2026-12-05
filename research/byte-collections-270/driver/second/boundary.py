from pathlib import Path
s=Path('common261.py').read_text().replace("[tmp+'/db','sync']","[tmp+'/db','write' if ack=='write' else 'sync']")
Path('boundary_support.py').write_text(s)
from boundary_support import *
with open(host+'-boundary.jsonl','x',buffering=1) as f:
 for policy in ['write','sync']:
  with tempfile.TemporaryDirectory(dir=p) as td:
   td=Path(td); k=b'k\x00\xff'; expired=b'gone'; deadline=int(time.time()*1000)+240000;v=b'\xff'*16384
   for j,arm in enumerate(('base','new','base')):
    progs['Nazo']=arm+'-server'
    with serve('Nazo',4,td,ack=policy) as (port,pr,_):
     if j:
      assert rpc(port,'GET',k)==v+bytes([j-1])
      assert rpc(port,'GET',expired)==None
      lo=time.time()*1000;t=int(rpc(port,'PTTL',k));hi=time.time()*1000
      assert lo+t-3<=deadline<=hi+t+3
     if j<2:
      assert rpc(port,'SET',k,v+bytes([j]))==b'OK'
      assert rpc(port,'PEXPIREAT',k,deadline)==b'1'
      assert rpc(port,'SET',expired,v)==b'OK'
      assert rpc(port,'DEL',expired)==b'1'
      if policy=='write':assert rpc(port,'NZSYNC')==b'OK'
     pr.kill();pr.wait()
     add(f,dict(host=host,policy=policy,opened=arm,step=j,status='OK'))
