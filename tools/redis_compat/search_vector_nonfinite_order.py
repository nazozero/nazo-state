"""Mixed finite/non-finite vector candidates: membership, order, K and radius.

NaN score signs are mathematical representation differences; preserve raw
replies and compare only returned distance values with an explicit is_nan
contract. Never sort result arrays or discard missing/excess candidates.
"""
import argparse
from contextlib import closing
from copy import deepcopy
import json
import math
from pathlib import Path
from tempfile import TemporaryDirectory

from persistence import plain, redis_server
from search_vector_special import blob
from matrix import settle_reference_index
from streams import server
from wire import Connection


def semantic(reply):
    value = deepcopy(plain(reply))
    if reply[0] == '*' and isinstance(value, list):
        for at in range(2, len(value), 2):
            fields = value[at]
            if not isinstance(fields, list):
                continue
            for index in range(0, len(fields)-1, 2):
                if fields[index] == 'd':
                    try:
                        if math.isnan(float(fields[index+1])):
                            fields[index+1] = {'distance': 'NaN'}
                    except (ValueError, TypeError):
                        pass
    return value


def run(args, output):
    checks = differences = unstable = 0
    def scenario(kind, directory):
        directory.mkdir()
        instance = redis_server(args, directory) if kind == 'redis' else server(args.nazo_server, directory)
        rows = []
        with instance as port, closing(Connection(port)) as c:
            for precision in ('FLOAT32', 'FLOAT64', 'FLOAT16', 'BFLOAT16'):
              for metric in ('L2', 'COSINE', 'IP'):
                for reverse in (False, True):
                    index = f'{precision}-{metric}-{reverse}'
                    assert c.request('FT.CREATE', index, 'PREFIX', 1, index+':', 'SCHEMA', 'v', 'VECTOR',
                                     args.algorithm, 6, 'TYPE', precision, 'DIM', 2, 'DISTANCE_METRIC', metric) == ['+', 'OK']
                    docs = [('nan', [float('nan'), 1.]), ('negative-nan', [-float('nan'), 1.]),
                            ('inf', [float('inf'), 1.]), ('negative-inf', [-float('inf'), 1.]),
                            ('finite', [1., 2.]), ('near', [1., 0.]), ('opposite', [-1., 0.]), ('zero', [0., 0.])]
                    if reverse:docs.reverse()
                    for label, vector in docs:
                        command = ('HSET', index+':'+label, 'v', blob(precision, vector), 'label', label)
                        response = c.request(*command);settle_reference_index(c, command, response)
                    for query_label, query in [('finite', [1., 0.]), ('nan', [float('nan'), 1.]), ('inf', [float('inf'), 1.]), ('zero', [0., 0.])]:
                      for count in (1, 3, 8):
                        for sort in ((), ('SORTBY', 'd', 'ASC')):
                          command = ('FT.SEARCH', index, f'*=>[KNN {count} @v $q AS d]', 'PARAMS', 2, 'q', blob(precision, query),
                                     'RETURN', 2, 'label', 'd', *sort, 'DIALECT', 2)
                          for repeat in range(2):
                            rows.append((index+'/'+query_label, command, c.request(*command)))
                    for radius in (0, 2, 1000000):
                        command = ('FT.SEARCH', index, f'@v:[VECTOR_RANGE {radius} $q]=>{{$YIELD_DISTANCE_AS:d}}',
                                   'PARAMS', 2, 'q', blob(precision, [1.,0.]), 'RETURN', 2, 'label', 'd', 'SORTBY', 'd', 'ASC', 'DIALECT', 2)
                        rows.append((index+'/range', command, c.request(*command)))
        return rows
    with TemporaryDirectory() as temporary:
        root = Path(temporary)
        expected = scenario('redis', root/'redis')
        actual = scenario('nazo', root/'nazo') if args.nazo_server else expected
        previous = {}
        for (label, command, e), (alabel, acmd, a) in zip(expected, actual, strict=True):
            assert (label,command)==(alabel,acmd)
            checks += 1
            equal = semantic(e)==semantic(a)
            differences += not equal
            stable = command not in previous or previous[command]==e
            unstable += not stable
            previous[command]=e
            output.write(json.dumps(dict(case=label, command=[v.hex() if isinstance(v,bytes) else v for v in command],
                                         expected=e, actual=a, equal=equal, raw_equal=e==a, reference_stable=stable))+'\n')
        output.flush()
    return dict(checks=checks,differences=differences,unstable_reference=unstable)


if __name__ == '__main__':
    parser=argparse.ArgumentParser()
    parser.add_argument('--redis-server', type=Path, required=True)
    parser.add_argument('--modules', type=Path, required=True)
    parser.add_argument('--nazo-server', type=Path)
    parser.add_argument('--algorithm', choices=('FLAT','HNSW'), default='FLAT')
    parser.add_argument('--output', type=Path, required=True)
    args=parser.parse_args()
    with args.output.open('w') as output:result=run(args,output)
    print(json.dumps(result,sort_keys=True))
    if result['differences']:raise SystemExit(1)
