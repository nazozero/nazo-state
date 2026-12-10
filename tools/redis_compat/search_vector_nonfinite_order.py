"""Record vector results against two independently built Redis indexes.

Only the sign of a returned NaN distance is normalized. Hit identities, order,
counts and RESP types remain observable. Reference-only collection is not a
candidate compatibility check. --scope finite runs small, tie-free FLAT controls
without the mixed non-finite corpus selected by --algorithm.
"""
import argparse
from collections import defaultdict
from contextlib import closing
from copy import deepcopy
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from persistence import redis_server
from search_vector_special import blob
from matrix import settle_reference_index
from streams import server
from wire import Connection


def semantic(reply):
    """Preserve the wire tree; normalize only bulk NaN distance field d."""
    value = deepcopy(reply)

    def distances(fields):
        if fields[0] == '*' and isinstance(fields[1], list):
            pairs = zip(fields[1][::2], fields[1][1::2])
        elif fields[0] == '%' and isinstance(fields[1], list):
            pairs = fields[1]
        else:
            return
        for key, distance in pairs:
            if key == ['$', '64'] and distance == ['$', '2d6e616e']:
                distance[1] = '6e616e'

    if value[0] == '*' and isinstance(value[1], list):
        for fields in value[1][2::2]:
            distances(fields)
    elif value[0] == '%' and isinstance(value[1], list):
        for key, results in value[1]:
            if key != ['+', 'results'] or results[0] != '*' or not isinstance(results[1], list):
                continue
            for result in results[1]:
                if result[0] != '%' or not isinstance(result[1], list):
                    continue
                for field, attributes in result[1]:
                    if field == ['+', 'extra_attributes']:
                        distances(attributes)
    return value


def identity(row):
    return row['dataset'], row['algorithm'], row['protocol'], row['case'], json.dumps(row['command'])


def repetitions(rows):
    grouped = defaultdict(list)
    for row in rows:
        grouped[identity(row)].append(row['reply'])
    return {key: dict(samples=len(replies),
                      equal=all(semantic(reply) == semantic(replies[0]) for reply in replies[1:]) if len(replies) > 1 else None,
                      raw_equal=all(reply == replies[0] for reply in replies[1:]) if len(replies) > 1 else None)
            for key, replies in grouped.items()}


def compare(reference_1, reference_2, candidate=None):
    """Classify aligned observations, including drift on either reference."""
    repeated = [repetitions(reference_1), repetitions(reference_2)]
    candidates = candidate if candidate is not None else [None] * len(reference_1)
    rows = []
    for left, right, actual in zip(reference_1, reference_2, candidates, strict=True):
        key = identity(left)
        if identity(right) != key or actual is not None and identity(actual) != key:
            raise ValueError('reference/candidate request sequences do not align')
        first, second = left['reply'], right['reply']
        local = [values[key] for values in repeated]
        cross_equal = semantic(first) == semantic(second)
        stable = cross_equal and all(item['equal'] is not False for item in local)
        reply = actual['reply'] if actual is not None else None
        comparisons = [semantic(reply) == semantic(expected) for expected in (first, second)] if actual is not None else None
        equal = comparisons[0] if actual is not None and stable else None
        classification = ('reference-only' if actual is None else
                          'reference-unstable' if not stable else
                          'matched' if equal else 'stable-difference')
        rows.append({name: left[name] for name in ('dataset', 'algorithm', 'protocol', 'case', 'command')} | dict(
            reference_1=first, reference_2=second, candidate=reply,
            reference_in_process=local, reference_cross_process_equal=cross_equal,
            reference_raw_cross_process_equal=first == second, reference_stable=stable,
            candidate_equal_to_reference=comparisons,
            candidate_raw_equal_to_reference=[reply == expected for expected in (first, second)] if actual is not None else None,
            equal=equal, classification=classification))
    return rows


def summarize(rows, has_candidate):
    def counts(selected):
        return dict(observations=len(selected),
                    candidate_checks=sum(row['equal'] is not None for row in selected),
                    matched=sum(row['equal'] is True for row in selected),
                    stable_differences=sum(row['equal'] is False for row in selected),
                    reference_only=sum(row['classification'] == 'reference-only' for row in selected),
                    reference_unstable=sum(not row['reference_stable'] for row in selected),
                    cross_process_drift=sum(not row['reference_cross_process_equal'] for row in selected),
                    raw_cross_process_drift=sum(not row['reference_raw_cross_process_equal'] for row in selected),
                    in_process_drift=[sum(row['reference_in_process'][index]['equal'] is False for row in selected) for index in (0, 1)],
                    in_process_unrepeated=[sum(row['reference_in_process'][index]['equal'] is None for row in selected) for index in (0, 1)])
    return dict(mode='comparison' if has_candidate else 'reference-only', **counts(rows),
                datasets={name: counts([row for row in rows if row['dataset'] == name])
                          for name in sorted({row['dataset'] for row in rows})})


def observe(rows, client, dataset, algorithm, protocol, label, command, repeats=1):
    for _ in range(repeats):
        rows.append(dict(dataset=dataset, algorithm=algorithm, protocol=protocol, case=label,
                         command=[word.hex() if isinstance(word, bytes) else word for word in command],
                         reply=client.request(*command)))


