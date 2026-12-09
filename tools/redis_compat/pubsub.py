"""Binary Pub/Sub, pattern, shard, mode and cleanup contracts on real sockets.

Only unordered channel listings, all-membership removal name order and the
relative order of different matching patterns are normalized. Raw frames stay
in the output, including tags, duplicate acknowledgements and push counts.
"""
import argparse
from contextlib import ExitStack, closing
from copy import deepcopy
import hashlib
from itertools import zip_longest
import json
from pathlib import Path
import random
import tempfile
import time

from client_replies import frame, observe as reply_bytes, receipt
from matrix import reference
from streams import server
from wire import Connection, recording


def integer(reply):
    assert reply[0] == ':', reply
    return int(reply[1])


def flow(port, protocol, random_cases=180):
    results = []
    prefix = f'pubsub-{protocol}/'.encode()
    with ExitStack() as stack:
        control, sub, second = [stack.enter_context(closing(Connection(port, protocol))) for _ in range(3)]
        def save(label, args, value, normalized=None):
            results.append(dict(case=label, request=repr(args), raw=deepcopy(value),
                                compared=deepcopy(value if normalized is None else normalized)))
            if control.observations is not None and label in ('memberships', 'messages', 'accepted prefix before removal ack'):
                control.observations.append(dict(port=port, event=label, frames=deepcopy(value)))
            return value

        def ask(*args, client=control, unordered=False):
            reply = client.request(*args)
            normalized = None
            if unordered and reply[0] in ('*', '~'):
                normalized = [reply[0], sorted(reply[1], key=repr)]
            return save('command', args, reply, normalized)

        def members(command, *names, client=sub, all_count=1):
            replies = [client.request(command, *names)]
            if replies[0][0] in ('*', '>'):
                replies.extend(client.read() for _ in range((len(names) or all_count) - 1))
            normalized = None
            if not names and len(replies) > 1:
                # Redis does not promise dictionary iteration order. Counts
                # must still appear in descending order on the actual wire.
                normalized = dict(tags=[r[0] for r in replies],
                                  kinds=[r[1][0] for r in replies],
                                  names=sorted([r[1][1] for r in replies], key=repr),
                                  counts=[r[1][2] for r in replies])
            return save('memberships', (command, *names), replies, normalized)

        def messages(n, client=sub, direct=0):
            values = [client.read() for _ in range(n)]
            # Only distinct pattern destinations have unspecified order.
            normalized = values[:direct] + sorted(values[direct:], key=repr)
            return save('messages', (n, direct), values, normalized)

        def publish(channel, payload=b'payload\x00\xff', shard=False, direct=0):
            count = integer(ask('SPUBLISH' if shard else 'PUBLISH', channel, payload))
            assert 0 <= count <= 16, count
            messages(count, direct=direct)
            return count

        for args in [('PUBSUB',), ('PUBSUB', 'HELP'), ('PUBSUB', 'help', 'x'),
                     ('PUBSUB', 'CHANNELS', 'x', 'y'), ('PUBSUB', 'SHARDCHANNELS', 'x', 'y'),
                     ('PUBSUB', 'NUMPAT', 'x'), ('PUBSUB', 'unknown'),
                     ('PUBSUB', 'NUMSUB'), ('PUBSUB', 'SHARDNUMSUB'),
                     ('PSUBSCRIBE',), ('SUBSCRIBE',), ('SSUBSCRIBE',), ('PUBLISH', 'x')]:
            ask(*args)
        ask('PUBSUB', 'CHANNELS', unordered=True)
        ask('PUBSUB', 'NUMPAT')
        ask('CLIENT', 'SETNAME', prefix + b'client', client=sub)
        x, y, pattern = prefix + b'x', prefix + b'y', prefix + b'*'
        members('PSUBSCRIBE', pattern, x, pattern)
        members('SUBSCRIBE', x, y, x)
        members('SSUBSCRIBE', x)
        ask('PUBSUB', 'NUMPAT')
        ask('PUBSUB', 'NUMSUB', x, y, x, pattern, b'no-such-channel')
        ask('PUBSUB', 'SHARDNUMSUB', x, x, y)
        for glob in (None, prefix + b'?', b'no-match*', b''):
            suffix = () if glob is None else (glob,)
            ask('PUBSUB', 'CHANNELS', *suffix, unordered=True)
            ask('PUBSUB', 'SHARDCHANNELS', *suffix, unordered=True)
        clients = control.request('CLIENT', 'LIST')
        assert clients[0] in ('$', '='), clients
        raw = bytes.fromhex(clients[1])
        if clients[0] == '=':
            assert raw.startswith(b'txt:'), clients
            raw = raw[4:]
        rows = [dict(word.split('=', 1) for word in line.split()) for line in raw.decode().splitlines()]
        row = next(row for row in rows if row.get('name') == (prefix + b'client').decode())
        save('client subscription counters', ('CLIENT', 'LIST'), clients,
             {name: row[name] for name in ('sub', 'psub', 'ssub')})
        publish(x, direct=1)
        publish(x, shard=True, direct=1)
        ask('SELECT', 7)
        publish(x, b'cross-database', direct=1)
        ask('SELECT', 0)
        for args in [('PING',), ('PING', b'\x00\xff'), ('PING', 'a', 'b'),
                     ('PSUBSCRIBE',), ('SUBSCRIBE',), ('GET',), ('whoops',),
                     ('CONFIG', 'GET', 'databases'), ('CLIENT', 'PAUSE', 0),
                     ('PUBSUB', 'NUMPAT'), ('GET', 'absent'), ('SELECT', 3)]:
            ask(*args, client=sub)
        members('UNSUBSCRIBE', x, x, b'missing')
        members('PUNSUBSCRIBE', x, x, b'missing')
        members('UNSUBSCRIBE', all_count=1)
        members('UNSUBSCRIBE', all_count=1)  # null channel retains pattern count
        publish(x)
        members('PUNSUBSCRIBE')
        members('PUNSUBSCRIBE')
        ask('PING', client=sub)  # shard still keeps RESP2 subscription context
        members('SUNSUBSCRIBE')
        ask('PING', client=sub)
        ask('PUBSUB', 'NUMPAT')
        ask('PUBSUB', 'CHANNELS', unordered=True)
        ask('PUBSUB', 'SHARDCHANNELS', unordered=True)
        members('PSUBSCRIBE', b'', b'\x00\xff?')
        publish(b'')
        publish(b'\x00\xffx', b'\x00binary\xff')
        members('PUNSUBSCRIBE', all_count=2)
        members('PSUBSCRIBE', pattern)
        members('PSUBSCRIBE', pattern, client=second)
        ask('PUBSUB', 'NUMPAT')
        count = integer(ask('PUBLISH', x, 'fanout'))
        assert count == 2, count
        messages(1)
        messages(1, client=second)
        members('PUNSUBSCRIBE')
        ask('PUBSUB', 'NUMPAT')
        second.close()
        deadline = time.monotonic() + 3
        while control.request('PUBSUB', 'NUMPAT') != [':', '0']:
            if time.monotonic() >= deadline:
                raise TimeoutError('disconnected pattern membership remained active')
            time.sleep(.002)
        ask('PUBSUB', 'NUMPAT')
        # A publication completed before unsubscribe belongs before its ACK.
        members('PSUBSCRIBE', pattern)
        for i in range(8):
            ask('PUBLISH', x, i)
        sub.sock.sendall(frame(('PUNSUBSCRIBE', pattern)))
        values = [sub.read() for _ in range(9)]
        save('accepted prefix before removal ack', ('PUNSUBSCRIBE', pattern), values)
        members('SUBSCRIBE', x, y)
        members('PSUBSCRIBE', pattern, prefix + b'?')
        members('PUNSUBSCRIBE', all_count=2)
        members('UNSUBSCRIBE', all_count=2)
        ask('PING', client=sub)
        # One pattern at a time makes every glob match a binary wire oracle,
        # including malformed classes and high bytes, without unordered output.
        patterns = [b'', b'*', b'**', b'?', b'??', b'\\', b'\\*', b'[]', b'[^]', b'[',
                    b'[a', b'[^a', b'[z-a]', b'[a-]', b'[\\]]', b'[\\-]', b'[\x00-\xff]',
                    b'*a*b', b'*?*?', b'[\xf0-\xff]*', b'[^\x00-\x7f]', b'\x00*']
        channels = [b'', b'a', b'b', b'z', b']', b'-', b'*', b'\\', b'\x00', b'\xff', b'ab', b'aaab', b'abc']
        rng = random.Random(812)
        pairs = [(p, c) for p in patterns for c in channels]
        alphabet = b'ab*?[]^-\\\x00\xff'
        pairs.extend((bytes(rng.choice(alphabet) for _ in range(rng.randrange(13))),
                      bytes(rng.choice(alphabet) for _ in range(rng.randrange(8)))) for _ in range(random_cases))
        for pattern, channel in pairs:
            members('PSUBSCRIBE', pattern)
            publish(channel, b'glob')
            members('PUNSUBSCRIBE', pattern)
        for grants in (('&*',), ('&pubsub-allowed*',)):
            username = 'pubsub-test-user'
            ask('ACL', 'SETUSER', username, 'reset', 'on', 'nopass', '+@all', *grants)
            with closing(Connection(port, protocol)) as restricted:
                ask('AUTH', username, '', client=restricted)
                for requested in (b'pubsub-allowed*', b'pubsub-allowed?', b'other*'):
                    members('PSUBSCRIBE', requested, client=restricted)
                    members('PUNSUBSCRIBE', requested, client=restricted)
                members('SUBSCRIBE', b'pubsub-allowed-one', client=restricted)
                members('UNSUBSCRIBE', client=restricted)
        ask('ACL', 'DELUSER', 'pubsub-test-user')
        members('PSUBSCRIBE', prefix + b'*')
        members('SSUBSCRIBE', x)
        ask('RESET', client=sub)
        ask('PING', client=sub)
        ask('PUBSUB', 'NUMPAT')
        ask('PUBSUB', 'SHARDCHANNELS', unordered=True)
    return results


