"""Observe requested replication snapshots, filters, checksums and connection closure."""
import argparse
from contextlib import closing
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from client_replies import frame
from matrix import settle_reference_index
from persistence import redis_server, plain
from replication_offsets import eventually, info
from streams import server
from wire import Connection


def run(args, output):
    observations = differences = 0
    def check(label, expected, actual):
        nonlocal observations, differences
        observations += 1
        equal = expected == actual
        differences += not equal
        output.write(json.dumps(dict(case=label, expected=expected, actual=actual, equal=equal))+'\n')
        output.flush()
    def instance(kind, directory):
        directory.mkdir(exist_ok=True)
        return redis_server(args, directory) if kind == 'redis' else server(args.nazo_server, directory)
    def scenario(kind, root, version):
        rows = []
        def add(label, actual): rows.append((label, actual))
        with instance(kind, root/'source') as port, closing(Connection(port, version)) as c:
            for command in [('SET', 'plain', 'value'), ('SELECT', 2), ('SET', 'other-db', 'data'), ('SELECT', 0),
                            ('FUNCTION', 'LOAD', '#!lua name=snapshot\nredis.register_function("answer",function() return 42 end)'),
                            ('FT.CREATE', 'index', 'PREFIX', 1, 'doc:', 'SCHEMA', 't', 'TEXT'),
                            ('HSET', 'doc:one', 't', 'searchable')]:
                reply = c.request(*command)
                assert reply[0] != '-', (command, reply)
                settle_reference_index(c, command, reply)
            cases = [('all', None, False), ('functions', 'functions', False), ('empty', '', False),
                     ('no-checksum', None, True), ('function-no-checksum', 'functions', True)]
            for name, include, checksum in cases:
                with closing(Connection(port)) as replica:
                    replica.sock.settimeout(8)
                    add(name+'/RDB-only request', replica.request('REPLCONF', 'rdb-only', 1))
                    if include is not None:
                        add(name+'/filter accepted', replica.request('REPLCONF', 'rdb-filter-only', include))
                        add(name+'/filter requires EOF capability', replica.request('PSYNC', '?', -1))
                    add(name+'/EOF capability', replica.request('REPLCONF', 'capa', 'eof'))
                    if checksum:
                        add(name+'/checksum request', replica.request('REPLCONF', 'rdb-no-checksum', 1))
                    replica.sock.sendall(frame(('PSYNC', '?', -1)))
                    line = replica.reader.readline()
                    while line in (b'\n', b'\r\n'): line = replica.reader.readline()
                    assert line.startswith(b'+FULLRESYNC '), line
                    header = replica.reader.readline()
                    while header in (b'\n', b'\r\n'): header = replica.reader.readline()
                    assert header.startswith(b'$'), header
                    if header.startswith(b'$EOF:'):
                        marker = header[5:-2]
                        assert len(marker) == 40, header
                        data = bytearray()
                        while not data.endswith(marker):
                            part = replica.reader.read1(65536)
                            assert part, 'snapshot ended before its marker'
                            data.extend(part)
                        raw = bytes(data[:-40])
                    else:
                        size = int(header[1:])
                        raw = replica.reader.read(size)
                        assert len(raw) == size
                    add(name+'/valid RDB envelope', raw.startswith(b'REDIS') and len(raw) >= 18)
                    add(name+'/requested checksum', raw[-8:] == bytes(8) if checksum else raw[-8:] != bytes(8))
                    add(name+'/RDB-only closes connection', replica.reader.read(1) == b'')
                assert eventually(lambda: info(c).get('connected_slaves') == '0'), info(c)
                for target in (['redis'] if args.nazo_server is None else ['redis', 'nazo']):
                    destination = root/f'{name}-{target}'; destination.mkdir()
                    (destination/'dump.rdb').write_bytes(raw)
                    with instance(target, destination) as restored, closing(Connection(restored, version)) as reader:
                        for command in [('DBSIZE',), ('GET', 'plain'), ('FCALL', 'answer', 0), ('FT._LIST',),
                                        ('SELECT', 2), ('GET', 'other-db')]:
                            add(name+'/'+target+'/'+str(command), reader.request(*command))
        return rows
    for version in (2, 3):
        with TemporaryDirectory() as temporary:
            root = Path(temporary)
            reference = root/'reference'; reference.mkdir()
            expected = scenario('redis', reference, version)
            if args.nazo_server:
                candidate = root/'candidate'; candidate.mkdir()
                actual = scenario('nazo', candidate, version)
                for e, a in zip(expected, actual, strict=True):
                    check(f'RESP{version}/{e[0]}', e, a)
            else:
                for row in expected: check(f'RESP{version}/{row[0]}', row, row)
    return dict(observations=observations, differences=differences)


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('--redis-server', required=True, type=Path)
    parser.add_argument('--modules', required=True, type=Path)
    parser.add_argument('--nazo-server', type=Path)
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    with args.output.open('w') as output:
        result = run(args, output)
    print(json.dumps(result, sort_keys=True))
    if result['differences']:
        raise SystemExit(1)