def create_index(client, index, algorithm, precision, metric):
    # FT.CREATE acknowledges before the initial scan completes. Synchronize
    # setup only, never retry a measured vector query or mask reference drift.
    command = ('FT.CREATE', index, 'PREFIX', 1, index+':', 'SCHEMA', 'v', 'VECTOR',
               algorithm, 6, 'TYPE', precision, 'DIM', 2, 'DISTANCE_METRIC', metric)
    response = client.request(*command)
    assert response == ['+', 'OK'], response
    settle_reference_index(client, command, response)


def mixed(client, algorithm, rows):
    for precision in ('FLOAT32', 'FLOAT64', 'FLOAT16', 'BFLOAT16'):
      for metric in ('L2', 'COSINE', 'IP'):
        for reverse in (False, True):
            index = f'{precision}-{metric}-{reverse}'
            create_index(client, index, algorithm, precision, metric)
            docs = [('nan', [float('nan'), 1.]), ('negative-nan', [-float('nan'), 1.]),
                    ('inf', [float('inf'), 1.]), ('negative-inf', [-float('inf'), 1.]),
                    ('finite', [1., 2.]), ('near', [1., 0.]), ('opposite', [-1., 0.]), ('zero', [0., 0.])]
            if reverse:
                docs.reverse()
            for label, vector in docs:
                command = ('HSET', index+':'+label, 'v', blob(precision, vector), 'label', label)
                response = client.request(*command)
                assert response == [':', '2'], response
            for query_label, query in [('finite', [1., 0.]), ('nan', [float('nan'), 1.]), ('inf', [float('inf'), 1.]), ('zero', [0., 0.])]:
              for count in (1, 3, 8):
                for sort in ((), ('SORTBY', 'd', 'ASC')):
                    command = ('FT.SEARCH', index, f'*=>[KNN {count} @v $q AS d]', 'PARAMS', 2, 'q', blob(precision, query),
                               'RETURN', 2, 'label', 'd', *sort, 'DIALECT', 2)
                    observe(rows, client, 'mixed-nonfinite', algorithm, 2, index+'/'+query_label, command, 2)
            for radius in (0, 2, 1000000):
                command = ('FT.SEARCH', index, f'@v:[VECTOR_RANGE {radius} $q]=>{{$YIELD_DISTANCE_AS:d}}',
                           'PARAMS', 2, 'q', blob(precision, [1., 0.]), 'RETURN', 2, 'label', 'd', 'SORTBY', 'd', 'ASC', 'DIALECT', 2)
                observe(rows, client, 'mixed-nonfinite', algorithm, 2, index+'/range', command)


def finite_controls(client, protocol, rows):
    # Exact integer coordinates give distinct squared-L2 distances 16, 1, 9, 4
    # in every storage precision. Insertion order differs from distance order.
    for precision in ('FLOAT32', 'FLOAT64', 'FLOAT16', 'BFLOAT16'):
        index = f'finite-control-{protocol}-{precision}'
        create_index(client, index, 'FLAT', precision, 'L2')
        for label, x in [('far', 4.), ('near', 1.), ('middle', 3.), ('second', 2.)]:
            command = ('HSET', index+':'+label, 'v', blob(precision, [x, 0.]), 'label', label)
            response = client.request(*command)
            assert response == [':', '2'], response
        for label, expression in [('nearest', '*=>[KNN 1 @v $q AS d]'),
                                  ('top-three', '*=>[KNN 3 @v $q AS d]'),
                                  ('inclusive-boundary', '@v:[VECTOR_RANGE 4 $q]=>{$YIELD_DISTANCE_AS:d}'),
                                  ('empty-radius', '@v:[VECTOR_RANGE 0 $q]=>{$YIELD_DISTANCE_AS:d}')]:
            command = ('FT.SEARCH', index, expression, 'PARAMS', 2, 'q', blob(precision, [0., 0.]),
                       'RETURN', 2, 'label', 'd', 'SORTBY', 'd', 'ASC', 'DIALECT', 2)
            observe(rows, client, 'finite-flat-control', 'FLAT', protocol, index+'/'+label, command, 2)


def run(args, output):
    def scenario(kind, directory):
        directory.mkdir()
        instance = redis_server(args, directory) if kind == 'redis' else server(args.nazo_server, directory)
        rows = []
        with instance as port:
            if args.scope in ('all', 'mixed'):
                with closing(Connection(port)) as client:
                    mixed(client, args.algorithm, rows)
            if args.scope in ('all', 'finite'):
                for protocol in (2, 3):
                    with closing(Connection(port, protocol)) as client:
                        finite_controls(client, protocol, rows)
        return rows

    with TemporaryDirectory() as temporary:
        root = Path(temporary)
        first = scenario('redis', root/'reference-1')
        second = scenario('redis', root/'reference-2')
        candidate = scenario('nazo', root/'candidate') if args.nazo_server else None
        rows = compare(first, second, candidate)
        for row in rows:
            output.write(json.dumps(row) + '\n')
        output.flush()
    return summarize(rows, candidate is not None)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--redis-server', type=Path, required=True)
    parser.add_argument('--modules', type=Path, required=True)
    parser.add_argument('--nazo-server', type=Path)
    parser.add_argument('--algorithm', choices=('FLAT', 'HNSW'), default='FLAT')
    parser.add_argument('--scope', choices=('all', 'mixed', 'finite'), default='all')
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    with args.output.open('w') as output:
        result = run(args, output)
    print(json.dumps(result, sort_keys=True))
    if result['stable_differences']:
        raise SystemExit(1)
    if result['mode'] == 'comparison' and result['reference_unstable']:
        raise SystemExit(2)
