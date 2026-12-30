"""Exercise TCP commit fences and recovery on a real WAL."""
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

def start(directory, shim, mode, fault, ack='yes'):
    with socket.socket() as available:
        available.bind(('127.0.0.1', 0))
        port = available.getsockname()[1]
    env = dict(os.environ, LD_PRELOAD=str(shim))
    if fault:
        env[fault] = '1'
    options = [] if mode is None else ['--appendfsync', mode, '--ack-after-write', ack]
    process = subprocess.Popen(
        [SERVER, f'127.0.0.1:{port}', '4', '.', *options], cwd=directory,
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

def synced_prefix(directory, offset):
    # The 250 us turn budget can split a pipeline. POST_EIO fails immediately
    # after the first successful sync. Count complete frames independently.
    data = (directory/'state.wal').read_bytes()[offset:]
    count = 0
    while data:
        assert len(data) >= 20
        length = int.from_bytes(data[:8], 'little')
        assert 0 < length <= len(data) - 20
        data = data[20 + length:]
        count += 1
    assert 1 <= count <= len(KEYS)
    return count

def test(shim, mode, fault):
    with tempfile.TemporaryDirectory(dir=ROOT) as tmp:
        d = Path(tmp)
        process, sock = start(d, shim, mode, fault)
        try:
            offset = (d/'state.wal').stat().st_size
            (d/'armed').touch()
            if mode == 'always':
                (d/'gate').touch()
            with sock, sock.makefile('rb') as reader:
                prefix = frame(b'SET', KEYS[0], b'ignored', b'XX') + frame(b'INCRBY', b'wrong', b'x') if not fault else b''
                if prefix:
                    sock.sendall(prefix)
                    assert reader.readline() == b'$-1\r\n'
                    assert reader.readline().startswith(b'-ERR value is not an integer')
                    assert not (d/'events').exists()
                sock.sendall(b''.join(frame(b'INCR', k) for k in KEYS))
                if (d/'gate').exists():
                    for _ in range(300):
                        if (d/'events').exists() and b's' in (d/'events').read_bytes(): break
                        time.sleep(.005)
                    else: raise TimeoutError('fdatasync gate')
                    assert not select.select([sock], [], [], .04)[0], 'premature ACK'
                    (d/'gate').unlink()
                if fault:
                    assert reader.read() == b''
                else:
                    assert [reader.readline() for k in KEYS] == [b':1\r\n'] * 16
        finally:
            process.kill()
            process.wait()
        events = (d/'events').read_text()
        assert 'v' in events or 'w' in events, events
        if mode == 'always':
            assert events.endswith('s'), events
        else:
            assert 's' not in events, events
        expected_keys = len(KEYS)
        if fault == 'POST_EIO':
            assert events.count('s') == 1, events
            expected_keys = synced_prefix(d, offset)
        elif fault == 'CUT':
            expected_keys = 0 if events.startswith('w') else 1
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

def interrupted_persist(shim, mode, fault):
    """A successful physical prefix determines which keys lost their deadline."""
    with tempfile.TemporaryDirectory(dir=ROOT) as tmp:
        directory = Path(tmp)
        process, sock = start(directory, shim, mode, fault)
        try:
            with sock, sock.makefile('rb') as reader:
                sock.sendall(b''.join(frame(b'SET', k, k * 64, b'PX', b'600000') for k in KEYS))
                assert [reader.readline() for _ in KEYS] == [b'+OK\r\n'] * len(KEYS)
                suffix_offset = (directory/'state.wal').stat().st_size
                (directory/'armed').touch()
                sock.sendall(b''.join(frame(b'PERSIST', k) for k in KEYS))
                assert reader.read() == b''
        finally:
            process.kill()
            process.wait()
        events = (directory/'events').read_text()
        kept = synced_prefix(directory, suffix_offset) if fault == 'POST_EIO' else int(events.startswith('v'))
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
        process, writer = start(directory, shim, 'always', None)
        try:
            with writer, socket.create_connection(writer.getpeername(), 3) as observer:
                observer.settimeout(3)
                with observer.makefile('rb') as stream, writer.makefile('rb') as acknowledgements:
                    observer.sendall(frame(b'PING'))
                    assert stream.readline() == b'+PONG\r\n'
                    (directory/'armed').touch()
                    (directory/'gate').touch()
                    writer.sendall(frame(b'INCR', b'key'))
                    for _ in range(300):
                        if (directory/'events').exists() and b's' in (directory/'events').read_bytes():
                            break
                        time.sleep(.005)
                    else:
                        raise TimeoutError('published writer gate')
                    observer.sendall(frame(b'GET', b'key'))
                    assert stream.readline() == b'$1\r\n' and stream.read(3) == b'1\r\n'
                    assert not select.select([writer], [], [], .04)[0]
                    observer.sendall(frame(b'SET', b'key', b'ignored', b'NX'))
                    assert stream.readline() == b'$-1\r\n'
                    observer.sendall(frame(b'INCR', b'key'))
                    assert not select.select([observer], [], [], .04)[0], 'dependent write ACK'
                    (directory/'gate').unlink()
                    assert acknowledgements.readline() == b':1\r\n'
                    assert stream.readline() == b':2\r\n'
        finally:
            process.kill()
            process.wait()
    print('read and unchanged NX before sync, both writers waited', flush=True)

def policy_gate(shim, mode, ack):
    with tempfile.TemporaryDirectory(dir=ROOT) as tmp:
        directory = Path(tmp)
        proc, sock = start(directory, shim, mode, None, ack)
        try:
            with sock, sock.makefile('rb') as replies:
                def wait_for(events):
                    path = directory/'events'
                    for _ in range(400):
                        if path.exists() and any(c in path.read_text() for c in events):
                            return
                        time.sleep(.01)
                    raise TimeoutError((mode, ack, events))

                (directory/'write-gate').touch()
                (directory/'gate').touch()
                (directory/'armed').touch()
                sock.sendall(frame(b'SET', b'k', b'v'))
                wait_for('wv')
                early = mode != 'always' and ack == 'no'
                if early:
                    assert replies.readline() == b'+OK\r\n'
                else:
                    assert not select.select([sock], [], [], .04)[0]
                (directory/'write-gate').unlink()
                if not early and mode != 'always':
                    assert replies.readline() == b'+OK\r\n'
                if mode != 'no':
                    # No further client traffic should be needed for everysec.
                    wait_for('s')
                if mode == 'everysec' and ack == 'yes':
                    # The first sync cannot certify a later append, or block its write.
                    sock.sendall(frame(b'INCR', b'later'))
                    assert replies.readline() == b':1\r\n'
                if mode != 'always':
                    sock.sendall(frame(b'NZSYNC'))
                    wait_for('s')
                assert not select.select([sock], [], [], .04)[0]
                (directory/'gate').unlink()
                assert replies.readline() == b'+OK\r\n'
                if mode == 'everysec' and ack == 'yes':
                    assert (directory/'events').read_text().count('s') >= 2
                print('policy gate passed', mode or 'default-everysec', ack, flush=True)
        finally:
            proc.kill()
            proc.wait()


def backpressure(shim):
    with tempfile.TemporaryDirectory(dir=ROOT) as tmp:
        directory = Path(tmp)
        proc, sock = start(directory, shim, 'no', None, 'no')
        try:
            with sock, sock.makefile('rb') as replies:
                (directory/'write-gate').touch()
                (directory/'armed').touch()
                sock.sendall(frame(b'SET', b'large', b'a' * 2097152) + frame(b'INCR', b'n') * 256)
                for _ in range(300):
                    if (directory/'events').exists():
                        break
                    time.sleep(.005)
                else:
                    raise TimeoutError('write pressure')
                with socket.create_connection(sock.getpeername(), 3) as observer:
                    observer.sendall(frame(b'STRLEN', b'large'))
                    assert observer.makefile('rb').readline() == b':2097152\r\n'
                assert not select.select([sock], [], [], .05)[0]
                (directory/'write-gate').unlink()
                assert replies.readline() == b'+OK\r\n'
                for n in range(1, 257):
                    assert replies.readline() == b':%d\r\n' % n
                sock.sendall(frame(b'NZSYNC'))
                assert replies.readline() == b'+OK\r\n'
        finally:
            proc.kill()
            proc.wait()
        proc, sock = start(directory, shim, 'no', None, 'no')
        try:
            with sock, sock.makefile('rb') as replies:
                sock.sendall(frame(b'STRLEN', b'large') + frame(b'GET', b'n'))
                assert replies.readline() == b':2097152\r\n'
                assert replies.readline() == b'$3\r\n' and replies.read(5) == b'256\r\n'
        finally:
            proc.kill()
            proc.wait()
    print('large frame backpressure and ordered recovery passed', flush=True)


def stalled_prefix_failure(shim):
    # The second lane must publish while an earlier sync is blocked,
    # but neither request may succeed when that prefix fails.
    with tempfile.TemporaryDirectory(dir=ROOT) as tmp:
        d = Path(tmp)
        proc, first = start(d, shim, 'always', 'POST_EIO')
        try:
            addr = first.getpeername()
            with first, socket.create_connection(addr, 3) as later, socket.create_connection(addr, 3) as reader:
                (d/'gate').touch()
                (d/'armed').touch()
                first.sendall(frame(b'INCR', b'n'))
                for _ in range(300):
                    if (d/'events').exists() and b's' in (d/'events').read_bytes():
                        break
                    time.sleep(.005)
                else:
                    raise TimeoutError('first sync')
                later.sendall(frame(b'INCR', b'n'))
                with reader.makefile('rb') as replies:
                    for _ in range(300):
                        reader.sendall(frame(b'GET', b'n'))
                        assert replies.readline() == b'$1\r\n'
                        if replies.read(3) == b'2\r\n':
                            break
                        time.sleep(.005)
                    else:
                        raise TimeoutError('second publication')
                assert not select.select([first, later], [], [], .02)[0]
                (d/'gate').unlink()
                for client in (first, later):
                    assert client.recv(1024) == b''
                with socket.create_connection(addr, 3) as fresh:
                    fresh.sendall(frame(b'INCR', b'n'))
                    assert fresh.makefile('rb').readline().startswith(b'-MISCONF')
        finally:
            proc.kill()
            proc.wait()
    print('stalled prefix failure seals all lanes', flush=True)


with tempfile.TemporaryDirectory() as build:
    shim = Path(build)/'probe.so'
    subprocess.run(['cc','-O2','-shared','-fPIC',str(Path(__file__).with_name('ordered_pipeline_probe.c')),'-o',str(shim)],check=True)
    for mode, fault in [('always', 'POST_EIO'), ('no', 'CUT')]:
        test(shim, mode, None)
        test(shim, mode, fault)
        interrupted_persist(shim, mode, fault)
    stalled_prefix_failure(shim)
    early_read(shim)
    backpressure(shim)
    policy_gate(shim, None, 'no')  # Directory alone must queue replies and sync while idle.
    for policy in ('no', 'everysec', 'always'):
        for ack in ('yes', 'no'):
            policy_gate(shim, policy, ack)