def reply_flows(port, protocol):
    off, skip, on = [('CLIENT', 'REPLY', mode) for mode in ('OFF', 'SKIP', 'ON')]
    cases = [
        ('pattern pushes off', [off, ('PSUBSCRIBE', 'reply-pattern*'), ('RESET',), ('PING',)]),
        ('pattern pushes skip', [skip, ('PSUBSCRIBE', 'reply-pattern*'), ('RESET',), ('PING',)]),
        ('empty punsubscribe off', [off, ('PUNSUBSCRIBE',), on, ('PING',)]),
        ('duplicate pattern acks off', [off, ('PSUBSCRIBE', 'a*', 'b*', 'a*'), ('PUNSUBSCRIBE', 'a*', 'a*'), ('RESET',)]),
    ]
    for label, body in (
        ('publish then remove', [('PSUBSCRIBE', 'exec-*'), ('SUBSCRIBE', 'exec-channel'),
                                 ('PUBLISH', 'exec-channel', b'binary\x00\xff'), ('PUBSUB', 'NUMPAT'),
                                 ('PING',), ('PUNSUBSCRIBE', 'exec-*'), ('UNSUBSCRIBE', 'exec-channel')]),
        ('multiple acknowledgement frames', [('PSUBSCRIBE', 'exec-*', 'other*', 'exec-*'),
                                             ('PUBLISH', 'exec-channel', 'payload'),
                                             ('PUNSUBSCRIBE', 'other*', 'exec-*', 'missing')]),
        ('shard and ordinary channels', [('SSUBSCRIBE', 'exec-channel'), ('PSUBSCRIBE', 'exec-*'),
                                        ('SPUBLISH', 'exec-channel', 'shard'), ('PUBLISH', 'exec-channel', 'normal'),
                                        ('SUNSUBSCRIBE', 'exec-channel'), ('PUNSUBSCRIBE', 'exec-*')]),
        ('ordinary commands after subscribing', [('PSUBSCRIBE', 'exec-*'), ('GET', 'absent'), ('PING', 'a', 'b'),
                                                  ('PUBSUB', 'NUMPAT'), ('PUNSUBSCRIBE', 'exec-*')]),
        ('push acknowledgement bypasses reply off', [off, ('PSUBSCRIBE', 'exec-*'), ('PUBLISH', 'exec-channel', 'x'),
                                                     ('PUNSUBSCRIBE', 'exec-*'), on]),
        ('lua publication within transaction', [('PSUBSCRIBE', 'exec-*'),
                                               ('EVAL', "redis.call('SET','pubsub-value','committed'); return redis.call('PUBLISH','exec-channel','lua')", 0),
                                               ('PUNSUBSCRIBE', 'exec-*')]),
    ):
        cases.append(('EXEC ' + label, [('MULTI',), *body, ('EXEC',), ('RESET',), ('GET', 'pubsub-value')]))
    for body in [
            [('PSUBSCRIBE',)], [('PUBSUB', 'NUMPAT', 'x')], [('PUBSUB', 'unknown')],
            [('PSUBSCRIBE', 'exec-*'), ('PUBSUB', 'CHANNELS', 'x', 'y'), ('PUNSUBSCRIBE', 'exec-*')]]:
        cases.append(('EXEC errors and poison', [('MULTI',), *body, ('EXEC',), ('RESET',)]))
    cases.append(('WATCH abort leaves no subscription', [('WATCH', 'pubsub-watch'), ('SET', 'pubsub-watch', 1),
                                                       ('MULTI',), ('PSUBSCRIBE', 'exec-*'),
                                                       ('PUBLISH', 'exec-channel', 'discarded'), ('EXEC',),
                                                       ('PUBSUB', 'NUMPAT'), ('PUBLISH', 'exec-channel', 'after')]))
    return [(label, receipt(reply_bytes(port, protocol, requests))) for label, requests in cases]


