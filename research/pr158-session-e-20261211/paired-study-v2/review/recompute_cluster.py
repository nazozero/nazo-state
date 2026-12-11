#!/usr/bin/env python3
"""Replay archived public commands into an independent integer model; no server runs."""
import argparse
import binascii
import collections
import hashlib
import json
import math
from pathlib import Path
import re
import struct

if not __debug__:
    raise RuntimeError('Run without -O: offline evidence checks use assertions.')
BASE = Path('evidence')
OUT = Path('recomputed')
PREFIX = '/home/runner/work/_temp/pr158-session-e-study/'
FLAT_NAMES = {
    'k0', 'k1', 'k3-cross-node-tie', 'k-equals-population', 'k-above-population',
    'filter-local-cutoff-before-global-key', 'numeric-filter', 'empty-filter',
    'second-vector', 'radius-zero', 'radius-just-below-one', 'inclusive-radius-page',
    'updated-tie-sequence', 'updated-distance', 'after-delete', 'reinserted-tie-sequence',
}
ANN_NAMES = {'ann-k1', 'ann-k9', 'ann-filter-tie', 'ann-inclusive-radius'}
FILTERS = {'*': 'all', '@group:{keep}': 'keep', '@rank:[2 7]': 'numeric',
           '@group:{missing}': 'missing'}


def load(path):
    return json.loads(Path(path).read_text())


def sha(path):
    with Path(path).open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def local(path):
    assert path.startswith(PREFIX)
    return BASE / path.removeprefix(PREFIX)


def scalar(frame):
    kind, value = frame
    if kind == '$':
        return bytes.fromhex(value).decode() if value is not None else None
    if kind == ':':
        return int(value)
    if kind == '+':
        return value
    if kind == '*':
        return [scalar(item) for item in value]
    if kind == '%':
        entries = [(scalar(k), scalar(v)) for k, v in value]
        assert len(dict(entries)) == len(entries)
        return dict(entries)
    raise AssertionError(('unexpected response kind', frame))


def search_reply(frame, protocol):
    value = scalar(frame)
    if protocol == 2:
        assert isinstance(value, list) and len(value) % 2 == 1
        total = value[0]
        hits = []
        for i in range(1, len(value), 2):
            key, fields = value[i:i + 2]
            assert len(fields) == 2 and fields[0] == 'distance'
            hits.append({'key': key, 'distance': float(fields[1])})
    else:
        assert set(value) == {'attributes', 'format', 'results', 'total_results', 'warning'}
        assert value['attributes'] == value['warning'] == [] and value['format'] == 'STRING'
        total, hits = value['total_results'], []
        for row in value['results']:
            assert set(row) == {'id', 'extra_attributes', 'values'} and row['values'] == []
            assert set(row['extra_attributes']) == {'distance'}
            hits.append({'key': row['id'], 'distance': float(row['extra_attributes']['distance'])})
    assert isinstance(total, int) and total >= 0
    assert len(set(hit['key'] for hit in hits)) == len(hits)
    assert all(math.isfinite(hit['distance']) and hit['distance'] >= 0 for hit in hits)
    return {'total': total, 'hits': hits}


def spec_from_wire(args, name):
    assert args[:1] == [b'FT.SEARCH']
    assert args[3:9] == [b'SORTBY', b'distance', b'ASC', b'RETURN', b'1', b'distance']
    assert args[9] == b'PARAMS'
    count = int(args[10])
    params = dict(zip(args[11:11 + count:2], args[12:11 + count:2]))
    tail = args[11 + count:]
    assert tail[0] == b'LIMIT' and tail[3:] == [b'DIALECT', b'2', b'TIMEOUT', b'0']
    query = list(struct.unpack('<2f', params[b'q']))
    expression = args[2].decode()
    if 'KNN' in expression:
        match = re.fullmatch(r'\((.*)\)=>\[KNN (\d+) @v \$q AS distance(?: EF_RUNTIME (\d+))?\]', expression)
        assert match
        if match[3] is not None:
            assert match[3] == '64'
        k, radius, filt = int(match[2]), None, FILTERS[match[1]]
    else:
        assert expression == '@v:[VECTOR_RANGE $radius $q]=>{$YIELD_DISTANCE_AS:distance}'
        k, radius, filt = None, float(params[b'radius']), 'all'
    return {'name': name, 'k': k, 'radius': radius, 'query': query,
            'filter': filt, 'page': [int(tail[1]), int(tail[2])]}


