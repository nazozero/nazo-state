"""Exercise default suffix suppression and explicitly grouped recovery on a real WAL."""
import os
from pathlib import Path
import select
import socket
import subprocess
import sys
import tempfile
import time

SERVER = str(Path(sys.argv[1]).resolve())
ROOT = Path(sys.argv[2]).resolve()
KEYS = [f'key{i}'.encode() for i in range(16)]

def frame(*words):
    return b'*%d\r\n' % len(words) + b''.join(
        b'$%d\r\n' % len(word) + word + b'\r\n' for word in words
    )

def start(directory, shim, mode, fault, compact=False):
    with socket.socket() as available:
        available.bind(('127.0.0.1', 0))
        port = available.getsockname()[1]
    env = dict(os.environ, LD_PRELOAD=str(shim))
    if fault:
        env[fault] = '1'
    process = subprocess.Popen(
        [SERVER, f'127.0.0.1:{port}', '4', '.', mode] + (['--compact-wal'] if compact else []), cwd=directory,
        env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        for _ in range(100):
            try:
                sock = socket.create_connection(('127.0.0.1', port), .5)
                sock.settimeout(3)
                sock.sendall(frame(b'PING'))
                with sock.makefile('rb') as ready:
                    assert ready.readline() == b'+PONG\r\n'
                return process, sock
            except OSError:
                if process.poll() is not None:
                    raise RuntimeError('server failed to start')
                time.sleep(.02)
        raise TimeoutError('startup')
    except BaseException:
        process.kill()
        process.wait()
        raise

def test(shim, mode, fault, expected_keys):
    with tempfile.TemporaryDirectory(dir=ROOT) as tmp:
        d = Path(tmp)
        process, sock = start(d, shim, mode, fault)
        try:
            (d/'armed').touch()
            if mode.startswith('sync'):
                (d/'gate').touch()
            with sock, sock.makefile('rb') as reader:
                prefix = frame(b'SET', KEYS[0], b'ignored', b'XX') + frame(b'INCRBY', b'wrong', b'x') if fault == 'POST_EIO' and mode == 'sync-group' else b''
                sock.sendall(prefix + b''.join(frame(b'INCR', k) for k in KEYS))
                if (d/'gate').exists():
                    for _ in range(300):
                        if (d/'events').exists() and b's' in (d/'events').read_bytes(): break
                        time.sleep(.005)
                    else: raise TimeoutError('fdatasync gate')
                    assert not select.select([sock], [], [], .04)[0], 'premature ACK'
                    (d/'gate').unlink()
                if prefix:
                    assert reader.readline() == b'$-1\r\n'
                    assert reader.readline().startswith(b'-ERR value is not an integer')
                if fault:
                    assert reader.readline() == b'-MISCONF storage operation failed\r\n'
                    assert not reader.read(1)
                else:
                    assert [reader.readline() for k in KEYS] == [b':1\r\n'] * 16
        finally:
            process.kill()
            process.wait()
        events = (d/'events').read_text()
        if mode.endswith('-group') and not fault:
            assert events == ('vs' if mode.startswith('sync') else 'v'), events
        (d/'armed').unlink()
        process, sock = start(d, shim, mode, None)
        try:
            with sock, sock.makefile('rb') as reader:
                sock.sendall(b''.join(frame(b'EXISTS', k) for k in KEYS))
                assert [reader.readline() for k in KEYS] == [
                    b':1\r\n' if i < expected_keys else b':0\r\n' for i in range(16)]
        finally:
            process.kill()
            process.wait()
        print(mode, fault or 'success', events, expected_keys, flush=True)

def interrupted_persist(shim, mode, fault, kept):
    """A successful physical prefix determines which keys lost their deadline."""
    with tempfile.TemporaryDirectory(dir=ROOT) as tmp:
        directory = Path(tmp)
        process, sock = start(directory, shim, mode, fault, compact=True)
        try:
            with sock, sock.makefile('rb') as reader:
                sock.sendall(b''.join(frame(b'SET', k, k * 64, b'PX', b'600000') for k in KEYS))
                assert [reader.readline() for _ in KEYS] == [b'+OK\r\n'] * len(KEYS)
                suffix_offset = (directory/'state.wal').stat().st_size
                (directory/'armed').touch()
                sock.sendall(b''.join(frame(b'PERSIST', k) for k in KEYS))
                assert reader.readline() == b'-MISCONF storage operation failed\r\n'
                assert reader.read(1) == b''
        finally:
            process.kill()
            process.wait()
        (directory/'armed').unlink()
        process, sock = start(directory, shim, mode, None)
        try:
            with sock, sock.makefile('rb') as reader:
                for i, k in enumerate(KEYS):
                    sock.sendall(frame(b'GET', k) + frame(b'PTTL', k))
                    value = k * 64
                    assert reader.readline() == b'$%d\r\n' % len(value)
                    assert reader.read(len(value) + 2) == value + b'\r\n'
                    ttl = int(reader.readline()[1:])
                    assert (ttl == -1) if i < kept else (ttl > 0)
        finally:
            process.kill()
            process.wait()
        suffix = (directory/'state.wal').read_bytes()[suffix_offset:]
        for k in KEYS[:kept]:
            length = int.from_bytes(suffix[:8], 'little')
            payload = suffix[20:20 + length]
            assert payload[:3 + len(k)] == bytes([1, 5, len(k)]) + k
            suffix = suffix[20 + length:]
        assert not suffix
        print(mode, fault, "compact PERSIST prefix", kept, flush=True)

def early_read(shim):
    with tempfile.TemporaryDirectory(dir=ROOT) as tmp:
        directory = Path(tmp)
        process, writer = start(directory, shim, 'sync-published', None)
        try:
            # A one-worker server cannot run an observer during a blocked syscall.
            if len(list(Path('/proc', str(process.pid), 'task').iterdir())) < 3:
                writer.close()
                print('single worker: concurrent TCP read gate skipped', flush=True)
                return
            with writer, socket.create_connection(writer.getpeername(), 3) as observer:
                observer.settimeout(3)
                with observer.makefile('rb') as stream, writer.makefile('rb') as acknowledgements:
                    observer.sendall(frame(b'PING'))
                    assert stream.readline() == b'+PONG\r\n'
                    (directory/'armed').touch()
                    (directory/'gate').touch()
                    writer.sendall(frame(b'INCR', b'key') * 16)
                    for _ in range(300):
                        if (directory/'events').exists() and b's' in (directory/'events').read_bytes():
                            break
                        time.sleep(.005)
                    else:
                        raise TimeoutError('published writer gate')
                    observer.sendall(frame(b'GET', b'key'))
                    assert stream.readline() == b'$2\r\n' and stream.read(4) == b'16\r\n'
                    assert not select.select([writer], [], [], .04)[0]
                    observer.sendall(frame(b'SET', b'key', b'ignored', b'NX'))
                    assert not select.select([observer], [], [], .04)[0], 'dependent no-op ACK'
                    (directory/'gate').unlink()
                    assert [acknowledgements.readline() for _ in range(16)] == [b':%d\r\n'%i for i in range(1,17)]
                    assert stream.readline() == b'$-1\r\n'
        finally:
            process.kill()
            process.wait()
    print('published read before sync; dependent NX and writer waited', flush=True)

with tempfile.TemporaryDirectory() as build:
    shim = Path(build)/'probe.so'
    subprocess.run(['cc','-O2','-shared','-fPIC',str(Path(__file__).with_name('ordered_pipeline_probe.c')),'-o',str(shim)],check=True)
    for case in [('sync',None,16), ('sync-group',None,16), ('write-group',None,16),
                 ('sync','POST_EIO',1), ('sync-group','POST_EIO',16), ('write-group','CUT',1),
                 ('sync-published','POST_EIO',16), ('write-published','CUT',1)]:
        test(shim, *case)
    for mode, fault, kept in [('write-group', 'CUT', 1), ('write-published', 'CUT', 1),
                              ('sync-group', 'POST_EIO', 16), ('sync-published', 'POST_EIO', 16)]:
        interrupted_persist(shim, mode, fault, kept)
    early_read(shim)
