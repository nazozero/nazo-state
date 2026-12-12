"""Same ELF counterfactual. Only stock is a default service."""
import socket,pathlib,tempfile,os
from run import run
def threshold(us):
    def config(addr,stack):
        host,port=addr.split(':')
        with socket.create_connection((host,int(port)),timeout=4) as sock:
            sock.sendall(f"CONFIG SET slowlog-log-slower-than {us}\r\n".encode())
            assert sock.makefile('rb').readline()==b'+OK\r\n'
    return config
modes=dict(stock=None,disabled=threshold(-1),every=threshold(0))
P=pathlib.Path
with tempfile.TemporaryDirectory(dir='.') as tmp:
    w=P(tmp)
    (w/'bin').mkdir()
    for mode in modes:(w/'bin'/mode).symlink_to(P('bin/joined').absolute())
    (w/'client').symlink_to(P('client').absolute())
    os.chdir(w)
    for r in range(6):
        order=list(modes)
        j=r//2
        order=order[j:]+order[:j]
        for mode in (order if r%2==0 else order[::-1]):
            run(mode,('get',16,16,64,16),r,setup=modes[mode])
    os.chdir('..')
