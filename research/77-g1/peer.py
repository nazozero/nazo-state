"""Read/close a deliberately slow local RESP client while another admits ordinary commands."""
import json,socket,sys,tempfile,time
from pathlib import Path
from wire import Peer,Server,decode,frame
binary,root=map(Path,sys.argv[1:])
def send_queue(server_port,peer_port):
    for line in Path('/proc/net/tcp').read_text().splitlines()[1:]:
        f=line.split()
        if int(f[1].split(':')[-1],16)==server_port and int(f[2].split(':')[-1],16)==peer_port:
            return int(f[4].split(':')[0],16)
    return 0
results=[]
for mode in ['memory','sync']:
    for finish in ['read','close']:
        with tempfile.TemporaryDirectory(dir=root) as tmp:
            data=Path(tmp) if mode=='sync' else None
            old=[b'x',b'x',b'x'];new=[b'B',b'A',None];keys=['left','right','retired']
            block=b'z'*(256*1024)
            with Server(binary,data) as server,Peer(server.port) as observer:
                assert observer.call('MSET','left','x','right','x','retired','x','block',block)=='+OK'
                with socket.socket() as slow:
                    slow.settimeout(12)
                    slow.setsockopt(socket.SOL_SOCKET,socket.SO_RCVBUF,16384)
                    slow.connect(('127.0.0.1',server.port))
                    count=12
                    slow.sendall(frame('MGET','block','block')*count + frame('MSET','right','A','left','B') + frame('DEL','retired','retired') + frame('MGET',*keys))
                    until=time.monotonic()+4
                    while (backlog:=send_queue(server.port,slow.getsockname()[1]))<=65536:
                        assert time.monotonic()<until
                        time.sleep(.003)
                    with Peer(server.port) as admitted:
                        assert admitted.call('MGET',*keys)==old
                    if finish=='read':
                        with slow.makefile('rb') as inp:
                            for _ in range(count):assert decode(inp)==[block,block]
                            assert [decode(inp),decode(inp),decode(inp)]==['+OK',1,new]
                if finish=='close':time.sleep(.12)
                expected=old if finish=='close' else new
                assert observer.call('MGET',*keys)==expected
            if data:
                with Server(binary,data) as server, Peer(server.port) as peer:assert peer.call('MGET',*keys)==expected
            results.append(dict(mode=mode,finish=finish,observed_server_send_queue_bytes=backlog,
                                independent_new_connection_read_old=True,final='old' if finish=='close' else 'new',reopened=bool(data)))
print(json.dumps(results,indent=2))
