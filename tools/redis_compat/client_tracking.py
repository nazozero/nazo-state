"""Client-side cache state, invalidations and redirection across execution paths."""
import argparse
from contextlib import closing
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from client_replies import frame
from hash_expiry import reference
from streams import server
from wire import Connection


def barrier(client):
    """Consume complete queued pushes before a unique PING reply, without sleeps."""
    marker = b'tracking-barrier'
    client.sock.sendall(frame(('PING', marker)))
    result = []
    while True:
        row = client.read()
        if row == ['$', marker.hex()] or row == ['*', [['$', b'pong'.hex()], ['$', marker.hex()]]]:
            return result
        result.append(row)


def settings(port, version):
    rows = []
    with closing(Connection(port, version)) as client:
        def query(*args):
            result = client.request(*args)
            rows.append([args, result])
            return result
        for args in [
            ('TRACKING',), ('TRACKING', 'invalid'), ('TRACKING', 'ON', 'invalid'),
            ('TRACKING', 'OFF', 'invalid'), ('TRACKING', 'ON', 'REDIRECT'),
            ('TRACKING', 'ON', 'REDIRECT', '-1'), ('TRACKING', 'ON', 'REDIRECT', 'x'),
            ('TRACKING', 'ON', 'REDIRECT', '01'), ('TRACKING', 'ON', 'PREFIX', 'p'),
            ('TRACKING', 'ON', 'BCAST', 'OPTIN'), ('TRACKING', 'ON', 'OPTIN', 'OPTOUT'),
            ('TRACKING', 'ON', 'BCAST', 'PREFIX', 'p', 'PREFIX', 'prefix'),
            ('CACHING',), ('CACHING', 'YES'), ('GETREDIR', 'extra'),
            ('TRACKINGINFO', 'extra'), ('GETREDIR',), ('TRACKINGINFO',),
        ]:
            query('CLIENT', *args)
        for options in [(), ('NOLOOP',), ('OPTIN',), ('OPTOUT',), ('BCAST',),
                        ('BCAST', 'PREFIX', 'p', 'PREFIX', 'q')]:
            query('CLIENT', 'TRACKING', 'ON', *options)
            query('CLIENT', 'TRACKINGINFO')
            query('CLIENT', 'GETREDIR')
            for mode in ('YES', 'NO', 'invalid'):
                query('CLIENT', 'CACHING', mode)
                query('CLIENT', 'TRACKINGINFO')
            for updated in [(), ('OPTIN',), ('OPTOUT',), ('BCAST',)]:
                query('CLIENT', 'TRACKING', 'ON', *updated)
                query('CLIENT', 'TRACKINGINFO')
            query('CLIENT', 'TRACKING', 'OFF')
            query('CLIENT', 'TRACKINGINFO')
        query('CLIENT', 'TRACKING', 'ON', 'BCAST', 'PREFIX', 'p')
        query('CLIENT', 'TRACKING', 'ON', 'BCAST', 'PREFIX', 'prefix')
        query('CLIENT', 'TRACKING', 'ON', 'BCAST', 'PREFIX', 'q')
        query('CLIENT', 'TRACKINGINFO')
        query('CLIENT', 'TRACKING', 'OFF')
    return rows


