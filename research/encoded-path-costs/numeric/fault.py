from pathlib import Path
import os,sys,tempfile,subprocess,socket,json
root=Path(sys.argv[1]).resolve(); prog=Path(sys.argv[2]).resolve(); output=Path(sys.argv[3])
sys.path.insert(0,str(root/'crates/nazo-state-server/tests/linux'))
from write_contract import frame,reply,server
rows=[]
with tempfile.TemporaryDirectory() as td:
 shim=Path(td)/'shim.so'
 subprocess.run(['cc','-Wall','-Wextra','-Werror','-shared','-fPIC',str(root/'tools/acceptance/write_contract_probe.c'),'-o',str(shim)],check=True)
 for mode,phase in [('write','eio'),('sync','eio'),('sync','sync-post-eio')]:
  db=Path(td)/(mode+'-'+phase)
  env=dict(os.environ,LD_PRELOAD=str(shim),NAZO_WRITE_DIR=str(db),NAZO_WRITE_PHASE=phase)
  with server(prog,[str(db),mode],env) as (_,addr),socket.create_connection(addr,timeout=5) as sock,sock.makefile('rb') as st:
   sock.sendall(frame(b'SET',b'count',b'41')); assert reply(st)==b'+OK\r\n'
   (db/'armed').write_bytes(b'1')
   sock.sendall(frame(b'PING')+frame(b'INCR',b'count')+frame(b'SET',b'suffix',b'forbidden'))
   assert reply(st)==b'+PONG\r\n'
   err=reply(st); assert err==b'-MISCONF storage operation failed\r\n',(phase,err)
   assert st.read()==b''
  with server(prog,[str(db),mode]) as (_,addr),socket.create_connection(addr,timeout=5) as sock,sock.makefile('rb') as st:
   sock.sendall(frame(b'MGET',b'count',b'suffix'))
   state=reply(st)
   assert state==([b'42',None] if phase=='sync-post-eio' else [b'41',None]), state
  rows.append(dict(mode=mode,phase=phase,counter_after_reopen=int(state[0]),suffix_absent=state[1] is None,prior_ping=True,failed_counter_reply=err.decode().strip()))
output.write_text(json.dumps(rows,indent=2)+'\n')
