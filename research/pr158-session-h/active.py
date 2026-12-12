"""Counterexample gate. Force the heavy paths through public config, no product hooks."""
import socket
from run import run
def slowlog(addr,stack):
    host,port=addr.split(':')
    with socket.create_connection((host,int(port)),timeout=4) as c:
        c.sendall(b"CONFIG SET slowlog-log-slower-than 0\r\n")
        assert c.makefile('rb').readline()==b"+OK\r\n"
def tracking(addr,stack):
    host,port=addr.split(':')
    c=stack.enter_context(socket.create_connection((host,int(port)),timeout=4))
    c.sendall(b"CLIENT TRACKING ON BCAST PREFIX outside\r\n")
    assert c.makefile('rb').readline()==b"+OK\r\n"
for r in range(6):
    for func,cell,order in [
        (slowlog,('get',16,4,64,20),['latest','joined']),
        (tracking,('mix',16,4,64,50),['joined','slim'])
    ]:
        for arm in (order if r%2==0 else order[::-1]):
            run(arm,cell,r,setup=func)