def invalidations(port, version):
    rows = []
    with closing(Connection(port, version)) as reader, closing(Connection(port, version)) as writer:
        def query(client, *args):
            result = client.request(*args)
            rows.append([args[0], result])
            return result
        def pushes(label):
            rows.append([label, barrier(reader)])
        query(writer, 'FLUSHALL')
        query(reader, 'CLIENT', 'TRACKING', 'ON')
        query(reader, 'GET', 'cache:missing')
        query(writer, 'SET', 'cache:missing', 'first')
        pushes('missing key invalidation')
        query(writer, 'SET', 'cache:missing', 'second')
        pushes('registration retires after invalidation')
        query(reader, 'GET', 'cache:missing')
        query(writer, 'SET', 'cache:missing', 'second')
        pushes('same-value SET invalidates')
        query(reader, 'GET', 'cache:missing')
        query(writer, 'SET', 'cache:missing', 'not-installed', 'NX')
        pushes('failed NX keeps registration')
        query(writer, 'DEL', 'cache:missing')
        pushes('delete invalidates retained registration')
        query(writer, 'HSET', 'cache:hash', 'field', 'old')
        query(reader, 'GET', 'cache:hash')
        query(writer, 'HSET', 'cache:hash', 'field', 'new')
        pushes('readonly WRONGTYPE still tracks command key')
        query(reader, 'SELECT', 1)
        query(reader, 'GET', 'cache:crossdb')
        query(writer, 'SET', 'cache:crossdb', 'db-zero')
        pushes('logical names are global across databases')
        query(reader, 'SELECT', 0)
        query(reader, 'CLIENT', 'TRACKING', 'ON', 'NOLOOP')
        query(reader, 'GET', 'cache:self')
        query(reader, 'SET', 'cache:self', 'self')
        pushes('NOLOOP self write')
        query(writer, 'SET', 'cache:self', 'peer')
        pushes('NOLOOP also retires its key registration')
        query(reader, 'CLIENT', 'TRACKING', 'OFF')
        for mode, caching in [('OPTIN', 'YES'), ('OPTOUT', 'NO')]:
            query(reader, 'CLIENT', 'TRACKING', 'ON', mode)
            query(reader, 'GET', 'cache:choice')
            query(writer, 'SET', 'cache:choice', 'default')
            pushes(mode + ' default')
            query(reader, 'CLIENT', 'CACHING', caching)
            query(reader, 'CLIENT', 'TRACKINGINFO')
            query(reader, 'GET', 'cache:choice')
            query(writer, 'SET', 'cache:choice', 'chosen')
            pushes(mode + ' selected command')
            query(reader, 'GET', 'cache:choice')
            query(writer, 'SET', 'cache:choice', 'reset')
            pushes(mode + ' subsequent command')
            query(reader, 'CLIENT', 'CACHING', caching)
            query(reader, 'MULTI')
            query(reader, 'GET', 'cache:tx1')
            query(reader, 'GET', 'cache:tx2')
            query(reader, 'EXEC')
            for key in ('cache:tx1', 'cache:tx2'):
                query(writer, 'SET', key, 'committed')
                pushes(mode + ' transaction ' + key)
            query(reader, 'CLIENT', 'TRACKING', 'OFF')
        query(reader, 'CLIENT', 'TRACKING', 'ON', 'BCAST', 'PREFIX', 'cache:b:')
        query(writer, 'SET', 'unrelated', 'value')
        pushes('broadcast ignores unrelated prefix')
        query(writer, 'SET', 'cache:b:first', 'value')
        pushes('broadcast without reads')
        query(writer, 'MSET', 'cache:b:z', 'z', 'cache:b:a', 'a')
        pushes('one command broadcast key ordering')
        query(reader, 'CLIENT', 'TRACKING', 'OFF')
        query(reader, 'CLIENT', 'TRACKING', 'ON')
        query(reader, 'GET', 'cache:flush')
        query(writer, 'SELECT', 1)
        query(writer, 'FLUSHDB')
        pushes('FLUSHDB invalidates all caches')
        query(reader, 'CLIENT', 'TRACKING', 'OFF')
    return rows


def redirects(port, version, receiver_version):
    rows = []
    with closing(Connection(port, version)) as reader, closing(Connection(port, version)) as writer, closing(Connection(port, receiver_version)) as receiver:
        recipient = receiver.request('CLIENT', 'ID')[1]
        # Any RESP2 subscription activates redirection delivery; the special
        # channel need not itself be a literal membership.
        if receiver_version == 2:
            rows.append(['unrelated subscription', receiver.request('SUBSCRIBE', 'unrelated-channel')])
        rows.append(['enable redirect', reader.request('CLIENT', 'TRACKING', 'ON', 'REDIRECT', recipient)])
        rows.append(['redirect id matches receiver', reader.request('CLIENT', 'GETREDIR') == [':', recipient]])
        rows.append(['read', reader.request('GET', 'cache:redirect')])
        rows.append(['write', writer.request('SET', 'cache:redirect', 'changed')])
        rows.append(['redirected invalidation', barrier(receiver)])
        rows.append(['source has no duplicate invalidation', barrier(reader)])
        rows.append(['read again', reader.request('GET', 'cache:redirect')])
        rows.append(['close recipient', writer.request('CLIENT', 'KILL', 'ID', recipient)])
        rows.append(['write after recipient closed', writer.request('SET', 'cache:redirect', 'broken')])
        events = barrier(reader)
        for event in events:
            if event == ['>', [['$', b'tracking-redir-broken'.hex()], [':', recipient]]]:
                event[1][1][1] = '<recipient>'
        rows.append(['broken redirect notification', events])
        info = reader.request('CLIENT', 'TRACKINGINFO')
        for item in info[1] if info[0] == '%' else zip(info[1][::2], info[1][1::2]):
            if item[0] == ['$', b'redirect'.hex()]:
                assert item[1] == [':', recipient], item
                item[1][1] = '<recipient>'
        rows.append(['broken redirect flags', info])
        rows.append(['disable', reader.request('CLIENT', 'TRACKING', 'OFF')])
    return rows


