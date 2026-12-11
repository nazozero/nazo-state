#!/usr/bin/env python3
"""Recompute the 64 finite cluster fixtures without executing archived code."""
import argparse
import hashlib
import json
from pathlib import Path
import struct
import sys
import zipfile
from verify_cluster_archive import REFS


def oracle(documents, spec):
    query = spec['query']
    assert len(query) == 16 and set(query) <= {-1, 1}
    candidates = []
    local = []
    for node in range(3):
        rows = []
        for doc in documents:
            if doc['node'] != node or not doc['points']:
                continue
            if spec['filter'] != 'all' and doc['group'] != spec['filter']:
                continue
            distances = []
            for point in doc['points']:
                if point is None:
                    continue
                assert len(point) == len(query) and set(point) <= {-1, 1}
                distances.append(2 * sum(a != b for a, b in zip(point, query)) / len(query))
            if not distances:
                continue
            distance = min(distances)
            if spec['radius'] is None or distance <= spec['radius']:
                rows.append(dict(key=doc['key'], distance=distance, sequence=doc['sequence']))
        rows.sort(key=lambda row: (row['distance'], row['sequence'], row['key']))
        if spec['k'] is not None:
            rows = rows[:spec['k']]
        local.append(rows)
        candidates.extend(rows)
    candidates.sort(key=lambda row: (row['distance'], row['key']))
    if spec['k'] is not None:
        candidates = candidates[:spec['k']]
    offset, count = spec['page']
    response = dict(total=len(candidates), hits=[dict(key=row['key'], distance=row['distance'])
                    for row in candidates[offset:offset + count]])
    return dict(response=response, local_candidates=local)


def blob(value):
    return ['$', value.encode().hex()]


def frame(response, protocol):
    def fields(hit):
        return [blob('distance'), blob(format(hit['distance'], '.15g'))]
    if protocol == 2:
        items = [[':', str(response['total'])]]
        for hit in response['hits']:
            items.extend([blob(hit['key']), ['*', fields(hit)]])
        return ['*', items]
    assert protocol == 3
    hits = [['%', [[['+', 'extra_attributes'], ['%', [fields(hit)]]],
                   [['+', 'id'], blob(hit['key'])], [['+', 'values'], ['*', []]]]]
            for hit in response['hits']]
    return ['%', [[['+', 'attributes'], ['*', []]], [['+', 'format'], ['+', 'STRING']],
                  [['+', 'results'], ['*', hits]], [['+', 'total_results'], [':', str(response['total'])]],
                  [['+', 'warning'], ['*', []]]]]