def eligible(model, spec):
    rows = []
    for key, doc in model.items():
        filt = spec['filter']
        if filt == 'missing' or filt == 'keep' and doc['group'] != 'keep' or filt == 'numeric' and not 2 <= doc['rank'] <= 7:
            continue
        # Every fixture coordinate and query coordinate is a small integer.
        # Products and partial sums are exactly representable in binary32;
        # an independent integer sum avoids importing the harness FP helper.
        distances = []
        for point in doc['points']:
            if point is None:
                continue
            assert len(point) == 2
            assert all(int(v) == v and abs(v) <= 32 for v in [*point, *spec['query']])
            distances.append(sum((int(x) - int(q)) ** 2 for x, q in zip(point, spec['query'])))
        distance = min(distances)
        assert distance < 2 ** 24
        if spec['radius'] is not None and distance > spec['radius']:
            continue
        rows.append((distance, doc['sequence'], key, doc['node']))
    return rows


def flat_expected(rows, spec):
    locals_ = []
    for node in range(3):
        selected = sorted(row for row in rows if row[3] == node)
        if spec['k'] is not None:
            selected = selected[:spec['k']]
        locals_.append(selected)
    merged = sorted((r for local_ in locals_ for r in local_), key=lambda r: (r[0], r[2].encode()))
    if spec['k'] is not None:
        merged = merged[:spec['k']]
    offset, limit = spec['page']
    return {'total': len(merged), 'hits': [{'key': row[2], 'distance': row[0]} for row in merged[offset:offset + limit]]}, locals_


