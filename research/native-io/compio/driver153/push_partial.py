"""A broker notification must be deliverable while a fragmented request on that socket is still incomplete."""
import contextlib, os, pathlib, socket, sys, tempfile, time
from unittest.mock import patch
sys.path.insert(0,str(pathlib.Path(sys.argv[1])/"research/native-io"))
import run
binary=pathlib.Path(sys.argv[2]).resolve()
for mode in ("ready","payload","hybrid"):
 with patch.dict(os.environ,NAZO_COMPIO_BACKEND="poll",NAZO_COMPIO_SUBMIT=mode):
  with run.launch(binary,mode,limit=2) as (port,p),run.connect(port) as sub,run.connect(port) as publisher:
   channel=b"prefix"; arg=b"kept-in-flight"; f=run.frame
   subscribe=b"*3\r\n$9\r\nsubscribe\r\n$6\r\nprefix\r\n:1\r\n"
   pong=b"*2\r\n$4\r\npong\r\n$0\r\n\r\n"
   sub.sendall(f(b"SELECT",b"739")+f(b"SUBSCRIBE",channel));run.expect(sub,b"+OK\r\n"+subscribe)
   wire=f(b"PING",arg)
   for i in range(24):
    cut=1+i%(len(wire)-1)
    sub.sendall(f(b"PING")+wire[:cut]);run.expect(sub,pong)
    val=bytes([i]);publisher.sendall(f(b"PUBLISH",channel,val));run.expect(publisher,b":1\r\n")
    run.expect(sub,b"*3\r\n$7\r\nmessage\r\n$6\r\nprefix\r\n$1\r\n"+val+b"\r\n")
    sub.sendall(wire[cut:]);run.expect(sub,b"*2\r\n$4\r\npong\r\n$14\r\n"+arg+b"\r\n")
   print(mode,"24 fragmented PINGs verified byte-for-byte after independent broker delivery",flush=True)
