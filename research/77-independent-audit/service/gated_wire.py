"""Use observed entry into fdatasync or EPOLLOUT to order the assertions."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import select
import socket
import subprocess
import sys
import tempfile
import time

parser = argparse.ArgumentParser(description=__doc__)
for name in ('binary', 'helpers', 'probe'):
    parser.add_argument('--' + name, type=Path, required=True)
args = parser.parse_args()
sys.path.insert(0, str(args.helpers))
from server_harness import server, frame

core = min(os.sched_getaffinity(0))
binary = args.binary.resolve()
with tempfile.TemporaryDirectory() as area:
    root = Path(area)
    names = ('ARM','ENTER','RELEASE','SYNC_OK','BLOCKED')
    marks = {name:root/name for name in names}
    env = os.environ | {'LD_PRELOAD':str(args.probe.resolve())} | {'V42_'+k:str(v) for k,v in marks.items()}
    def wait_for(path):
        deadline = time.monotonic()+8
        while not path.exists():
            assert time.monotonic() < deadline, str(path)
            time.sleep(.001)
    def request(peer,stream,command,expected):
        peer.sendall(frame(*command))
        assert stream.readline() == expected
    # Wait for the service thread to reach the sync wrapper before examining the wire.
    with server('nazo', binary, core, directory=root/'db',sync=True,env=env) as (addr,proc):
        with socket.create_connection(addr,3) as sock, sock.makefile('rb') as stream:
            marks['ARM'].touch()
            sock.sendall(frame(b'SET',b't',b'a') + frame(b'GET',b't'))
            wait_for(marks['ENTER'])
            assert not select.select([sock],[],[],.040)[0]
            assert not marks['SYNC_OK'].exists()
            marks['RELEASE'].touch()
            assert stream.readline() == b'+OK\r\n'
            assert marks['SYNC_OK'].exists()
            assert stream.readline() == b'$1\r\n' and stream.read(3)==b'a\r\n'
            proc.kill()
            assert proc.wait()==-9
    with server('nazo',binary,core,directory=root/'db',sync=True) as (addr,proc):
        with socket.create_connection(addr,3) as sock, sock.makefile('rb') as stream:
            request(sock,stream,[b'GET',b't'],b'$1\r\n')
            assert stream.read(3) == b'a\r\n'
    print(json.dumps({'case':'sync-before-wire-ack','entered_before_check':True,'no_readability_during_hold_ms':40,
                      'real_sync_returned_zero_before_ok':True,'responses':['OK','a'],'sigkill_reopen':'a',
                      'elf':hashlib.sha256(binary.read_bytes()).hexdigest()}),flush=True)
    # Suspend peer reads across large replies. Only the slow socket can request output readiness.
    # Check the independent peer while the suffix is queued, then verify every byte as it drains.
    marks['BLOCKED'].unlink(missing_ok=True)
    value = b'p' * (512 * 1024)
    copies = 24
    for sync in [False,True]:
        with server('nazo',binary,core,directory=root/'slow-db' if sync else None,sync=sync,env=env) as (addr,proc):
            with socket.create_connection(addr,8) as ctl, ctl.makefile('rb') as replies, socket.socket() as slow:
                slow.setsockopt(socket.SOL_SOCKET,socket.SO_RCVBUF,4096)
                slow.settimeout(6)
                slow.connect(addr)
                request(ctl,replies,[b'SET',b'value',value],b'+OK\r\n')
                slow.sendall(frame(b'GET',b'value')*copies + frame(b'SET',b'suffix',b'done'))
                wait_for(marks['BLOCKED'])
                request(ctl,replies,[b'PING'],b'+PONG\r\n')
                request(ctl,replies,[b'EXISTS',b'suffix'],b':0\r\n')
                with slow.makefile('rb') as drain:
                    for _ in range(copies):
                        assert drain.readline()==b'$524288\r\n'
                        assert drain.read(len(value))==value and drain.read(2)==b'\r\n'
                    assert drain.readline()==b'+OK\r\n'
                request(ctl,replies,[b'EXISTS',b'suffix'],b':1\r\n')
                marks['BLOCKED'].unlink()
        print(json.dumps({'case':'output-backpressure','mode':'sync' if sync else 'memory','epoll_mod_out':True,
                          'payload_bytes_per_reply':len(value),'verified_replies':copies,
                          'control_ping':'PONG','suffix_before_drain':0,'suffix_after_drain':1,
                          'elf':hashlib.sha256(binary.read_bytes()).hexdigest()}),flush=True)
