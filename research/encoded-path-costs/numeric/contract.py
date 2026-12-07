"""Check the ordinary service reply, deadline and restart contract for conditional updates."""
import argparse, json, socket, sys, tempfile, time
from pathlib import Path
p=argparse.ArgumentParser()
p.add_argument('repo',type=Path);p.add_argument('binary',type=Path);p.add_argument('out',type=Path)
a=p.parse_args()
sys.path.insert(0,str(a.repo/'crates/nazo-state-server/tests/linux'))
from write_contract import frame,reply,server
rows=[]
for mode in ('memory','write','sync'):
 with tempfile.TemporaryDirectory() as d:
  args=[] if mode=='memory' else [str(Path(d)/'state'),mode]
  with server(a.binary.resolve(),args) as (_,addr),socket.create_connection(addr,timeout=20) as sock,sock.makefile('rb') as f:
   def cmd(*args):
    sock.sendall(frame(*args))
    return reply(f)
   deadline_ms=time.time_ns()//1_000_000+60000
   assert cmd(b'SET',b'k',b'8',b'PXAT',str(deadline_ms).encode())==b'+OK\r\n'
   def check_deadline():
    before=time.time_ns()//1_000_000
    remain=int(cmd(b'PTTL',b'k')[1:])
    after=time.time_ns()//1_000_000
    assert deadline_ms-after-4 <= remain <= deadline_ms-before+4, (remain,before,after,deadline_ms)
   check_deadline()
   time.sleep(.075)
   assert cmd(b'INCR',b'k')==b':9\r\n'
   assert cmd(b'INCR',b'k')==b':10\r\n'
   assert cmd(b'DECR',b'k')==b':9\r\n'
   check_deadline()
   assert cmd(b'SET',b'wide',str(2**63-1).encode())==b'+OK\r\n'
   assert cmd(b'INCR',b'wide').startswith(b'-ERR')
   assert cmd(b'GET',b'wide')==str(2**63-1).encode()
   assert cmd(b'SET',b'invalid',b'q')==b'+OK\r\n'
   assert cmd(b'DECR',b'invalid').startswith(b'-ERR') and cmd(b'GET',b'invalid')==b'q'
   assert cmd(b'SET',b'gone',b'9',b'PX',b'3')==b'+OK\r\n'
   until=time.monotonic()+2
   while cmd(b'GET',b'gone') is not None:
    assert time.monotonic()<until
    time.sleep(.002)
   assert cmd(b'INCR',b'gone')==b':1\r\n' and cmd(b'PTTL',b'gone')==b':-1\r\n'
  if mode!='memory':
   with server(a.binary.resolve(),args) as (_,addr),socket.create_connection(addr,timeout=20) as sock,sock.makefile('rb') as f:
    sock.sendall(frame(b'MGET',b'k',b'wide',b'invalid',b'gone'))
    assert reply(f)==[b'9',str(2**63-1).encode(),b'q',b'1']
    check_deadline()
  rows.append(dict(mode=mode,set_pxat_ms=deadline_ms,pttl_tolerance_ms=4,same_width=True,width_transition=True,expired_recreated=True,overflow_kept=True,malformed_kept=True,reopened=mode!='memory'))
a.out.write_text(json.dumps(rows,indent=2)+'\n')
