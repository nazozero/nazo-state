from common261 import *
client=cli
import random
def frame(*args):return b'*%d\r\n'%len(args)+b''.join(b'$%d\r\n'%len(a)+a+b'\r\n' for a in args)
def pipe(s,f,cmds):
 s.sendall(b''.join(cmds));arr=[]
 for _ in cmds:
  h=f.readline();assert h.endswith(b'\r\n') and not h.startswith(b'-'),h
  if h[:1]==b'$':
   size=int(h[1:]);arr.append(f.read(size+2)[:-2] if size>=0 else None)
  elif h[:1]==b':':arr.append(int(h[1:]))
  else:arr.append(h[1:-2])
 return arr
with open('offered.jsonl','x') as f:
 for r in range(2):
  for j,verb in enumerate(('GET','SETEX')):
   for a in ['base','new'][::1 if (r+j+idx)%2==0 else -1]:
    progs['Nazo']=a+'-server'
    def call():
     with tempfile.TemporaryDirectory(dir=p) as td,serve("Nazo",4,Path(td)) as (port,proc,_):
      seed=99191+r;rng=random.Random(seed);ks=[b'k:%012d'%i for i in range(1024)];ini=[b'0'+rng.randbytes(4095) for k in ks];val=b'1'+rng.randbytes(4095)
      with socket.create_connection(('127.0.0.1',port),2) as s,s.makefile('rb') as buf:
       for i in range(0,1024,16):assert pipe(s,buf,[frame(b'SET',k,v) for k,v in zip(ks[i:i+16],ini[i:i+16])])==[b'OK']*16
       corpus=Path(td)/'corpus';corpus.write_bytes(b''.join(ini)+val)
       z=run('paced',[f'127.0.0.1:{port}',verb,4096,seed,mask(client),corpus,16],client)
       for i in range(0,1024,16):
        vals=pipe(s,buf,[frame(b'GET',k) for k in ks[i:i+16]]);tt=pipe(s,buf,[frame(b'PTTL',k) for k in ks[i:i+16]])
        assert all((v==ini[k] and t==-1) if verb=='GET' else (v==val and 0<t<=300000) for k,(v,t) in enumerate(zip(vals,tt),i))
       return z
    x=dict(host=host,r=r,engine=a,work=verb,seed=99191+r,cores=4,callers=16,width=4096,pipeline=1)
    try:x['m']=call()
    except Exception as e:x['error']=repr(e)
    add(f,x)
