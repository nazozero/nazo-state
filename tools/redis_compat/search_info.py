"""FT.INFO schema, typed failures, repeated revisions and actual resource gauges.

Keep complete wire observations. Allocation sizes, posting layout, query-plan
work counters and timings describe each implementation rather than Redis's
internal representation; their types and consistency are checked separately.
"""
import argparse
from contextlib import ExitStack, closing
import io
import json
import math
from pathlib import Path
import struct
import subprocess
from tempfile import TemporaryDirectory

from compat_support import comparison
from servers import reference, settle_reference_index, server
from wire import Connection


class Harness:
    def __init__(self, executable, protocol):
        self.protocol = protocol
        self.process = subprocess.Popen([executable], stdin=subprocess.PIPE,
                                        stdout=subprocess.PIPE, text=True, bufsize=1)

    def request(self, *command):
        encoded = [x if isinstance(x, bytes) else str(x).encode() for x in command]
        self.process.stdin.write(str(self.protocol) + '\t' + '\t'.join(x.hex() for x in encoded) + '\n')
        self.process.stdin.flush()
        raw = self.process.stdout.readline().strip()
        if not raw:
            raise EOFError('native harness exited')
        reader = object.__new__(Connection)
        reader.reader = io.BytesIO(bytes.fromhex(raw))
        return reader.read()

    def close(self):
        self.process.stdin.close()
        self.process.wait(timeout=5)
        self.process.stdout.close()


def mapping(node):
    assert node[0] in ('*', '%'), node
    pairs = node[1] if node[0] == '%' else zip(node[1][::2], node[1][1::2])
    return {key[1]: value for key, value in pairs}


def scalar(node):
    return float(bytes.fromhex(node[1]).decode() if node[0] == '$' else node[1])


def error_state(node):
    value = mapping(node)
    if 'last indexing error time' in value:
        time = value['last indexing error time']
        assert time[0] == '*' and len(time[1]) == 2
        assert all(part[0] == ':' and int(part[1]) >= 0 for part in time[1])
        assert int(time[1][1][1]) < 1_000_000_000
        value['last indexing error time'] = ['*', [part[0] for part in time[1]]]
    return value


def normalize(node):
    if node[0] == '-':
        return node
    value = mapping(node)
    gauges = {key for key in value if key.endswith('_mb') or key.endswith('_avg')}
    gauges.update(('max_doc_id', 'num_terms', 'num_records', 'total_inverted_index_blocks',
                   'total_indexing_time', 'number_of_uses', 'number_of_admin_ops'))
    for key in gauges:
        number = scalar(value[key])
        assert math.isnan(number) or number >= 0, (key, value[key])
        value[key] = [value[key][0]]
    value['Index Errors'] = error_state(value['Index Errors'])
    fields = []
    for field in value['field statistics'][1]:
        field = mapping(field)
        field['Index Errors'] = error_state(field['Index Errors'])
        for key in ('memory', 'marked_deleted', 'direct_hnsw_insertions', 'flat_buffer_size'):
            if key in field:
                assert field[key][0] == ':' and int(field[key][1]) >= 0
                field[key] = [':']
        fields.append(field)
    value['field statistics'] = fields
    value['gc_stats'] = {key: [item[0]] for key, item in mapping(value['gc_stats']).items()}
    # Redis reports a process-wide asynchronous cleanup queue. The native
    # index reclaims deleted entries synchronously; neither queue state nor
    # collector scheduling is a cross-implementation equality contract.
    assert value['cleaning'][0] == ':' and int(value['cleaning'][1]) in (0, 1)
    value['cleaning'] = [':']
    value['cursor_stats'] = mapping(value['cursor_stats'])
    value['dialect_stats'] = mapping(value['dialect_stats'])
    return value


