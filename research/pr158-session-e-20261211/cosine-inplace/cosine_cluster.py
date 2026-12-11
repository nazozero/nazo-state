#!/usr/bin/env python3
"""Finite exact cosine correctness on three owned memory-mode primaries."""
import argparse
from contextlib import ExitStack
import importlib.util
import json
from pathlib import Path
import struct
import sys
import traceback

import cosine_plans as model

sys.dont_write_bytecode = True


def eligible(documents, spec):
    matches = []
    for doc in documents:
        if not (spec['filter'] == 'all' or spec['filter'] == 'keep' and doc['group'] == 'keep'):
            continue
        value = model.distance(doc['points'], spec['query'])
        if spec['radius'] is None or value <= spec['radius']:
            matches.append((doc, value))
    return matches


def expected_flat(model, spec):
    matches, local = eligible(model, spec), []
    for node in range(3):
        rows = sorted((pair for pair in matches if pair[0]["node"] == node),
                      key=lambda pair: (pair[1], pair[0]["sequence"], pair[0]["key"].encode()))
        local.append(rows if spec["k"] is None else rows[:spec["k"]])
    merged = sorted((pair for rows in local for pair in rows),
                    key=lambda pair: (pair[1], pair[0]["key"].encode()))
    if spec["k"] is not None:
        merged = merged[:spec["k"]]
    offset, limit = spec["page"]
    response = {"total": len(merged), "hits": [
        {"key": doc["key"], "distance": distance} for doc, distance in merged[offset:offset + limit]]}
    return {"response": response, "local_candidates": [
        [{"key": doc["key"], "distance": distance, "sequence": doc["sequence"]}
         for doc, distance in rows] for rows in local]}


def fixture(source, index, tags):
    return [{'node': node, 'sequence': local + 1, 'identity': 90 - (node * 3 + local) * 10,
             'key': f'{index}:doc-{90 - (node * 3 + local) * 10:02}:{{{tags[node]}}}',
             'group': 'drop' if local == 1 else 'keep', 'rank': node * 3 + local,
             'points': ([None] if source == 'json' else []) + [
                 model.point(local, row, 16) for row in range(3 if source == 'json' else 1)]}
            for node in range(3) for local in range(3)]


def cases(documents):
    q = model.signs(0, 16)
    result = []
    for name, k, radius, query, condition, page in (
        ('local-prefix-tie-k1', 1, None, q, 'all', (0, 32)),
        ('global-tie-k3', 3, None, q, 'all', (0, 32)),
        ('large-k', 32, None, q, 'all', (0, 32)),
        ('filtered-keep', 3, None, q, 'keep', (0, 32)),
        ('empty-filter', 3, None, q, 'missing', (0, 32)),
        ('pagination', 7, None, q, 'all', (2, 3)),
        ('alternate-query', 4, None, model.signs(100_001, 16), 'all', (0, 32)),
        ('inclusive-range', None, model.distance(documents[2]['points'], q), q, 'all', (0, 32)),
    ):
        result.append({'name': name, 'k': k, 'radius': radius, 'query': query,
                       'filter': condition, 'page': page})
    return result


def command(index, spec):
    parameters = ['q', struct.pack('<' + 'f' * len(spec['query']), *spec['query'])]
    if spec['k'] is None:
        expression = '@v:[VECTOR_RANGE $radius $q]=>{$YIELD_DISTANCE_AS:distance}'
        parameters += ['radius', repr(spec['radius'])]
    else:
        condition = {'all': '*', 'keep': '@group:{keep}', 'missing': '@group:{missing}'}[spec['filter']]
        expression = f'({condition})=>[KNN {spec["k"]} @v $q AS distance]'
    return ['FT.SEARCH', index, expression, 'SORTBY', 'distance', 'ASC', 'RETURN', 1,
            'distance', 'PARAMS', len(parameters), *parameters, 'LIMIT', *spec['page'],
            'DIALECT', 2, 'TIMEOUT', 0]


