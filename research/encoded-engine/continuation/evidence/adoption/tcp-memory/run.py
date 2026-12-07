#!/usr/bin/env python3
"""Run from the evidence directory. Set the *_BIN env vars to relocate."""
import hashlib
import json
import os
import pathlib
import select
import signal
import socket
import subprocess
import sys
import tempfile
import time

path = pathlib.Path(__file__).resolve().parent
build = path.parent / 'build'
bins = {
    'nazo': '/home/agent/field-qc/build-after/release/nazo-state-server',
    'kevy': str(build / 'kevy-v7.0.0-x86_64-unknown-linux-gnu/kevy'),
    'kivi': str(build / 'kividb/kividb'),
    'redis': '/home/agent/adoption-redis/src/redis-server',
    'valkey': '/workspace/scratch/f24e11454917/toolchain/valkey-9.2.1/src/valkey-server',
}
bins = {name: os.environ.get(name.upper() + '_BIN', loc) for name, loc in bins.items()}
client = os.environ.get('CLIENT_BIN', str(build / 'client'))
conns = 8
port = int(os.environ.get('PANEL_PORT', '19931'))
server_cpus = os.environ.get('SERVER_CPUS', '0-2')
client_cpus = os.environ.get('CLIENT_CPUS', '3,4')
threads = os.environ.get('PEER_THREADS', '3')
profiles = [
    ('get32', 'get', 1, 32, 6144), ('set32', 'set', 1, 32, 6144),
    ('mix32', 'mix', 1, 32, 6144), ('mix32-p16', 'mix', 16, 32, 24576),
    ('hot-incr', 'hot', 1, 1, 6144), ('get4096', 'get', 1, 4096, 6144),
    ('get65536', 'get', 1, 65536, 1024),
]
def server_args(name, tmp):
    base = ['--bind', '127.0.0.1', '--port', str(port)]
    if name == 'nazo':
        return [f'127.0.0.1:{port}', '64']
    if name in ('valkey', 'redis'):
        return base + ['--save', '', '--appendonly', 'no', '--dir', tmp, '--io-threads', threads]
    args = base + ['--dir', tmp, '--threads', threads]
    return args + (['--no-aof'] if name == 'kevy' else ['--update-check', 'no'])
def launch(cmd, **kwargs): return subprocess.Popen(cmd, **kwargs)
def read_line(proc, timeout):
    assert select.select([proc.stdout], [], [], timeout)[0], 'client timeout'
    return proc.stdout.readline().strip()
def cpu(pid):
    # Process utime+stime covers live and exited threads in this process.
    s = pathlib.Path(f'/proc/{pid}/stat').read_text().rsplit(')',1)[1].split()
    return int(s[11]) + int(s[12])
def mem(pid):
    s = pathlib.Path(f'/proc/{pid}/smaps_rollup').read_text().splitlines()
    return {row.split(':',1)[0]: int(row.split()[1]) for row in s if row.startswith(('Pss:', 'Rss:'))}
def shutdown(proc):
    if proc and proc.poll() is None:
        proc.terminate()
        try: proc.wait(timeout=2)
        except subprocess.TimeoutExpired:
            proc.kill(); proc.wait()
def run(engine, profile, rnd):
    label, mode, depth, size, count = profile
    sv = cl = None
    with tempfile.TemporaryDirectory(prefix='tcp-peer-') as tmp:
        with open(path/'launch.log', 'a+') as log:
            print(f'=== {rnd} {label} {engine}', file=log, flush=True)
            args = ['taskset','-c',server_cpus,bins[engine]] + server_args(engine,tmp)
            try:
                sv = launch(args, stdout=log, stderr=log, cwd=tmp)
                for _ in range(400):
                    if sv.poll() is not None: raise RuntimeError('server exited: ' + str(sv.returncode))
                    try:
                        with socket.create_connection(('127.0.0.1',port),timeout=.1): break
                    except OSError: time.sleep(.015)
                else: raise RuntimeError('server readiness timeout')
                cargs = ['taskset','-c',client_cpus,client,str(port),mode,str(conns),str(depth),str(size),str(count)]
                cl = launch(cargs, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=log, text=True, bufsize=1)
                assert read_line(cl,60) == 'READY', 'bad ready'
                before = mem(sv.pid)
                cpu_start = cpu(sv.pid)
                cl.stdin.write('\n'); cl.stdin.flush()
                assert read_line(cl,100) == 'DONE', 'bad done'
                ticks = cpu(sv.pid) - cpu_start
                after = mem(sv.pid)
                cl.stdin.write('\n'); cl.stdin.flush()
                result = json.loads(read_line(cl,60))
                assert cl.wait(timeout=3) == 0
                result.update(round=rnd, profile=label, engine=engine, connections=conns, pipeline=depth,
                              value_bytes=None if mode=='hot' else size, processes_cpu_ticks=ticks,
                              ticks_per_s=os.sysconf('SC_CLK_TCK'), before_kib=before, after_kib=after,
                              temp_files=sorted(os.listdir(tmp)))
                return result
            finally: shutdown(cl); shutdown(sv)
def emit(row):
    line = json.dumps(row, sort_keys=True)
    with open(path/'raw.jsonl', 'a') as fp: print(line, file=fp)
    print(row['round'], row['profile'], row['engine'], round(row['ops']*1e9/row['ns']), flush=True)
if __name__ == '__main__':
    order = list(bins)
    rounds = int(os.environ.get('ROUNDS','5'))
    if len(sys.argv)>1:
        emit(run(sys.argv[1], next(p for p in profiles if p[0] == sys.argv[2]), -1))
    else:
        for rnd in range(rounds):
            for index, profile in enumerate(profiles):
                # Five-way Latin rotation within each profile. All arms occupy every position once.
                offset = (rnd + index) % len(order)
                for name in order[offset:] + order[:offset]:
                    emit(run(name,profile,rnd))