def ordered(port, version):
    """Read/write/flush order must survive EXEC and Lua's physical commit merge."""
    rows = []
    with closing(Connection(port, version)) as reader, closing(Connection(port, version)) as writer:
        for noloop in (False, True):
            for kind in ('exec', 'lua', 'lua_ro'):
                if kind == 'lua_ro':
                    sequences = [(('GET', 'cache:ordered'),)]
                else:
                    sequences = [
                        (('GET', 'cache:ordered'), ('SET', 'cache:ordered', 'new'), ('GET', 'cache:ordered')),
                        (('GET', 'cache:ordered'), ('SET', 'cache:ordered', 'new'), ('GET', 'cache:ordered'), ('SET', 'cache:ordered', 'last')),
                        (('SET', 'cache:ordered', 'new'), ('DEL', 'cache:ordered'), ('GET', 'cache:ordered')),
                        (('GET', 'cache:ordered'), ('FLUSHDB',), ('GET', 'cache:ordered')),
                    ]
                for index, sequence in enumerate(sequences):
                    reader.request('CLIENT', 'TRACKING', 'OFF')
                    writer.request('FLUSHALL')
                    reader.request('CLIENT', 'TRACKING', 'ON', *(('NOLOOP',) if noloop else ()))
                    writer.request('SET', 'cache:ordered', 'old')
                    if kind == 'exec':
                        reader.request('MULTI')
                        for command in sequence:
                            reader.request(*command)
                        reply = reader.request('EXEC')
                    else:
                        calls = ['redis.call(' + ','.join(repr(part) for part in command) + ')' for command in sequence]
                        source = 'local out={};' + ';'.join('out[#out+1]=' + call for call in calls) + ';return out'
                        reply = reader.request('EVAL_RO' if kind == 'lua_ro' else 'EVAL', source, 0)
                    label = [noloop, kind, index]
                    rows.append([label, 'reply', reply])
                    rows.append([label, 'own pushes', barrier(reader)])
                    rows.append([label, 'peer write', writer.request('SET', 'cache:ordered', 'peer')])
                    rows.append([label, 'remaining registration', barrier(reader)])
                    rows.append([label, 'second peer write', writer.request('SET', 'cache:ordered', 'again')])
                    rows.append([label, 'oneshot', barrier(reader)])
        for sequence in [
            [('CLIENT', 'TRACKING', 'ON'), ('GET', 'cache:ordered')],
            [('GET', 'cache:ordered'), ('SET', 'cache:ordered', 'new'), ('CLIENT', 'TRACKING', 'OFF')],
            [('GET', 'cache:ordered'), ('CLIENT', 'TRACKING', 'OFF'), ('SET', 'cache:ordered', 'new'), ('CLIENT', 'TRACKING', 'ON')],
            [('CLIENT', 'CACHING', 'YES'), ('GET', 'cache:ordered'), ('SET', 'cache:ordered', 'new'), ('GET', 'cache:ordered')],
        ]:
            reader.request('CLIENT', 'TRACKING', 'OFF')
            writer.request('SET', 'cache:ordered', 'old')
            reader.request('CLIENT', 'TRACKING', 'ON', 'OPTIN')
            reader.request('MULTI')
            for command in sequence:
                rows.append(['queue settings', command, reader.request(*command)])
            rows.append(['exec settings', reader.request('EXEC')])
            rows.append(['settings pushes', barrier(reader)])
            rows.append(['settings after', reader.request('CLIENT', 'TRACKINGINFO')])
            writer.request('SET', 'cache:ordered', 'peer')
            rows.append(['settings remaining registration', barrier(reader)])
        reader.request('CLIENT', 'TRACKING', 'OFF')
    return rows