def main():
    assert not sys.flags.optimize
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('archive', type=Path)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--artifact-id', type=int, required=True)
    args = parser.parse_args()
    names = ['local-prefix-tie-k1', 'global-tie-k3', 'large-k', 'filtered-keep',
             'empty-filter', 'pagination', 'alternate-query', 'inclusive-range']
    identities = {}
    observed = []
    last_stopped = 0
    with zipfile.ZipFile(args.archive) as archive:
        load = lambda path: json.loads(archive.read(path))
        declaration = load('declaration.json')
        assert all((declaration['refs'][role]['commit'], declaration['refs'][role]['tree']) == ref
                   for role, ref in REFS.items())
        cluster = load('correctness/cosine-three-primary/result.json')
        assert cluster['passed'] and cluster['complete']
        assert cluster['planned_observations'] == cluster['actual_observations'] == 64
        assert [(row['role'], row['protocol']) for row in cluster['runs']] == [
            (role, protocol) for role in ('baseline', 'candidate') for protocol in (2, 3)]
        for run in cluster['runs']:
            role, protocol = run['role'], run['protocol']
            source = 'cosine' if role == 'candidate' else 'baseline'
            manifest = load(f'builds/{source}/manifest.json')
            assert run['complete'] and run['binary']['sha256'] == manifest['server']['sha256']
            assert len(run['nodes']) == 3 and len(set(node['pid'] for node in run['nodes'])) == 3
            assert all(node['running_elf']['sha256'] == run['binary']['sha256']
                       and 'exit_code' in node and not node['exited_before_cleanup'] for node in run['nodes'])
            prefix = f'correctness/cosine-three-primary/{role}-resp{protocol}'
            assert load(prefix + '/result.json') == run
            raw_trace = archive.read(prefix + '/observations.jsonl')
            assert hashlib.sha256(raw_trace).hexdigest() == run['observations_sha256']
            trace = [json.loads(line) for line in raw_trace.decode().splitlines()]
            starts = [row['monotonic_ns'] for row in trace if row['event'] == 'process_started']
            stops = [row['monotonic_ns'] for row in trace if row['event'] == 'process_stopped']
            assert len(starts) == len(stops) == 3 and last_stopped < min(starts)
            last_stopped = max(stops)
            datasets = {row['source']: row['model'] for row in run['datasets']}
            assert set(datasets) == {'hash', 'json'}
            assert [(row['source'], row['case']) for row in run['samples']] == [
                (source, case) for source in ('hash', 'json') for case in names]
            for sample in run['samples']:
                expected = oracle(datasets[sample['source']], sample['spec'])
                assert sample['verified'] and sample['oracle'] == expected
                assert sample['decoded'] == expected['response']
                assert sample['response'] == frame(expected['response'], protocol)
                request = [bytes.fromhex(value) for value in sample['request_hex']]
                assert request[0] == b'FT.SEARCH'
                spec = sample['spec']
                parameters = ['q', struct.pack('<16f', *spec['query'])]
                if spec['k'] is None:
                    expression = '@v:[VECTOR_RANGE $radius $q]=>{$YIELD_DISTANCE_AS:distance}'
                    parameters += ['radius', repr(spec['radius'])]
                else:
                    condition = {'all': '*', 'keep': '@group:{keep}', 'missing': '@group:{missing}'}[spec['filter']]
                    expression = f'({condition})=>[KNN {spec["k"]} @v $q AS distance]'
                expected_request = ['FT.SEARCH', request[1], expression, 'SORTBY', 'distance', 'ASC',
                                    'RETURN', 1, 'distance', 'PARAMS', len(parameters), *parameters,
                                    'LIMIT', *spec['page'], 'DIALECT', 2, 'TIMEOUT', 0]
                assert request == [value if isinstance(value, bytes) else str(value).encode()
                                   for value in expected_request]
                query_index = request.index(b'q', request.index(b'PARAMS')) + 1
                assert list(struct.unpack('<16f', request[query_index])) == sample['spec']['query']
                matching = [row for row in trace if row['event'] == 'request'
                            and row['case'] == sample['source'] + '/' + sample['case']]
                assert len(matching) == 1 and matching[0]['request_hex'] == sample['request_hex']
                assert matching[0]['response'] == sample['response'] and matching[0]['node'] == sample['node']
                assert max(starts) < matching[0]['monotonic_ns'] < min(stops)
                key = (protocol, sample['source'], sample['case'])
                identities.setdefault(key, sample['response'])
                assert identities[key] == sample['response']
                observed.append(dict(role=role, protocol=protocol, source=sample['source'],
                                     case=sample['case'], total=expected['response']['total'],
                                     hits=len(expected['response']['hits'])))
    report = dict(passed=True, run=48802012398, job=150044787176, artifact=args.artifact_id,
                  finite_correctness_only=True, actual_observations_recomputed=len(observed),
                  fresh_cluster_lifetimes_verified=4, process_exits_verified=12,
                  model='Independent integer disagreement, JSON point minima, local distance/sequence/key prefix then global distance/key order, range and pagination',
                  raw_typed_response_frames_verified=64, source_pair_response_equality=True,
                  product_execution=False, archived_harness_execution=False,
                  ELF_scope='Running process identities checked against build receipts; this finite model verifier reads no ELF bytes.',
                  observations=observed)
    args.output.write_text(json.dumps(report, indent=2) + '\n')
    print(json.dumps({key: value for key, value in report.items() if key != 'observations'}, indent=2))


if __name__ == '__main__':
    main()
