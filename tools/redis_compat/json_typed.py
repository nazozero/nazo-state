"""Exact JSON wire behavior, legacy RDB import, WATCH, and durable recovery."""
import argparse
from contextlib import closing
import json
from pathlib import Path
import struct
import tempfile

from json_typed_cases import cases
from matrix import reference
from rdb_wire import dump, length, module_id
from streams import server
from wire import Connection


def legacy_payloads():
    def uint(value):
        return b'\x02' + length(value)
    def string(value):
        return b'\x05' + length(len(value)) + value
    def node(value):
        if value is None:
            return uint(1)
        if isinstance(value, bool):
            return uint(16) + string(b'1' if value else b'0')
        if isinstance(value, str):
            return uint(2) + string(value.encode())
        if isinstance(value, int):
            return uint(8) + uint(value & ((1 << 64) - 1))
        if isinstance(value, float):
            return uint(4) + b'\x04' + struct.pack('<d', value)
        if isinstance(value, list):
            return uint(64) + uint(len(value)) + b''.join(map(node, value))
        return (uint(32) + uint(len(value)) + b''.join(
            uint(128) + string(key.encode()) + node(item) for key, item in value.items()))

    document = {'nums': [1, -2, 1.5, 0.3], 'ok': True, 'text': 'legacy', 'nil': None}
    text = json.dumps(document, separators=(',', ':')).encode()
    for version, body in [(0, node(document)), (2, string(text) + uint(0)),
                          (2, string(text) + uint(1) + string(b'old index') + string(b'old field')),
                          (3, string(text))]:
        yield f'JSON legacy {version}', dump(b'\x07' + length(module_id('ReJSON-RL', version)) + body + b'\0')


