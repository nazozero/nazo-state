#!/usr/bin/env python3
"""Actual default ELF cold/warm Lua resource and lifecycle oracle, not timing."""
import hashlib
import json
import os
import pathlib
import signal
import socket
import subprocess as sp
import sys
from measure import EXPECTED

P = pathlib.Path
inputs, output = map(lambda x: P(x).resolve(), sys.argv[1:])
output.mkdir(exist_ok=False)
digest = lambda p: hashlib.sha256(p.read_bytes()).hexdigest()
receipt = {'scope': 'Resource/lifecycle observations only; no local throughput or latency inference.',
           'controller_sha256': digest(P(__file__)),
           'measurement_controller_sha256': digest(P(__file__).with_name('measure.py')),
           'expected_sources': EXPECTED, 'server_cpus': [0, 1], 'runs': []}

def expire(*_):
    raise TimeoutError('resource oracle exceeded 55 seconds')

def response(stream):
    head = stream.readline()
    assert head.endswith(b'\r\n'), head
    if head[:1] in [b'+', b'-']:
        return head
    if head[:1] == b':':
        return int(head[1:-2])
    if head[:1] == b'$':
        count = int(head[1:-2])
        if count == -1:
            return None
        payload = stream.read(count+2)
        assert len(payload) == count+2 and payload[-2:] == b'\r\n'
        return payload[:-2]
    raise AssertionError(head)

def request(sock, stream, *args):
    args = [a if isinstance(a, bytes) else str(a).encode() for a in args]
    sock.sendall(b'*'+str(len(args)).encode()+b'\r\n'+b''.join(
        b'$'+str(len(a)).encode()+b'\r\n'+a+b'\r\n' for a in args))
    return response(stream)

def snapshot(pid):
    threads = []
    for task in sorted(P(f'/proc/{pid}/task').iterdir()):
        status = dict(x.split(':', 1) for x in (task/'status').read_text().splitlines() if ':' in x)
        threads.append({'tid': int(task.name), 'name': status['Name'].strip(),
                        'cpus': status['Cpus_allowed_list'].strip()})
    memory = {x.split(':')[0]: int(x.split()[1])
              for x in P(f'/proc/{pid}/smaps_rollup').read_text().splitlines()
              if x.startswith(('Rss:', 'Pss:', 'Pss_Anon:', 'Pss_File:'))}
    return {'threads': threads, 'memory_kib': memory}

signal.signal(signal.SIGALRM, expire)
try:
    for index, role in enumerate(['parent', 'thread_only', 'candidate', 'candidate', 'thread_only', 'parent']):
        product = inputs/role
        manifest = json.loads((product/'manifest.json').read_text())
        assert manifest['complete']
        elf = manifest['binaries']['server']
        assert digest(product/'server') == elf['sha256']
        assert manifest['source']['commit'] == EXPECTED[role]
        row = {'index': index, 'role': role, 'source': manifest['source'], 'elf': elf, 'complete': False}
        receipt['runs'].append(row)
        process = None
        signal.alarm(55)
        try:
            with (output/f'{index}-{role}.log').open('w') as error:
                process = sp.Popen(['taskset', '-c', '0,1', str(product/'server'), '127.0.0.1:0', '128'],
                                   stdout=sp.PIPE, stderr=error, text=True)
                address = process.stdout.readline().strip()
                assert address.startswith('127.0.0.1:'), address
                with socket.create_connection(('127.0.0.1', int(address.split(':')[1])), timeout=10) as sock:
                    with sock.makefile('rb') as stream:
                        assert request(sock, stream, 'PING') == b'+PONG\r\n'
                        row['cold'] = snapshot(process.pid)
                        cold = [t for t in row['cold']['threads'] if t['name'] == 'nazo-lua']
                        assert len(cold) == (1 if role == 'parent' else 0), cold
                        assert request(sock, stream, 'EVAL', 'return 13', 0) == 13
                        row['warm'] = snapshot(process.pid)
                        lua = [t for t in row['warm']['threads'] if t['name'] == 'nazo-lua']
                        assert len(lua) == 1, lua
                        main = next(t for t in row['warm']['threads'] if t['tid'] == process.pid)
                        assert lua[0]['cpus'] == main['cpus'] == '0-1', (lua, main)
                        assert request(sock, stream, 'EVAL', "redis.call('SET','cold-lua','ready');return redis.call('GET','cold-lua')", 0) == b'ready'
                        assert request(sock, stream, 'GET', 'cold-lua') == b'ready'
                        row['reused'] = snapshot(process.pid)
                        assert [t['tid'] for t in row['reused']['threads'] if t['name'] == 'nazo-lua'] == [lua[0]['tid']]
                        sock.sendall(b'*2\r\n$8\r\nSHUTDOWN\r\n$6\r\nNOSAVE\r\n')
                        assert stream.read() == b''
                row['exit'] = process.wait(timeout=10)
                assert row['exit'] == 0
                row['complete'] = True
        finally:
            signal.alarm(0)
            if process is not None and process.poll() is None:
                process.terminate()
                process.wait(timeout=5)
    receipt['complete'] = True
except BaseException as error:
    receipt.update(complete=False, error=repr(error))
    raise
finally:
    (output/'receipt.json').write_text(json.dumps(receipt, indent=2, sort_keys=True)+'\n')
