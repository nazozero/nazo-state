"""Real TCP differential: generated std and Fold monomorphs, no mock Engine."""
import os,socket,subprocess,time,json,random
from pathlib import Path
exe=Path(__file__).resolve().parent/'service/target/release/hash-research-server'
def frame(args):return b'*%d\r\n'%len(args)+b''.join(b'$%d\r\n'%len(x)+x+b'\r\n'for x in args)
def reply(f):
 line=f.readline();assert line.endswith(b'\r\n');kind,payload=line[:1],line[1:-2]
 if kind==b'$':
  n=int(payload)
  if n<0:return None
  data=f.read(n);assert len(data)==n and f.read(2)==b'\r\n';return data
 if kind==b'*':return [reply(f)for _ in range(int(payload))]
 if kind==b':':return int(payload)
 return (kind.decode(),payload.decode())
commands=[];rng=random.Random(9696)
for i in range(64):
 k=rng.randbytes(i*5)+i.to_bytes(2,'little');v=rng.randbytes(64+i)
 commands += [[b'SET',k,v],[b'GET',k],[b'EXISTS',k,k],[b'MGET',k,k,b'missing'],[b'SET',k,b'new',b'NX'],[b'GETDEL',k],[b'GET',k],[b'SET',k,v,b'PXAT',b'1'],[b'GET',k],[b'SET',k,v],[b'PEXPIRE',k,b'120000'],[b'PERSIST',k],[b'PTTL',k],[b'DEL',k]]
commands += [[b'SET',b'num',b'0']]+[[b'INCR',b'num']for _ in range(64)]+[[b'GET',b'num'],[b'SET',b'num',b'notint'],[b'INCR',b'num'],[b'GET',b'num']]
outputs=[]
for arm in ['std','fold']:
 s=socket.socket();s.bind(('127.0.0.1',0));port=s.getsockname()[1];s.close()
 p=subprocess.Popen([str(exe),f'127.0.0.1:{port}','128'],env=os.environ|{'HASH_RESEARCH':arm},stdout=subprocess.DEVNULL,stderr=subprocess.PIPE)
 try:
  for _ in range(200):
   try:c=socket.create_connection(('127.0.0.1',port),.2);break
   except OSError:time.sleep(.01)
  c.settimeout(10);f=c.makefile('rb');out=[]
  for chunk in range(0,len(commands),32):
   group=commands[chunk:chunk+32];c.sendall(b''.join(map(frame,group)));out.extend(reply(f)for _ in group)
  c.close();outputs.append(out)
 finally:p.terminate();p.wait(timeout=5)
assert outputs[0]==outputs[1]
for i in range(64):
 r=outputs[0][i*14:(i+1)*14];assert r[1]==commands[i*14][2] and r[2]==2 and r[3]==[r[1],r[1],None] and r[4]is None and r[5]==r[1] and r[6]is None and r[8]is None and r[10:14]==[1,1,-1,1]
assert outputs[0][-4]==b'64' and outputs[0][-1]==b'notint'
print(json.dumps({'commands_per_arm':len(commands),'arms':2,'exact_responses_equal':True,'oracle':True,'coverage':'binary variable-length keys; value ownership; NX; duplicate multi-key reads; GETDEL; absolute expired TTL; renew/cancel; Pipeline32; integer error leaves value unchanged'}))
