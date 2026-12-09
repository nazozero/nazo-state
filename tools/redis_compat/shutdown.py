"""Observe real server exit, replica grace periods, aborts and recovery."""
import argparse
from concurrent.futures import ThreadPoolExecutor
from contextlib import closing, contextmanager
import json
from pathlib import Path
import socket
import subprocess
from tempfile import TemporaryDirectory
import time

from client_replies import frame
from persistence import plain
from replication_offsets import Replica, eventually, offset
from wire import Connection


@contextmanager
def process(args, kind, directory, extra=(), mode=None):
    directory.mkdir(exist_ok=True)
    with socket.socket() as sock:
        sock.bind(('127.0.0.1', 0)); port = sock.getsockname()[1]
    if kind == 'redis':
        command = [args.redis_server, '--bind', '127.0.0.1', '--port', str(port), '--protected-mode', 'no',
                   '--dir', str(directory), '--save', '', '--enable-protected-configs', 'yes',
                   '--repl-diskless-sync-delay', '0', *extra]
    else:
        command = [args.nazo_server, f'127.0.0.1:{port}', '8']
        if mode:
            command.extend([directory/'native', mode])
        command.extend(extra)
    with (directory/'server.log').open('ab') as log:
        child = subprocess.Popen(command, cwd=directory, stdout=log, stderr=subprocess.STDOUT)
        try:
            def ready():
                if child.poll() is not None:
                    raise RuntimeError((directory/'server.log').read_text()[-2500:])
                try:
                    with closing(Connection(port)) as c:
                        return c.request('PING') == ['+', 'PONG']
                except OSError:
                    return False
            assert eventually(ready, 15), 'startup timed out'
            yield port, child
        finally:
            if child.poll() is None:
                child.terminate()
                try:
                    child.wait(3)
                except subprocess.TimeoutExpired:
                    child.kill(); child.wait()


def exchange(c, *command):
    try:
        return c.request(*command)
    except EOFError:
        return 'EOF'
    except ConnectionResetError:
        return 'EOF'