def script_flow(port, protocol):
    rows = []
    with closing(Connection(port, protocol)) as sub, closing(Connection(port, protocol)) as publisher:
        def ask(*args):
            reply = publisher.request(*args)
            rows.append((repr(args), reply))
            return reply
        rows.append(('subscribe', sub.request('PSUBSCRIBE', 'script-*')))
        for command, source, receives in (
            ('EVAL', "return redis.call('PUBLISH','script-channel','eval')", True),
            ('EVAL', "redis.call('SET','script-value','committed'); redis.call('PUBLISH','script-channel','error'); return redis.error_reply('expected')", True),
            ('EVAL_RO', "return redis.pcall('PUBLISH','script-channel','forbidden').err", False),
            ('EVAL', "return redis.call('PUBSUB','NUMPAT')", False),
            ('EVAL', "return redis.pcall('PSUBSCRIBE','script-*')", False),
            ('EVAL', "return redis.call('PUBLISH','script-channel',string.rep('x',65537))", True),
        ):
            ask(command, source, 0)
            if receives:
                rows.append(('message', sub.read()))
                ask('GET', 'script-value')
        library = "#!lua name=pubsub_library\nredis.register_function('pubsub_publish',function(keys,args) return redis.call('PUBLISH',args[1],args[2]) end)"
        ask('FUNCTION', 'LOAD', 'REPLACE', library)
        ask('FCALL', 'pubsub_publish', 0, 'script-channel', 'function')
        rows.append(('message', sub.read()))
        ask('FCALL_RO', 'pubsub_publish', 0, 'script-channel', 'forbidden')
        ask('FUNCTION', 'DELETE', 'pubsub_library')
        rows.append(('unsubscribe', sub.request('PUNSUBSCRIBE', 'script-*')))
    return rows