def behavior(port, protocol):
    rows = []
    with closing(Connection(port, protocol)) as client, closing(Connection(port, protocol)) as watcher:
        def observe(label, command, connection=client):
            reply = connection.request(*command)
            rows.append([label, reply])
            return reply
        for label, command in cases(protocol):
            observe(label, command)
        key = 'json:watched'
        changes = [('JSON.NUMINCRBY', key, '$[0]', '0.0001'),
                   ('JSON.CLEAR', key, '$[0]'),
                   ('JSON.SET', key, '$', '[1e100]', 'FPHA', 'FP16'),
                   ('JSON.ARRTRIM', key, '$', 0, -1),
                   ('JSON.MSET', key, '$[0]', '7', key, '$[99]', '8')]
        for change in changes:
            observe('JSON WATCH setup', ('JSON.SET', key, '$', '[0.3,0.1]', 'FPHA', 'FP16'))
            observe('JSON WATCH ttl setup', ('PEXPIREAT', key, 4000000000000))
            observe('JSON WATCH registration', ('WATCH', key), watcher)
            observe('JSON WATCH mutation', change)
            observe('JSON WATCH MULTI', ('MULTI',), watcher)
            observe('JSON WATCH queued PING', ('PING',), watcher)
            observe('JSON WATCH outcome', ('EXEC',), watcher)
            observe('JSON WATCH ttl retained', ('PEXPIRETIME', key))
            observe('JSON WATCH contents', ('JSON.GET', key))
        attempts = [
            ('missing input', None, ('JSON.SET', key, '$', 'bad')),
            ('NX keeps value', '1', ('JSON.SET', key, '$', '2', 'NX')),
            ('zero clear', '0', ('JSON.CLEAR', key, '$')),
            ('missing numeric input', None, ('JSON.NUMINCRBY', key, '$', 'bad')),
            ('unused numeric input', '"a"', ('JSON.NUMINCRBY', key, '$', 'bad')),
            ('numeric input error', '1', ('JSON.NUMINCRBY', key, '$', 'bad')),
            ('unused string input', '1', ('JSON.STRAPPEND', key, '$', 'bad')),
            ('string input error', '"a"', ('JSON.STRAPPEND', key, '$', 'bad')),
            ('append input before open', '[1]', ('JSON.ARRAPPEND', key, '$', 'bad')),
            ('append encoding before open', '"a"', ('JSON.STRAPPEND', key, '$', b'"\xff"')),
            ('set encoding before open', '1', ('JSON.SET', key, '$', b'"\xff"')),
            ('hint before open', '1', ('JSON.SET', key, '$', '[1.5]', 'FPHA', 'invalid')),
        ]
        for label, value, change in attempts:
            prefix = 'JSON WATCH phase ' + label
            observe(prefix + ' reset', ('DEL', key))
            if value is not None:
                observe(prefix + ' setup', ('JSON.SET', key, '$', value))
                observe(prefix + ' ttl', ('PEXPIREAT', key, 4000000000000))
            observe(prefix + ' watch', ('WATCH', key), watcher)
            observe(prefix + ' attempt', change)
            observe(prefix + ' MULTI', ('MULTI',), watcher)
            observe(prefix + ' PING', ('PING',), watcher)
            observe(prefix + ' EXEC', ('EXEC',), watcher)
            observe(prefix + ' retained value', ('JSON.GET', key))
            observe(prefix + ' retained expiry', ('PEXPIRETIME', key))
        batch_keys = ['json:phase:first', 'json:phase:error', 'json:phase:tail']
        for watched in batch_keys:
            prefix = 'JSON MSET opened prefix ' + watched
            for item in batch_keys:
                observe(prefix + ' setup', ('JSON.SET', item, '$', '{"old":1}'))
                observe(prefix + ' ttl', ('PEXPIREAT', item, 4000000000000))
            observe(prefix + ' watch', ('WATCH', watched), watcher)
            observe(prefix + ' attempt', ('JSON.MSET', batch_keys[0], '$.new', '2',
                                         batch_keys[1], '$.new', 'bad', batch_keys[2], '$.new', '3'))
            observe(prefix + ' MULTI', ('MULTI',), watcher)
            observe(prefix + ' PING', ('PING',), watcher)
            observe(prefix + ' EXEC', ('EXEC',), watcher)
            for item in batch_keys:
                observe(prefix + ' retained value', ('JSON.GET', item))
                observe(prefix + ' retained expiry', ('PEXPIRETIME', item))
        for label, payload in legacy_payloads():
            observe(label + ' restore', ('RESTORE', 'json:legacy', 0, payload, 'REPLACE'))
            observe(label + ' root', ('JSON.GET', 'json:legacy'))
            observe(label + ' number', ('JSON.GET', 'json:legacy', '$.nums[*]'))
            observe(label + ' arithmetic', ('JSON.NUMINCRBY', 'json:legacy', '$.nums[3]', '0.0001'))
            observe(label + ' after arithmetic', ('JSON.GET', 'json:legacy'))
        recovery_queries = [('JSON.GET', 'json:typed'), ('JSON.GET', 'json:typed', '$[*]'),
                            ('JSON.GET', 'json:typed:renamed', '$[*]'), ('JSON.GET', key),
                            ('PEXPIRETIME', key), ('JSON.GET', 'json:legacy')]
        recovery = [[list(command), client.request(*command)] for command in recovery_queries]
    return rows, recovery


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--redis-server', required=True)
    parser.add_argument('--modules', required=True, type=Path)
    parser.add_argument('--nazo-server')
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    observations = differences = 0
    with args.output.open('w') as output:
        def record(protocol, mode, scope, expected, actual):
            nonlocal observations, differences
            assert len(expected) == len(actual), (scope, len(expected), len(actual))
            for (label, left), (other, right) in zip(expected, actual, strict=True):
                assert label == other, (label, other)
                equal = left == right
                observations += 1
                differences += not equal
                output.write(json.dumps(dict(resp=protocol, mode=mode, scope=scope, case=label,
                    expected=left, actual=right, equal=equal)) + '\n')
            output.flush()

        for protocol in (2, 3):
            with reference(args, 'distribution') as port:
                expected, expected_recovery = behavior(port, protocol)
            if not args.nazo_server:
                record(protocol, 'reference', 'behavior', expected, expected)
                continue
            for mode in (None, 'sync'):
                with tempfile.TemporaryDirectory() as folder:
                    directory = Path(folder)
                    with server(args.nazo_server, directory, mode) as port:
                        actual, recovered = behavior(port, protocol)
                    record(protocol, mode or 'memory', 'behavior', expected, actual)
                    record(protocol, mode or 'memory', 'after behavior', expected_recovery, recovered)
                    if mode:
                        with server(args.nazo_server, directory, mode) as port, closing(Connection(port, protocol)) as client:
                            actual = [[command, client.request(*command)] for command, reply in expected_recovery]
                        record(protocol, mode, 'behavior durable reopen', expected_recovery, actual)
    print(json.dumps(dict(observations=observations, differences=differences)), flush=True)
    assert differences == 0


if __name__ == '__main__':
    main()