def run(args, output):
    checks = differences = 0
    def check(label, expected, actual):
        nonlocal checks, differences
        checks += 1
        equal = expected == actual
        differences += not equal
        output.write(json.dumps(dict(case=label, equal=equal, expected=expected, actual=actual))+'\n')
        output.flush()

    def basic(kind, root, version):
        result = []
        for index, flags in enumerate(((), ('NOSAVE',), ('SAVE',), ('NOSAVE', 'NOW'), ('SAVE', 'NOW', 'FORCE'))):
            directory = root/str(index)
            with process(args, kind, directory) as (port, child), closing(Connection(port, version)) as c:
                c.request('SET', 'key', 'durable')
                for command in [('SHUTDOWN', 'ABORT'), ('SHUTDOWN', 'SAVE', 'NOSAVE'),
                                ('SHUTDOWN', 'ABORT', 'NOW'), ('SHUTDOWN', 'invalid'),
                                ('MULTI',), ('SHUTDOWN', 'NOSAVE'), ('EXEC',)]:
                    result.append((str(command), exchange(c, *command)))
                result.append((f'{flags}/disconnect', exchange(c, 'SHUTDOWN', *flags)))
                result.append((f'{flags}/exit', child.wait(5)))
                result.append((f'{flags}/RDB exists', (directory/'dump.rdb').exists()))
            with process(args, kind, directory) as (port, child), closing(Connection(port, version)) as c:
                result.append((f'{flags}/recovery', c.request('GET', 'key')))
                result.append((f'{flags}/restart exit', exchange(c, 'SHUTDOWN', 'NOSAVE', 'NOW')))
                child.wait(5)
        directory = root/'failed-save'
        directory.mkdir()
        (directory/'occupied').mkdir()
        with process(args, kind, directory) as (port, child), closing(Connection(port, version)) as c:
            result.append(('choose unwritable destination', c.request('CONFIG', 'SET', 'dbfilename', 'occupied')))
            result.append(('failed SAVE refuses exit', exchange(c, 'SHUTDOWN', 'SAVE', 'NOW')))
            result.append(('after failed SAVE still alive', c.request('PING')))
            result.append(('failed SAVE FORCE exits', exchange(c, 'SHUTDOWN', 'SAVE', 'FORCE', 'NOW')))
            result.append(('FORCE exit status', child.wait(5)))
        directory = root/'aof'
        extra = ('--appendonly', 'yes', '--appendfsync', 'no')
        with process(args, kind, directory, extra) as (port, child), closing(Connection(port, version)) as c:
            c.request('SET', 'aof-key', 'journal')
            result.append(('AOF NOSAVE disconnect', exchange(c, 'SHUTDOWN', 'NOSAVE', 'NOW')))
            result.append(('AOF NOSAVE exits', child.wait(5)))
        with process(args, kind, directory, extra) as (port, child), closing(Connection(port, version)) as c:
            result.append(('AOF survives shutdown without snapshot', c.request('GET', 'aof-key')))
            exchange(c, 'SHUTDOWN', 'NOSAVE', 'NOW'); child.wait(5)
        return result

    def waits(kind, root, version):
        result = []
        with process(args, kind, root, ('--shutdown-timeout', '1')) as (port, child):
            with closing(Connection(port, version)) as c, closing(Replica(port)) as replica:
                with closing(Connection(port, version)) as stopper, closing(Connection(port, version)) as writer, ThreadPoolExecutor() as pool:
                    c.request('SET', 'before', 'v')
                    pending = pool.submit(exchange, stopper, 'SHUTDOWN', 'NOSAVE')
                    time.sleep(.1)
                    result.append(('waits for lagging replica', not pending.done()))
                    result.append(('reads during grace period', c.request('GET', 'before')))
                    blocked = pool.submit(writer.request, 'SET', 'after', 'v')
                    time.sleep(.05)
                    result.append(('writes paused during grace period', not blocked.done()))
                    result.append(('ABORT', c.request('SHUTDOWN', 'ABORT')))
                    result.append(('initiator resumes with error', pending.result(3)))
                    result.append(('paused write resumes', blocked.result(3)))
                    result.append(('ABORT again', c.request('SHUTDOWN', 'ABORT')))
                with closing(Connection(port, version)) as stopper:
                    began = time.monotonic()
                    result.append(('grace timeout disconnect', exchange(stopper, 'SHUTDOWN', 'NOSAVE')))
                    elapsed = time.monotonic()-began
                    result.append(('grace timeout actually waited', .75 <= elapsed <= 3))
                    result.append(('grace timeout exits', child.wait(5)))
        directory = root.parent/(root.name+'-ack')
        with process(args, kind, directory, ('--shutdown-timeout', '10')) as (port, child):
            with closing(Connection(port, version)) as c, closing(Replica(port)) as replica, closing(Connection(port, version)) as stopper, ThreadPoolExecutor() as pool:
                c.request('SET', 'before', 'v')
                pending = pool.submit(exchange, stopper, 'SHUTDOWN', 'NOSAVE')
                time.sleep(.1)
                target = offset(c)
                replica.consume(target); replica.ack(target)
                result.append(('ACK ends grace early', pending.result(3)))
                result.append(('ACK exit status', child.wait(5)))
        return result

    def busy(kind, root, version):
        result = []
        with process(args, kind, root, ('--lua-time-limit', '50')) as (port, child):
            with closing(Connection(port, version)) as c, closing(Connection(port, version)) as script:
                script.sock.sendall(frame(('EVAL', "redis.call('SET','written','yes'); while true do end", 0)))
                assert eventually(lambda: c.request('PING')[0] == '-', 4)
                result.append(('SAVE denied during busy script', c.request('SHUTDOWN', 'SAVE')))
                result.append(('NOSAVE stops busy script', exchange(c, 'SHUTDOWN', 'NOSAVE', 'NOW')))
                result.append(('busy process exit', child.wait(5)))
                result.append(('busy script connection closed', exchange(script, 'PING')))
                result.append(('NOSAVE did not create snapshot', (root/'dump.rdb').exists()))
        return result

    def background(kind, root, version):
        result = []
        for job, flags, extra in [('BGSAVE', ('SAVE', 'NOW'), ()),
                                  ('BGREWRITEAOF', ('NOSAVE', 'NOW'), ('--appendonly', 'yes', '--appendfsync', 'no'))]:
            directory = root/job.lower()
            with process(args, kind, directory, extra) as (port, child), closing(Connection(port, version)) as c:
                payload = bytes(range(256)) * 65536
                assert c.request('SET', 'large', payload) == ['+', 'OK']
                # Read the two accepted replies before shutting down: Redis
                # discards unsent replies when SHUTDOWN shares their pipeline.
                c.sock.sendall(frame((job,)) + frame(('SET', 'tail', 'acknowledged')))
                result.append((job+'/accepted', c.read()[0] == '+'))
                result.append((job+'/tail acknowledged', c.read()))
                c.sock.sendall(frame(('SHUTDOWN', *flags)))
                try:
                    closed = c.read()
                except (EOFError, ConnectionResetError):
                    closed = 'EOF'
                result.append((job+'/shutdown disconnect', closed))
                result.append((job+'/exit', child.wait(10)))
                result.append((job+'/temporary files cleaned', not any(
                    path.is_file() and (path.name.endswith('.tmp') or path.name.startswith('temp-'))
                    for path in directory.rglob('*'))))
            with process(args, kind, directory, extra) as (port, child), closing(Connection(port, version)) as c:
                result.append((job+'/recovered complete large value', c.request('GET', 'large') == ['$', payload.hex()]))
                result.append((job+'/recovered acknowledged tail', c.request('GET', 'tail')))
                exchange(c, 'SHUTDOWN', 'NOSAVE', 'NOW'); child.wait(5)
        return result

    if args.scope in ('all', 'native'):
        for mode in ('sync', 'write', 'sync-published', 'write-published'):
            with TemporaryDirectory() as temporary:
                root = Path(temporary)
                with process(args, 'nazo', root, mode=mode) as (port, child), closing(Connection(port, 3)) as c:
                    c.request('SET', 'native', 'acknowledged')
                    check(mode+'/NOSAVE disconnect', 'EOF', exchange(c, 'SHUTDOWN', 'NOSAVE', 'NOW'))
                    check(mode+'/exit status', 0, child.wait(5))
                with process(args, 'nazo', root, mode=mode) as (port, child), closing(Connection(port, 3)) as c:
                    check(mode+'/native durability survives NOSAVE', ['$', b'acknowledged'.hex()], c.request('GET', 'native'))
                    exchange(c, 'SHUTDOWN', 'NOSAVE', 'NOW'); child.wait(5)

    scopes = [('basic', basic), ('wait', waits), ('busy', busy), ('background', background)]
    for scope, scenario in scopes:
        if args.scope not in ('all', scope):
            continue
        for version in (2, 3):
            with TemporaryDirectory() as temporary:
                root = Path(temporary)
                reference = root/'reference'; reference.mkdir()
                candidate = root/'candidate'; candidate.mkdir()
                expected = scenario('redis', reference, version)
                actual = scenario('nazo', candidate, version)
                for e, a in zip(expected, actual, strict=True):
                    check(f'{scope}/RESP{version}/{e[0]}', e, a)
    return dict(observations=checks, differences=differences, scope=args.scope)


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('--nazo-server', type=Path, required=True)
    parser.add_argument('--redis-server', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--scope', choices=('all', 'basic', 'wait', 'busy', 'native', 'background'), default='all')
    args = parser.parse_args()
    with args.output.open('w') as output:
        result = run(args, output)
    print(json.dumps(result, sort_keys=True))
    if result['differences']:
        raise SystemExit(1)