def exercise(old, role, protocol, identity, output):
    directory = output / f'{role}-resp{protocol}'
    directory.mkdir()
    run = {'role': role, 'protocol': protocol, 'mode': 'memory', 'binary': identity,
           'started_at': old.now(), 'nodes': [], 'datasets': [], 'samples': [], 'complete': False}
    trace = old.Trace(directory / 'observations.jsonl')
    try:
        with ExitStack() as stack:
            ports, clients = old.free_ports(6), []
            for node in range(3):
                old.start_node(stack, trace, directory / str(node), Path(identity['path']),
                               identity['sha256'], ports[node * 2], ports[node * 2 + 1], 'memory', node, run)
                client = old.ObservedConnection(ports[node * 2], protocol, node, trace)
                stack.callback(client.close)
                clients.append(client)
                old.require(old.request(clients, node, 'initial ping', 'PING') == ['+', 'PONG'], 'PING differs')
            run['node_ids'] = old.topology(clients, ports)
            tags = old.slot_tags()
            for source in ('hash', 'json'):
                index = 'e158-cosine-' + source
                documents = fixture(source, index, tags)
                fields = (['$.group', 'AS', 'group', 'TAG', '$.rank', 'AS', 'rank', 'NUMERIC',
                           '$.points[*]', 'AS', 'v'] if source == 'json' else
                          ['group', 'TAG', 'rank', 'NUMERIC', 'v'])
                schema = ['FT.CREATE', index, 'ON', source.upper(), 'PREFIX', 1, index + ':',
                          'SKIPINITIALSCAN', 'SCHEMA', *fields, 'VECTOR', 'FLAT', 6,
                          'TYPE', 'FLOAT32', 'DIM', 16, 'DISTANCE_METRIC', 'COSINE']
                run['datasets'].append({'source': source, 'model': documents, 'schema_hex': old.encoded(schema)})
                old.ok(old.request(clients, 0, 'create ' + source, *schema))
                for node in range(3):
                    listing = old.plain(old.request(clients, node, 'catalog ' + source, 'FT._LIST'))
                    old.require(isinstance(listing, list) and index in listing, 'Index absent from primary')
                for doc in documents:
                    if source == 'json':
                        payload = json.dumps({'points': doc['points'], 'group': doc['group'], 'rank': doc['rank']},
                                             separators=(',', ':'), allow_nan=False)
                        old.ok(old.request(clients, doc['node'], 'seed ' + source, 'JSON.SET', doc['key'], '$', payload))
                    else:
                        actual = old.request(clients, doc['node'], 'seed ' + source, 'HSET', doc['key'],
                                             'group', doc['group'], 'rank', doc['rank'],
                                             'v', struct.pack('<16f', *doc['points'][0]))
                        old.require(actual == [':', '3'], 'HSET seed did not add three fields')
                old.wait_for(lambda: old.total(old.request(clients, 0, 'index ready ' + source,
                    'FT.SEARCH', index, '*', 'NOCONTENT', 'LIMIT', 0, 0)) == len(documents))
                for ordinal, spec in enumerate(cases(documents)):
                    query = command(index, spec)
                    row = {'source': source, 'case': spec['name'], 'node': ordinal % 3,
                           'spec': spec, 'request_hex': old.encoded(query), 'oracle': expected_flat(documents, spec)}
                    try:
                        row['response'] = old.request(clients, row['node'], source + '/' + spec['name'],
                                                       *query, phase='query')
                        row['decoded'] = old.decode_search(row['response'], protocol)
                        old.require(row['decoded'] == row['oracle']['response'], 'Independent exact cosine mismatch')
                        row['verified'] = True
                    except Exception as error:
                        row.update(verified=False, error={'type': type(error).__name__, 'message': str(error)})
                    run['samples'].append(row)
                    trace.emit(event='verification', **row)
            run['complete'] = len(run['samples']) == 16
    except Exception as error:
        run['fatal_error'] = {'type': type(error).__name__, 'message': str(error), 'traceback': traceback.format_exc()}
        trace.emit(event='run_failure', **run['fatal_error'])
    finally:
        run['finished_at'] = old.now()
        trace.close()
        run['observations_sha256'] = old.sha(directory / 'observations.jsonl')
        old.save(directory / 'result.json', run)
    return run


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--legacy-oracle', type=Path, required=True)
    parser.add_argument('--parent', type=Path, required=True)
    parser.add_argument('--candidate', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    spec = importlib.util.spec_from_file_location('cosine_legacy_cluster', args.legacy_oracle.resolve())
    old = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(old)
    args.output.mkdir(parents=True, exist_ok=False)
    runs = []
    for role, binary in (('baseline', args.parent), ('candidate', args.candidate)):
        identity = old.elf_identity(binary.resolve())
        for protocol in (2, 3):
            runs.append(exercise(old, role, protocol, identity, args.output))
    complete = len(runs) == 4 and all(run['complete'] for run in runs)
    passed = complete and all(row.get('verified') for run in runs for row in run['samples'])
    comparisons = []
    for protocol in (2, 3):
        pair = [run for run in runs if run['protocol'] == protocol]
        for source in ('hash', 'json'):
            left = [row for row in pair[0]['samples'] if row['source'] == source]
            right = [row for row in pair[1]['samples'] if row['source'] == source]
            equivalent = len(left) == len(right) == 8 and all(
                a['case'] == b['case'] and a.get('decoded') == b.get('decoded')
                for a, b in zip(left, right, strict=True))
            comparisons.append({'protocol': protocol, 'source': source, 'equivalent': equivalent})
            passed &= equivalent
    old.save(args.output / 'result.json', {'schema': 'e-cosine-three-primary-v1', 'passed': passed,
             'complete': complete, 'planned_observations': 64,
             'actual_observations': sum(len(run['samples']) for run in runs),
             'runs': runs, 'comparisons': comparisons,
             'scope': 'finite memory-mode correctness only; no restart, durability or cross-node performance claim'})
    return 0 if passed else 1


if __name__ == '__main__':
    raise SystemExit(main())
