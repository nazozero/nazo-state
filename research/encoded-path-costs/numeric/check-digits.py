import json,random,sys,tempfile,socket
from pathlib import Path
repo=Path(sys.argv[1]).resolve(); binary=Path(sys.argv[2]).resolve(); output=Path(sys.argv[3])
sys.path.insert(0,str(repo/'crates/nazo-state-server/tests/linux'))
from write_contract import server,frame,reply
rng=random.Random(0x135)
samples=[0,-1,1,2**63-1,-2**63]
for width in range(1,19):
 for delta in [-1,0,1]:
  samples+= [10**width+delta,-10**width+delta]
samples += [rng.randrange(-2**63,2**63) for _ in range(512)]
with server(binary,[]) as (_,addr),socket.create_connection(addr,timeout=10) as sock,sock.makefile('rb') as inp:
 for idx,n in enumerate(samples):
  key=('k'*((idx%32)+1)).encode()
  previous=int(n/2) if n not in (2**63-1,-2**63) else 0
  delta=n-previous
  want=str(n).encode()
  sock.sendall(frame(b'SET',key,str(previous).encode())+frame(b'INCRBY',key,str(delta).encode())+frame(b'GET',key))
  assert reply(inp)==b'+OK\r\n' and reply(inp)==b':'+want+b'\r\n' and reply(inp)==want
output.write_text(json.dumps(dict(samples=len(samples),keys_1_to_32=True,seed=0x135,passed=True))+'\n')
