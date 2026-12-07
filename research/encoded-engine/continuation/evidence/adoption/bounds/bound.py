#!/usr/bin/env python3
"""Legal requests at the published service ceilings, normal TCP and process restart."""
import hashlib
import json
import os
from pathlib import Path
import socket
import subprocess
import tempfile
import time

here = Path(__file__).resolve().parent
binary = os.environ.get('NAZO_BIN','/home/agent/field-qc/build-after/release/nazo-state-server')
wal_parent = os.environ.get('WAL_PARENT','/workspace/scratch/b52385ba88ad')
port = int(os.environ.get('BOUND_PORT','19952'))
bulk = 64 * 1024 * 1024
frame = bulk + 64 * 1024
crlf = b'\r\n'
header = lambda n: b'$' + str(n).encode() + crlf
def command(*parts):
    return b'*' + str(len(parts)).encode() + crlf + b''.join(header(len(p)) + p + crlf for p in parts)
def set_prefix(k):
    return b'*3\r\n$3\r\nSET\r\n' + header(len(k)) + k + crlf + header(bulk)
def framed_length(k):
    return len(set_prefix(k)) + bulk + len(crlf)
def log(row):
    with (here/'results.jsonl').open('a') as out:
        print(json.dumps(row,sort_keys=True),file=out,flush=True)
def exchange(sock,stream,cmd,reply):
    sock.sendall(cmd)
    got = stream.readline()
    assert got == reply,(got,reply)
def hash_get(sock,stream,key,value):
    sock.sendall(command(b'GET',key))
    h = stream.readline()
    assert h==header(len(value)),h
    digest=hashlib.sha256()
    checked=0
    while checked < len(value):
        piece = stream.read(min(1024*1024,len(value)-checked))
        assert piece and memoryview(piece)==value[checked:checked+len(piece)],checked
        digest.update(piece)
        checked += len(piece)
    assert stream.read(2)==crlf
    return digest.hexdigest()
def small(sock,stream):
    exchange(sock,stream,command(b'SET',b'tiny-check',b'ok'),b'+OK\r\n')
    sock.sendall(command(b'GET',b'tiny-check'))
    assert stream.read(8)==b'$2\r\nok\r\n'
def start_server(mode,db,logs):
    args=[binary,f'127.0.0.1:{port}','64']
    if mode!='memory': args += [str(db),mode]
    proc=subprocess.Popen(args,stdout=logs,stderr=logs)
    try:
        for _ in range(2000):
            if proc.poll() is not None: raise RuntimeError('server exited '+str(proc.returncode))
            try:
                sock=socket.create_connection(('127.0.0.1',port),timeout=.4)
                sock.settimeout(45)
                sock.setsockopt(socket.IPPROTO_TCP,socket.TCP_NODELAY,1)
                return proc,sock
            except (TimeoutError,ConnectionRefusedError): time.sleep(.01)
        raise RuntimeError('startup timeout')
    except BaseException:
        if proc.poll() is None: proc.kill(); proc.wait()
        raise
def case(mode,label):
    key = b'upper-bound' if label=='max-bulk' else b'K' * (frame-bulk)
    if label=='max-frame':
        key = key[:len(key) - (framed_length(key)-frame)]
        assert framed_length(key)==frame
    value = memoryview(hashlib.shake_256((mode+'/'+label+'/64MiB').encode()).digest(bulk))
    digest=hashlib.sha256(value).hexdigest()
    row=dict(mode=mode,case=label,value_bytes=len(value),key_bytes=len(key),set_frame_bytes=framed_length(key),
             value_sha256=digest,checks=[])
    with tempfile.TemporaryDirectory(prefix='adoption-legal-bound-',dir=wal_parent) as tmp:
        db=Path(tmp)/'state'
        stages=['put-get','reopen-delete','reopen-absent'] if mode!='memory' else ['put-get-delete']
        for stage in stages:
            with (here/'server.log').open('a') as logs:
                print('===',mode,label,stage,file=logs,flush=True)
                proc,sock=start_server(mode,db,logs)
                try:
                    with sock,sock.makefile('rb') as stream:
                        if stage.startswith('put-get'):
                            sock.sendall(set_prefix(key)); sock.sendall(value); sock.sendall(crlf)
                            ack=stream.readline()
                            assert ack==b'+OK\r\n',ack
                            assert hash_get(sock,stream,key,value)==digest
                            small(sock,stream)
                            row['checks'] += ['set-ack','get-all-bytes','small-after-large']
                        if stage=='reopen-delete':
                            assert hash_get(sock,stream,key,value)==digest
                            row['checks'] += ['get-all-bytes-after-sigkill']
                        if stage in ('reopen-delete','put-get-delete'):
                            exchange(sock,stream,command(b'DEL',key),b':1\r\n')
                            exchange(sock,stream,command(b'GET',key),b'$-1\r\n')
                            small(sock,stream)
                            row['checks'] += ['delete-one','get-nil','small-after-delete']
                        if stage=='reopen-absent':
                            exchange(sock,stream,command(b'GET',key),b'$-1\r\n')
                            small(sock,stream)
                            row['checks'] += ['nil-after-second-sigkill','small-after-reopen']
                finally:
                    proc.kill()
                    assert proc.wait(timeout=10)==-9
        row['wal_files_after']=sorted((str(p.relative_to(tmp)),p.stat().st_size) for p in Path(tmp).rglob('*') if p.is_file())
    log(row)
if __name__=='__main__':
    assert not (here/'results.jsonl').exists(), 'use an empty output directory'
    for mode in ['memory','write','sync']:
        for name in ['max-bulk','max-frame']:
            case(mode,name)
