"""Run a binary-safe RESP2 workflow through the two official command-line clients."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import socket
import tempfile
import time

def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()

def listener(pid):
    fds=Path(f'/proc/{pid}/fd')
    for _ in range(100):
        sockets={os.readlink(p)[8:-1] for p in fds.iterdir() if os.readlink(p).startswith('socket:[')}
        for row in Path('/proc/net/tcp').read_text().splitlines()[1:]:
            fields=row.split()
            if fields[3]=='0A' and fields[9] in sockets:
                return str(int(fields[1].split(':')[1],16))
        time.sleep(.01)
    raise RuntimeError('owned server listener unavailable')

def frame(*args):
    return b'*%d\r\n'%len(args)+b''.join(b'$%d\r\n'%len(x)+x+b'\r\n' for x in args)

p=argparse.ArgumentParser(description=__doc__)
for name in ('server','redis_cli','valkey_cli','data_parent'):
    p.add_argument(name,type=Path)
args=p.parse_args()
rows=[]
for name,cli in [('redis',args.redis_cli),('valkey',args.valkey_cli)]:
    for mode in ('memory','sync','upstream-memory'):
        with tempfile.TemporaryDirectory(dir=args.data_parent,prefix='v77-cli-') as data:
            argv=[str(args.server),'127.0.0.1:0','16']+([data] if mode=='sync' else [])
            if mode=='upstream-memory':
                with socket.socket() as tmp:
                    tmp.bind(('127.0.0.1',0))
                    reserved=tmp.getsockname()[1]
                upstream=cli.with_name(name+'-server')
                argv=[str(upstream),'--bind','127.0.0.1','--port',str(reserved),'--dir',data,'--save','','--appendonly','no']
            server=subprocess.Popen(argv,stdout=subprocess.PIPE,stderr=subprocess.PIPE)
            try:
                port=listener(server.pid)
                base=[str(cli),'-h','127.0.0.1','-p',port,'--raw']
                def call(cmd,expected,input=None):
                    result=subprocess.run(base+cmd,input=input,capture_output=True,timeout=5,check=True)
                    assert result.stdout==expected,(name,mode,cmd,result.stdout,result.stderr)
                v=b'a\x00b\r\n\xff'
                call(['PING'],b'PONG\n')
                call(['-x','SET','k'],b'OK\n',v)
                call(['GET','k'],v+b'\n')
                call(['EXISTS','k','none','k'],b'2\n')
                commands=frame(b'SET',b'counter',b'7')+frame(b'INCRBY',b'counter',b'5')+frame(b'GET',b'counter')
                piped=subprocess.run(base+['--pipe','--pipe-timeout','3'],input=commands,capture_output=True,timeout=7)
                success=piped.returncode==0 and b'errors: 0, replies: 3' in piped.stdout
                assert success==(mode=='upstream-memory'),(mode,piped.stdout,piped.stderr)

                call(['GET','counter'],b'12\n')
                call(['GETDEL','k'],v+b'\n')
                call(['EXISTS','k'],b'0\n')
                rows.append(dict(client=name,client_version=subprocess.check_output([str(cli),'--version'],text=True).strip(),
                                 client_elf=digest(cli),mode=mode,live_server_elf=digest(Path(f'/proc/{server.pid}/exe')),
                                 pipe_exit=piped.returncode,pipe_stdout=piped.stdout.decode(errors='replace'),
                                 pipe_stderr=piped.stderr.decode(errors='replace'),pipe_complete=success,
                                 counter_after_pipe=12,payload_hex=v.hex(),ordinary_get_set_getdel_exists=True))
            finally:
                server.terminate()
                server.wait(timeout=5)
print(json.dumps(rows,indent=2))