def retirement(port, version):
    """Queued configuration outlives the last active subscriber; OFF is lazy."""
    rows = []
    with closing(Connection(port, version)) as reader, closing(Connection(port, version)) as writer:
        def query(client, *args):
            result = client.request(*args)
            rows.append([list(args), result])
            return result

        for terminal in ('EXEC', 'DISCARD', 'poison', 'watch-abort', 'close-peer', 'lua', 'lua-error'):
            key = 'retirement:' + terminal
            with closing(Connection(port, version)) as other:
                query(reader, 'CLIENT', 'TRACKING', 'OFF')
                query(other, 'CLIENT', 'TRACKING', 'ON')
                if terminal == 'watch-abort':
                    query(reader, 'WATCH', key + ':watch')
                query(reader, 'MULTI')
                query(reader, 'CLIENT', 'TRACKING', 'ON')
                query(reader, 'GET', key)
                if terminal in ('lua', 'lua-error'):
                    script = ("return redis.call('GET', KEYS[1])" if terminal == 'lua'
                              else "return redis.error_reply('ERR retirement control')")
                    query(reader, 'EVAL', script, 1, key)
                if terminal == 'poison':
                    query(reader, 'RETIREMENT-UNKNOWN-COMMAND')
                if terminal == 'watch-abort':
                    query(writer, 'SET', key + ':watch', 'changed')
                if terminal == 'close-peer':
                    # QUIT is acknowledged by the owning connection before the
                    # queued reader proceeds. No scheduling sleep is used.
                    query(other, 'QUIT')
                else:
                    query(other, 'CLIENT', 'TRACKING', 'OFF')
                query(writer, 'SET', key, 'before')
                query(reader, 'DISCARD' if terminal == 'DISCARD' else 'EXEC')
                query(reader, 'CLIENT', 'TRACKINGINFO')
                query(writer, 'SET', key, 'after')
                rows.append(['queued configuration invalidations', terminal, barrier(reader)])
                query(reader, 'CLIENT', 'TRACKING', 'OFF')

        # OFF keeps old key registrations. Re-enabling the same live client
        # before a write must retain that inherited observable behaviour.
        query(reader, 'CLIENT', 'TRACKING', 'ON')
        query(reader, 'GET', 'retirement:old-read')
        query(reader, 'CLIENT', 'TRACKING', 'OFF')
        query(reader, 'CLIENT', 'TRACKING', 'ON')
        query(writer, 'SET', 'retirement:old-read', 'changed')
        rows.append(['old read survives OFF/ON', barrier(reader)])
        query(reader, 'GET', 'retirement:old-read')
        query(reader, 'CLIENT', 'TRACKING', 'OFF')
        query(writer, 'SET', 'retirement:old-read', 'while-off')
        query(reader, 'CLIENT', 'TRACKING', 'ON')
        query(writer, 'SET', 'retirement:old-read', 'after-on')
        rows.append(['write while OFF retires old read', barrier(reader)])
        query(reader, 'CLIENT', 'TRACKING', 'OFF')
    return rows


def suite(port, version):
    rows = settings(port, version) + invalidations(port, version) + ordered(port, version) + retirement(port, version)
    for receiver in (2, 3):
        rows += redirects(port, version, receiver)
    return rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--redis-server', required=True)
    parser.add_argument('--nazo-server', required=True)
    args = parser.parse_args()
    expected = {}
    with reference(args) as port:
        for version in (2, 3):
            expected[version] = suite(port, version)
    failures = 0
    for mode in (None, 'write-group', 'sync-group'):
        with TemporaryDirectory() as directory, server(args.nazo_server, Path(directory), mode) as port:
            for version in (2, 3):
                actual = suite(port, version)
                assert len(actual) == len(expected[version])
                for index, (want, got) in enumerate(zip(expected[version], actual)):
                    equal = want == got
                    failures += not equal
                    print(json.dumps({'mode': mode or 'memory', 'resp': version, 'case': index,
                                      'expected': want, 'actual': got, 'equal': equal}), flush=True)
    raise SystemExit(bool(failures))


if __name__ == '__main__':
    main()