def matrix_flow(port, protocol):
    return ([(row['case'], row['request'], row['compared']) for row in flow(port, protocol)]
            + reply_flows(port, protocol) + script_flow(port, protocol))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--redis-server', required=True)
    parser.add_argument('--nazo-server', required=True)
    parser.add_argument('--output', type=Path)
    args = parser.parse_args()
    failed = checks = 0
    with ExitStack() as stack:
        output = stack.enter_context(args.output.open('w')) if args.output else None
        for mode in (None, 'sync-group'):
            directory = Path(stack.enter_context(tempfile.TemporaryDirectory()))
            with reference(args, 'bare') as left, server(args.nazo_server, directory, mode) as right:
                for protocol in (2, 3):
                    scope = dict(mode=mode or 'memory', protocol=protocol)
                    observed = []
                    for role, port in (('reference', left), ('candidate', right)):
                        with recording() as trace:
                            rows = flow(port, protocol)
                            replies = reply_flows(port, protocol)
                            scripts = script_flow(port, protocol)
                        if output:
                            for row in trace:
                                output.write(json.dumps(dict(scope=scope, role=role, wire=row)) + '\n')
                            for row in rows:
                                output.write(json.dumps(dict(scope=scope, role=role, **row)) + '\n')
                            output.flush()
                            output.write(json.dumps(dict(scope=scope, role=role, scripts=scripts)) + '\n')
                        observed.append([[(r['case'], r['request'], r['compared']) for r in rows], replies, scripts])
                    before = failed
                    for kind, expected, actual in zip(('flow', 'reply suppression', 'Lua publication'), *observed):
                        for index, (a, b) in enumerate(zip_longest(expected, actual)):
                            checks += 1
                            if a != b:
                                failed += 1
                                print(json.dumps(dict(scope=scope, kind=kind, index=index, reference=a, candidate=b)), flush=True)
                    print(json.dumps(dict(scope=scope, checks=sum(map(len, observed[0])), differences=failed-before)), flush=True)
    print(json.dumps(dict(checks=checks, differences=failed,
                          candidate_sha256=hashlib.sha256(Path(args.nazo_server).read_bytes()).hexdigest())))
    raise SystemExit(bool(failed))


if __name__ == '__main__':
    main()
