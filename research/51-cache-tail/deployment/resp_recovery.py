"""Warm-page-cache AOF recovery to fully verified application service; Linux, RESP2."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import signal
import socket
import subprocess
import tempfile
import time
from resp_tail import Client, command, mono, mem


def open_private(binary, path, port, server_core):
    return subprocess.Popen(['taskset','-c',str(server_core),binary,'--bind','127.0.0.1',
         '--port',str(port),'--dir',str(path),'--save','','--appendonly','yes','--appendfsync','always',
         '--auto-aof-rewrite-percentage','0','--daemonize','no'],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)


def wait_ping(p, port):
    limit=mono()+10_000_000_000
    first_connect=None
    while mono()<limit:
        if p.poll() is not None:
            raise RuntimeError(('server exited',p.returncode))
        c=None
        try:
            c=Client(port)
            if first_connect is None:
                first_connect=mono()
            if c.run('PING')==b'PONG':
                return c,first_connect
        except (OSError,ValueError):
            pass
        if c:
            c.close()
        time.sleep(.001)
    raise RuntimeError('startup exceeded 10 s')


def checksum(directory):
    files={}
    for path in sorted(directory.rglob('*')):
        if path.is_file():
            with path.open('rb') as fp:
                files[str(path.relative_to(directory))]=[path.stat().st_size,hashlib.file_digest(fp,'sha256').hexdigest()]
    return files


def execute(binary, repeats, cycles, count, root, server_core):
    portprobe=socket.socket()
    portprobe.bind(('127.0.0.1',0))
    port=portprobe.getsockname()[1]
    portprobe.close()
    source=root/'source'
    source.mkdir()
    p=open_private(binary,source,port,server_core)
    acked=0
    expected={}
    try:
        c,_=wait_ping(p,port)
        assert b'process_id:'+str(p.pid).encode()+b'\r\n' in c.run('INFO','server')
        assert c.run('CONFIG','GET','appendfsync')==[b'appendfsync',b'always']
        def put(pool):
            nonlocal acked
            c.pipe([command('SET',k,v) for k,v in pool],lambda i,v:v==b'OK')
            acked+=len(pool)
            expected.update(pool)
        for generation in range(cycles):
            # Last generation is identical for short/long images.
            tag=0xffffffff if generation==cycles-1 else generation
            put([(f'live:{i}'.encode(),i.to_bytes(4,'big')+tag.to_bytes(4,'big')+b'y'*56) for i in range(count)])
        removed=[f'del:{i}'.encode() for i in range(count//4)]
        expires=[f'exp:{i}'.encode() for i in range(count//4)]
        put([(k,b'x'*64) for k in removed+expires])
        c.pipe([command('DEL',k) for k in removed],lambda i,v:v==1);acked+=len(removed)
        for k in removed: expected[k]=None
        sentinel=b'live:511'
        assert sentinel in expected
        c.run('MSET','pair:a',b'atomic-final','pair:b',b'atomic-final')
        acked+=1
        expected.update({b'pair:a':b'atomic-final',b'pair:b':b'atomic-final'})
        deadline=time.time_ns()//1_000_000+500
        c.pipe([command('PEXPIREAT',k,deadline) for k in expires],lambda i,v:v==1);acked+=len(expires)
        for k in expires: expected[k]=None
        assert time.time_ns()//1_000_000<deadline
        p.kill();p.wait(timeout=3); c.close()
        assert p.returncode==-signal.SIGKILL
    finally:
        if p.poll() is None: p.kill();p.wait()
    # Offline TTL expiry is intentional fixture preparation and is outside launch-to-ready RTO.
    time.sleep(max(0,(deadline+10-time.time_ns()/1_000_000)/1000))
    frozen=checksum(source)
    assert any(x.endswith('.aof') for x in frozen)
    expected_live=sum(v is not None for v in expected.values())
    results=[]
    for ix in range(repeats):
        path=root/f'restore-{ix}'
        shutil.copytree(source,path)
        assert checksum(path)==frozen
        launch=mono()
        p=open_private(binary,path,port,server_core)
        try:
            c,first_connect=wait_ping(p,port)
            ping=mono()
            pairs=sorted(expected.items())
            # MODE: static application requires full key and value verification before serving.
            # Normal data commands must be accepted before the gate can complete.
            c.pipe([command('GET',k) for k,v in pairs],lambda i,v:v==pairs[i][1])
            assert c.run('DBSIZE')==expected_live
            verify=mono()
            # First application call uses a fresh connection and verifies all bytes.
            app=Client(port)
            assert app.run('GET',sentinel)==expected[sentinel]
            ready=mono()
            app.close()
            assert b'process_id:'+str(p.pid).encode()+b'\r\n' in c.run('INFO','server')
            r={'repeat':ix,'launch_to_first_connect_us':(first_connect-launch)/1000,
               'launch_to_first_pong_us':(ping-launch)/1000,'launch_to_verified_state_us':(verify-launch)/1000,
               'launch_to_first_correct_app_reply_us':(ready-launch)/1000,
               'full_verified_keys':len(expected),'verified_dbsize':expected_live,'image_bytes':sum(t[0] for t in frozen.values()),
               'server':mem(p.pid),'client':mem(os.getpid())}
            results.append(r)
            c.close()
        finally:
            if p.poll() is None:p.terminate();p.wait(timeout=10)
    return {'acknowledged_setup_commands':acked,'kill_after_final_ack':True,'ttl_expired_during_offline_interval':len(expires),
            'oracle':'full key/payload/null/dbsize including two-key MSET, then new client GET correct payload',
            'preparation':'one killed image reused only after SHA-256-verified copy; warm page cache, no sector/power faults',
            'source_files':frozen,'history_generations':cycles,'runs':results}


if __name__=='__main__':
    ap=argparse.ArgumentParser()
    ap.add_argument('binary',type=Path);ap.add_argument('output',type=Path)
    ap.add_argument('--client-cpu',type=int,default=7);ap.add_argument('--server-cpu',type=int,default=8)
    args=ap.parse_args()
    os.sched_setaffinity(0,{args.client_cpu})
    binary=str(args.binary.resolve())
    rows=[]
    for cycles in (1,16):
        with tempfile.TemporaryDirectory(prefix='u51-rto-') as root:
            rows.append(execute(binary,3,cycles,1024,Path(root),args.server_cpu))
    args.output.parent.mkdir(parents=True,exist_ok=True)
    args.output.write_text(json.dumps({'binary_sha256':hashlib.file_digest(open(binary,'rb'),'sha256').hexdigest(),
        'version':subprocess.check_output([binary,'--version'],text=True).strip(),'client_cpu':args.client_cpu,'server_cpu':args.server_cpu,'images':rows},indent=2)+'\n')