def audit_run(run, manifest):
    directory = local(run['directory'])
    assert load(directory / 'result.json') == run and run['completed'] and 'fatal_error' not in run
    assert run['mode'] == 'memory' and len(run['node_ids']) == len(set(run['node_ids'])) == 3
    expected_binary = manifest['binaries'][run['role']]['sha256']
    assert run['binary']['sha256'] == expected_binary
    assert len(run['nodes']) == 3
    for node in run['nodes']:
        assert node['running_elf']['sha256'] == expected_binary
        assert node['exit_code'] == -15 and node['exited_before_cleanup'] is False
    trace_path = directory / 'observations.jsonl'
    assert sha(trace_path) == run['observations_sha256']
    events = [json.loads(line) for line in trace_path.read_text().splitlines()]
    assert [r['event_sequence'] for r in events] == list(range(1, len(events) + 1))
    assert [r['monotonic_ns'] for r in events] == sorted(r['monotonic_ns'] for r in events)
    datasets = {d['index']: d for d in run['datasets']}
    models = {k: {} for k in datasets}
    sequence = collections.Counter()
    mutations = collections.Counter()
    samples, selected, first_query, pending = [], [], set(), None
    for event in events:
        if event['event'] == 'verification':
            sample = {k: v for k, v in event.items() if k not in ('event', 'event_sequence', 'at', 'monotonic_ns')}
            assert pending is not None and sample['request_hex'] == pending['request_hex']
            assert sample['response'] == pending['response'] and sample['verified']
            assert sample['decoded'] == pending['decoded'] and sample['spec'] == pending['spec']
            assert sample['node'] == pending['node']
            if sample['algorithm'] == 'FLAT':
                assert sample['oracle']['response'] == pending['expected']
                stored_locals = sample['oracle']['local_candidates']
                actual_locals = [[{'key': r[2], 'distance': r[0], 'sequence': r[1]} for r in rows] for rows in pending['locals']]
                assert stored_locals == actual_locals
            samples.append(sample)
            selected.append({'case': sample['case'], 'algorithm': sample['algorithm'], 'source': sample['source'],
                             'coordinator': sample['node'], 'spec': sample['spec'], 'reply': sample['decoded']})
            pending = None
            continue
        if event['event'] != 'request':
            assert event['event'] in ('process_started', 'running_executable', 'process_stopped')
            continue
        assert 'error' not in event and event['response'][0] not in ('-', '!')
        args = [bytes.fromhex(value) for value in event['request_hex']]
        command, node = args[0].decode(), event['node']
        if command == 'FT.CREATE':
            index = args[1].decode()
            assert event['request_hex'] == datasets[index]['schema_hex']
            assert b'FLOAT32' in args and args[args.index(b'DIM') + 1] == b'2'
            assert args[args.index(b'DISTANCE_METRIC') + 1] == b'L2'
            assert scalar(event['response']) == 'OK'
        elif command in ('HSET', 'JSON.SET'):
            key = args[1].decode()
            index = key.split(':', 1)[0]
            sequence[index, node] += 1
            if command == 'HSET':
                fields = dict(zip(args[2::2], args[3::2]))
                assert set(fields) == {b'v', b'group', b'rank'}
                points = [list(struct.unpack('<2f', fields[b'v']))]
                group, rank = fields[b'group'].decode(), int(fields[b'rank'])
                assert scalar(event['response']) == (0 if key in models[index] else 3)
            else:
                assert args[2] == b'$'
                document = json.loads(args[3])
                assert set(document) == {'group', 'rank', 'points'}
                points, group, rank = document['points'], document['group'], document['rank']
                assert scalar(event['response']) == 'OK'
            tag = key[key.index('{') + 1:key.index('}')]
            slot = binascii.crc_hqx(tag.encode(), 0) & 16383
            lo, hi = ((0, 5460), (5461, 10922), (10923, 16383))[node]
            assert lo <= slot <= hi
            models[index][key] = {'identity': int(key.split(':doc-')[1].split(':')[0]), 'key': key,
                                  'node': node, 'sequence': sequence[index, node], 'points': points,
                                  'group': group, 'rank': rank}
            mutations[event['case'].rsplit('/', 1)[1]] += 1
        elif command == 'DEL':
            key = args[1].decode()
            assert scalar(event['response']) == 1
            del models[key.split(':', 1)[0]][key]
            mutations['delete'] += 1
        elif command == 'FT.SEARCH' and event['phase'] == 'query':
            assert pending is None
            index = args[1].decode()
            dataset = datasets[index]
            model = models[index]
            if index not in first_query:
                assert list(model.values()) == dataset['initial_model']
                first_query.add(index)
            name = event['case'].split('/', 1)[1]
            spec = spec_from_wire(args, name)
            actual = search_reply(event['response'], run['protocol'])
            eligible_rows = eligible(model, spec)
            expected, locals_ = flat_expected(eligible_rows, spec)
            if dataset['algorithm'] == 'FLAT':
                assert name in FLAT_NAMES and actual == expected, (directory, name, actual, expected)
            else:
                assert dataset['algorithm'] == 'HNSW' and name in ANN_NAMES
                possible = {r[2]: r[0] for r in eligible_rows}
                assert all(h['key'] in possible and h['distance'] == possible[h['key']] for h in actual['hits'])
                assert actual['hits'] == sorted(actual['hits'], key=lambda h: (h['distance'], h['key'].encode()))
                upper = len(eligible_rows) if spec['k'] is None else min(spec['k'], len(eligible_rows))
                assert 0 <= actual['total'] <= upper
                offset, limit = spec['page']
                assert len(actual['hits']) == min(limit, max(0, actual['total'] - offset))
            pending = {**event, 'decoded': actual, 'expected': expected, 'locals': locals_, 'spec': spec}
    assert pending is None and samples == run['samples']
    return {'run': directory.name, 'role': run['role'], 'build': run['repetition'], 'protocol': run['protocol'],
            'verified_queries': len(samples), 'algorithms': dict(collections.Counter(s['algorithm'] for s in samples)),
            'coordinators': dict(collections.Counter(s['node'] for s in samples)), 'actual_mutations': dict(mutations),
            'models_replayed_from_wire': True, 'integer_l2_equals_binary32_for_fixture': True,
            'observations_sha256': sha(trace_path), 'selected': selected}