def cases():
    vector = ['VECTOR', 'FLAT', 6, 'TYPE', 'FLOAT32', 'DIM', 2, 'DISTANCE_METRIC', 'L2']
    examples = {
        'TEXT': ['', 'words', 3, True, {}, [], [None], [True], ['x', 3]],
        'TAG': ['', 'red,blue', 3, True, {}, [], [None], [True], ['x', 3]],
        'NUMERIC': ['bad', 'nan', 3, True, {}, [], [None], [True], [2, 'x'], [2, 5]],
        'GEO': ['bad', '1, 2', '1,2 ', ' 1,2', '1 , 2', '0,91', '181,0', 'NaN,0',
                'Infinity,0', '1,abc', 3, True, {}, [], [None], [True], ['1,2', '3,4']],
        'VECTOR': [None, 3, True, {}, [], [1], [1, 'x'], [1, 2]],
    }
    valid = dict(TEXT='words', TAG='red', NUMERIC=7, GEO='1,2', VECTOR=[1, 2])
    for source in ['HASH', 'JSON']:
        for kind, values in examples.items():
            if source == 'HASH':
                values = [x for x in values if isinstance(x, str)]
                if kind == 'VECTOR':
                    values = [b'abcd', struct.pack('<2f', math.nan, 1), struct.pack('<2f', 0, 1)]
            for sortable in ([False, True] if source == 'JSON' and kind != 'VECTOR' else [False]):
                for raw in values:
                    path = '$.v' if source == 'JSON' else 'v'
                    yield ['FLUSHALL']
                    yield ['FT.CREATE', 'i', 'ON', source, 'PREFIX', 1, 'd:', 'SCHEMA',
                           path, 'AS', 'v', *(vector if kind == 'VECTOR' else [kind]),
                           *(['SORTABLE'] if sortable else [])]
                    command = ['JSON.SET', 'd:1', '$', json.dumps(dict(v=raw))] if source == 'JSON' else ['HSET', 'd:1', 'v', raw]
                    yield command
                    yield ['FT.INFO', 'i']
                    yield ['HSET', 'outside', 'unrelated', 'value']
                    yield ['FT.INFO', 'i', '_WITH_INDEX_ERROR_TIME']
                    yield ['FT.INFO', 'i', '_with_index_error_time']
                    replacement = valid[kind]
                    if source == 'JSON':
                        yield ['JSON.SET', 'd:1', '$', json.dumps(dict(v=replacement))]
                    else:
                        yield ['HSET', 'd:1', 'v', struct.pack('<2f', *replacement) if kind == 'VECTOR' else replacement]
                    yield ['FT.INFO', 'i', 'ignored', 'extra']
                    yield ['DEL', 'd:1']
                    yield ['FT.INFO', 'i']
    yield ['FLUSHALL']
    yield ['FT.CREATE', 'i', 'STOPWORDS', 3, 'And', 'THE', 'red', 'SCHEMA', 'v', 'TEXT']
    yield ['HSET', 'd:1', 'v', 'green blue']
    for dialect in range(1, 5):
        yield ['FT.SEARCH', 'i', 'green', 'DIALECT', dialect]
        yield ['FT.INFO', 'i']


def main(cases_factory=cases):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--redis-server', required=True)
    parser.add_argument('--modules', required=True, type=Path)
    group = parser.add_mutually_exclusive_group()
    group.add_argument('--candidate')
    group.add_argument('--harness')
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    total = differences = 0
    with args.output.open('w') as output:
        for protocol in [2, 3]:
            for mode in ([None, 'sync'] if args.candidate else [None]):
                with TemporaryDirectory() as directory, ExitStack() as stack:
                    oracle = stack.enter_context(closing(Connection(stack.enter_context(reference(args, 'distribution')), protocol)))
                    if args.harness:
                        candidate = stack.enter_context(closing(Harness(args.harness, protocol)))
                    elif args.candidate:
                        candidate = stack.enter_context(closing(Connection(stack.enter_context(server(args.candidate, Path(directory), mode)), protocol)))
                    else:
                        candidate = None
                    for command in cases_factory():
                        expected = oracle.request(*command)
                        settle_reference_index(oracle, command, expected)
                        actual = candidate.request(*command) if candidate else None
                        equal = None
                        if candidate is not None:
                            try:
                                equal = normalize(expected) == normalize(actual) if command[0] == 'FT.INFO' else actual == expected
                            except (AssertionError, KeyError, TypeError, ValueError):
                                equal = False
                        total += 1
                        differences += equal is False
                        encoded = [x.hex() if isinstance(x, bytes) else x for x in command]
                        output.write(json.dumps(dict(protocol=protocol, mode=mode or 'memory', request=encoded,
                                                     reference=expected, candidate=actual, **comparison(equal))) + '\n')
                        output.flush()
    print(json.dumps(dict(observations=total, checks=total if args.candidate or args.harness else 0, differences=differences)), flush=True)
    if differences:
        raise SystemExit(1)


if __name__ == '__main__':
    main()
