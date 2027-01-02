"""Search vector non-finite coordinates and JSON precision overflow on real RESP."""
from contextlib import closing
from copy import deepcopy
import json
from pathlib import Path
import struct
from tempfile import TemporaryDirectory

from compat_support import comparison, module_parser, paired_replies, run_differences
from persistence import plain, redis_server
from servers import settle_reference_index, server
from wire import Connection


def blob(precision, values):
    if precision == 'BFLOAT16':
        return b''.join(struct.pack('<H', struct.unpack('<I', struct.pack('<f', x))[0] >> 16)
                        for x in values)
    return struct.pack('<2' + dict(FLOAT32='f', FLOAT64='d', FLOAT16='e')[precision], *values)


def fields(frame):
    value = plain(frame)
    return dict(zip(value[::2], value[1::2])) if isinstance(value, list) else value


def semantic(command, reply):
    if command[0] == 'FT.SEARCH' and reply[0] in ('*', '%'):
        # IEEE NaN has no ordered numerical sign. Scalar/SIMD kernels in the
        # same reference change that sign by dimension and coordinate position.
        # Compare only distance field d this way; retain raw replies, candidate
        # identities, result order, counts, labels and every RESP type.
        reply = deepcopy(reply)
        def distance_fields(fields):
            if fields[0] == '%':
                pairs = fields[1]
            elif fields[0] == '*':
                pairs = zip(fields[1][::2], fields[1][1::2])
            else:
                return
            for key, value in pairs:
                if key == ['$', '64'] and value[0] == '$' and value[1] in ('6e616e', '2d6e616e'):
                    value[1] = '6e616e'
        if reply[0] == '*':
            for fields in reply[1][2::2]:
                distance_fields(fields)
        else:
            for key, value in reply[1]:
                if key == ['+', 'results']:
                    for result in value[1]:
                        for field, attributes in result[1]:
                            if field == ['+', 'extra_attributes']:
                                distance_fields(attributes)
        return reply
    if command[0] != 'FT.INFO' or reply[0] not in ('*', '%'):
        return reply
    info = fields(reply)
    errors = info.get('Index Errors', {})
    if isinstance(errors, list): errors = dict(zip(errors[::2], errors[1::2]))
    return {key: info.get(key) for key in ('num_docs', 'hash_indexing_failures')} | {'Index Errors': errors}


def run(args, output):
    observations = differences = unstable = 0
    def scenario(kind, directory, version):
        rows = []
        instance = redis_server(args, directory) if kind == 'redis' else server(args.nazo_server, directory)
        with instance as port, closing(Connection(port, version)) as c:
            def record(label, *command):
                response = c.request(*command)
                settle_reference_index(c, command, response)
                rows.append((label, command, response))
                return response
            for precision in ('FLOAT32', 'FLOAT64', 'FLOAT16', 'BFLOAT16'):
                for metric in ('L2', 'COSINE', 'IP'):
                    for case, vector in [('nan', [float('nan'), 1.]), ('inf', [float('inf'), 1.]),
                                         ('negative-inf', [float('-inf'), 1.]), ('finite', [1., 2.]), ('zero', [0., 0.])]:
                        name = f'{precision}-{metric}-{case}'
                        record(name, 'FT.CREATE', name, 'PREFIX', 1, name+':', 'SCHEMA',
                               'v', 'VECTOR', args.algorithm, 6, 'TYPE', precision, 'DIM', 2, 'DISTANCE_METRIC', metric)
                        record(name, 'HSET', name+':one', 'v', blob(precision, vector), 'label', case)
                        record(name, 'FT.INFO', name)
                        record(name, 'FT.SEARCH', name, '*', 'RETURN', 1, 'label', 'DIALECT', 2)
                        for query_kind, query in [('finite', [1., 0.]), ('nan', [float('nan'), 1.]), ('inf', [float('inf'), 1.]), ('zero', [0., 0.])]:
                            for repeat in range(3):
                                record(name+'/'+query_kind, 'FT.SEARCH', name, '*=>[KNN 2 @v $q AS d]',
                                       'PARAMS', 2, 'q', blob(precision, query), 'RETURN', 2, 'label', 'd', 'DIALECT', 2)
                    # Finite JSON numbers can become infinities in a smaller
                    # storage precision. Preserve indexing and query behavior.
                    for number in ('1e39', '-1e39', '70000', '1e300'):
                        name = f'json-{precision}-{metric}-{number}'
                        record(name, 'FT.CREATE', name, 'ON', 'JSON', 'PREFIX', 1, name+':', 'SCHEMA',
                               '$.v', 'AS', 'v', 'VECTOR', args.algorithm, 6, 'TYPE', precision, 'DIM', 2, 'DISTANCE_METRIC', metric)
                        record(name, 'JSON.SET', name+':one', '$', '{"v":['+number+',1],"label":"overflow"}')
                        record(name, 'FT.INFO', name)
                        record(name, 'FT.SEARCH', name, '*', 'NOCONTENT', 'DIALECT', 2)
                        record(name, 'FT.SEARCH', name, '*=>[KNN 2 @v $q AS d]', 'PARAMS', 2,
                               'q', blob(precision, [1., 0.]), 'RETURN', 1, 'd', 'DIALECT', 2)
        return rows

    for version in (2, 3):
        with TemporaryDirectory() as temporary:
            root = Path(temporary)
            expected = scenario('redis', root, version)
            if args.nazo_server:
                directory = root/'nazo'; directory.mkdir()
                actual = scenario('nazo', directory, version)
            else:
                actual = None
            previous = {}
            for label, command, e, a in paired_replies(expected, actual):
                observations += 1
                equal = semantic(command, e) == semantic(command, a) if actual is not None else None
                differences += equal is False
                key = (label, command)
                stable = key not in previous or previous[key] == e
                unstable += not stable
                previous[key] = e
                output.write(json.dumps(dict(case=f'RESP{version}/{label}',
                                             request=[word.hex() if isinstance(word, bytes) else word for word in command],
                                             expected=e, actual=a, **comparison(equal),
                                             raw_equal=e == a if actual is not None else None,
                                             reference_stable=stable)) + '\n')
            output.flush()
    return dict(observations=observations, checks=observations if args.nazo_server else 0,
                differences=differences, unstable_reference=unstable)


if __name__ == '__main__':
    parser = module_parser(__doc__)
    parser.add_argument('--algorithm', choices=('FLAT', 'HNSW'), default='FLAT')
    run_differences(parser, run)
