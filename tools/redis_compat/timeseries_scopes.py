"""Standalone time-series multi-key reads observe transaction and Lua writes."""
import argparse
from contextlib import closing
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from persistence import redis_server
from streams import server
from wire import Connection


def scenario(port, version):
    with closing(Connection(port, version)) as c:
        commands = [
            ('TS.CREATE', 'source', 'LABELS', 'site', 'old'),
            ('TS.CREATE', 'other', 'LABELS', 'site', 'other'),
            ('MULTI',), ('TS.ADD', 'source', 1, 2), ('TS.ADD', 'other', 4, 5),
            ('TS.ALTER', 'source', 'LABELS', 'site', 'new'),
            ('TS.QUERYINDEX', 'site=new'), ('TS.MGET', 'WITHLABELS', 'FILTER', 'site=(new,other)'),
            ('TS.MRANGE', '-', '+', 'FILTER', 'site=(new,other)'),
            ('TS.MREVRANGE', '-', '+', 'FILTER', 'site=(new,other)'),
            ('TS.QUERYLABELS', 'VALUES', 'site'), ('DEL', 'other'),
            ('TS.QUERYINDEX', 'site=other'), ('EXEC',),
            ('EVAL', "redis.call('TS.ADD',KEYS[1],7,8);redis.call('TS.ALTER',KEYS[1],'LABELS','site','script');return redis.call('TS.MGET','WITHLABELS','FILTER','site=script')", 1, 'source'),
            ('TS.MRANGE', '-', '+', 'FILTER', 'site=script'),
            ('ACL', 'SETUSER', 'reader', 'on', 'nopass', '-@all', '+multi', '+exec', '+ts.mget', '+ts.queryindex', '+ts.querylabels', '%R~allowed'),
            ('AUTH', 'reader', 'ignored'), ('MULTI',), ('TS.QUERYINDEX', 'site=script'),
            ('TS.MGET', 'FILTER', 'site=script'), ('TS.QUERYLABELS', 'LABELS'), ('EXEC',),
        ]
        return [(command, c.request(*command)) for command in commands]


def run(args, output):
    checks = differences = 0
    for version in (2, 3):
        with TemporaryDirectory() as temporary:
            root = Path(temporary)
            reference = root/'redis'; reference.mkdir()
            with redis_server(args, reference) as port: expected = scenario(port, version)
            for mode in (None, 'sync', 'sync-group'):
                directory = root/(mode or 'memory'); directory.mkdir()
                with server(args.nazo_server, directory, mode) as port: actual = scenario(port, version)
                for (command, e), (acmd, a) in zip(expected, actual, strict=True):
                    assert command == acmd
                    checks += 1; differences += e != a
                    output.write(json.dumps(dict(protocol=version, mode=mode, command=command, expected=e, actual=a, equal=e == a))+'\n')
            output.flush()
    return dict(checks=checks, differences=differences)


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('--redis-server', required=True, type=Path)
    parser.add_argument('--modules', required=True, type=Path)
    parser.add_argument('--nazo-server', required=True, type=Path)
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    with args.output.open('w') as output: result = run(args, output)
    print(json.dumps(result, sort_keys=True))
    if result['differences']: raise SystemExit(1)