def audit_panel(name):
    directory = BASE / 'correctness' / name
    manifest = load(directory / 'manifest.json')
    comparisons = load(directory / 'comparisons.json')
    assert sha(directory / 'comparisons.json') == manifest['summary']['comparisons_sha256']
    for role, binary in manifest['binaries'].items():
        build = 'knn' if role == 'candidate' and name == 'cluster-knn' else 'baseline'
        assert binary['sha256'] == load(BASE / 'builds' / build / 'manifest.json')['server']['sha256']
    assert manifest['source_sha256']['research/pr158-session-e-20261211/cluster_oracle.py'] == sha(BASE / 'harness' / 'cluster_oracle.py')
    runs = [audit_run(run, manifest) for run in manifest['runs']]
    raw_groups = collections.defaultdict(list)
    for run in manifest['runs']:
        for sample in run['samples']:
            key = tuple(sample[k] for k in ('protocol', 'algorithm', 'source', 'case'))
            raw_groups[key].append({'role': run['role'], 'build': run['repetition'], **sample})
    expected_keys = {(p, a, s, c) for p in manifest['arguments']['protocols']
                     for a in manifest['arguments']['algorithms'] for s in ('hash', 'json')
                     for c in (FLAT_NAMES if a == 'FLAT' else ANN_NAMES)}
    assert set(raw_groups) == expected_keys and len(comparisons) == len(expected_keys)
    classes = collections.Counter()
    case_receipts = []
    for comp in comparisons:
        key = tuple(comp[k] for k in ('protocol', 'algorithm', 'source', 'case'))
        rows = raw_groups[key]
        assert comp['observations'] == rows
        assert all(row['response'] == rows[0]['response'] and row['request_hex'] == rows[0]['request_hex'] for row in rows)
        for role in ('parent', 'candidate'):
            chosen = [row for row in rows if row['role'] == role]
            builds = manifest['arguments'][role + '_repetitions']
            repeat_count = 1 if key[1] == 'FLAT' else 2
            assert len(chosen) == builds * repeat_count
            assert {(row['build'], row['query_repeat']) for row in chosen} == {(b, r) for b in range(builds) for r in range(repeat_count)}
        cls = 'flat-exact-match' if key[1] == 'FLAT' else 'ann-equivalence-match'
        assert comp['classification'] == cls and comp['passed']
        classes[cls] += 1
        case_receipts.append({'protocol': key[0], 'algorithm': key[1], 'source': key[2], 'case': key[3],
                              'observations': len(rows), 'reply': rows[0]['decoded']})
    assert dict(classes) == manifest['summary']['classifications'] and manifest['summary']['passed']
    return {'manifest_sha256': sha(directory / 'manifest.json'), 'comparisons_sha256': sha(directory / 'comparisons.json'),
            'comparison_cells': len(comparisons), 'classifications': dict(classes),
            'actual_query_responses': sum(r['verified_queries'] for r in runs), 'runs': runs,
            'cases': case_receipts, 'source_receipts': manifest['source_sha256'],
            'scope': manifest['scope'], 'arguments': manifest['arguments']}


def main():
    report = {name: audit_panel(name) for name in ('cluster-parent-alias', 'cluster-knn')}
    (OUT / 'cluster-recomputed.json').write_text(json.dumps(report, ensure_ascii=False, indent=2) + '\n')
    print(json.dumps({name: {k: r[k] for k in ('comparison_cells', 'classifications', 'actual_query_responses')} for name, r in report.items()}, indent=2))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--artifact', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    BASE, OUT = args.artifact.resolve(), args.output.resolve()
    OUT.mkdir(parents=True, exist_ok=True)
    main()
