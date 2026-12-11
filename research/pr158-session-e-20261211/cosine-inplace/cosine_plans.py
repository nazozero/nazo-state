#!/usr/bin/env python3
"""New finite FLAT cosine plans; original plans.py is an unchanged dependency."""
import json
import struct

import plans as original


def signs(seed, dim):
    return [1 if original.mix(seed ^ (axis * 0x9e3779b97f4a7c15)) & 1 else -1
            for axis in range(dim)]


def point(identity, row, dim):
    return signs((identity // 2) ^ (row * 0x632be59bd9b4e019), dim)


def distance(points, query):
    """Integer disagreement oracle, with exact dyadic FLOAT32 result."""
    return min(2 * sum(a != b for a, b in zip(p, query, strict=True)) / len(query)
               for p in points if p is not None)


def cosine(n, dim, k, source):
    if n <= 0 or dim not in (16, 256) or k <= 0 or source not in ('hash', 'json'):
        raise ValueError('finite cosine plan requires positive n/k, d16/256, Hash/JSON')
    field = '$.points[*]' if source == 'json' else 'v'
    seed = [original.pair(['FT.CREATE', 'e', 'ON', source.upper(), 'PREFIX', 1, 'd:',
                          'SCHEMA', field, 'AS', 'v', 'VECTOR', 'FLAT', 6, 'TYPE',
                          'FLOAT32', 'DIM', dim, 'DISTANCE_METRIC', 'COSINE'], b'+OK\r\n')]
    documents = []
    for identity in range(n):
        name = f'd:{n-identity-1:08}:'.encode() + b'x' * (identity % 3 * 16)
        points = [point(identity, row, dim) for row in range(3 if source == 'json' else 1)]
        documents.append((name, identity + 1, points))
        if source == 'json':
            value = json.dumps({'points': [None, *points], 'marker': identity, 'phase': False},
                               separators=(',', ':'))
            seed.append(original.pair(['JSON.SET', name, '$', value], b'+OK\r\n'))
        else:
            seed.append(original.pair(['HSET', name, 'v', struct.pack('<' + 'f' * dim, *points[0])],
                                      b':1\r\n'))
    queries = []
    for query_id in range(8):
        q = signs(100_000 + query_id, dim)
        ordered = sorted(((doc, distance(doc[2], q)) for doc in documents),
                         key=lambda row: (row[1], row[0][1], row[0][0]))[:k]
        reply = [b':%d\r\n' % len(ordered)]
        for (name, _, _), value in ordered:
            # All values are exact multiples of 1/128 in [0,2]. This decimal
            # spelling is exact, canonical and never a rounded approximation.
            encoded = format(value, '.15g').encode()
            reply.extend([original.bulk(name), original.array([
                original.bulk(b'distance'), original.bulk(encoded)])])
        command = ['FT.SEARCH', 'e', f'*=>[KNN {k} @v $q AS distance]',
                   'SORTBY', 'distance', 'ASC', 'RETURN', 1, 'distance', 'PARAMS', 2,
                   'q', struct.pack('<' + 'f' * dim, *q), 'LIMIT', 0, k, 'DIALECT', 2]
        queries.append(original.pair(command, original.array(reply)))
    return {'label': f'cosine-{source}-n{n}-d{dim}-k{k}', 'seed': seed, 'queries': queries,
            'post': queries[:1], 'distribution': 'signed ±1, adjacent insertion pairs share points',
            'oracle': 'integer disagreement count 2m/d; JSON minimum point; sequence/name tie order',
            'verified_fields': 'exact RESP2 count, ordered document keys, projected cosine distance bytes'}


def blueprint():
    catalog, specifications, labels = {}, {}, []

    def native(label, mode, n, dim, k, source, purpose):
        labels.append(label)
        catalog[label] = {'label': label, 'kind': 'native',
                          'args': [mode, n, dim, k, source], 'purpose': purpose}

    def service(label, surface, key, generator, arguments, purpose):
        labels.append(label)
        specifications.setdefault(key, {'generator': generator, 'arguments': arguments})
        catalog[label] = {'label': label, 'kind': 'service', 'surface': surface,
                          'plan_key': key, 'purpose': purpose}

    for dim, group in ((16, (('hash', 2048), ('json', 512))),
                       (256, (('hash', 512), ('json', 256)))):
        for source, n in group:
            prefix = f'cosine-{source}-d{dim}'
            native(prefix + '-native', 'cosine', n, dim, 10, source, 'finite positive query norm')
            for surface in ('embedded', 'tcp'):
                service(prefix + '-' + surface, surface, prefix, 'cosine', [n, dim, 10, source],
                        'finite positive query norm, complete projected distance reply')
    for label, mode, n, dim, source, purpose in (
        ('cosine-singleton-native', 'cosine', 1, 256, 'hash', 'one included vector point'),
        ('cosine-empty-native', 'cosine', 0, 256, 'hash', 'no included vector point'),
        ('control-l2-native', 'l2', 512, 256, 'hash', 'unchanged L2 dispatch'),
        ('control-ip-native', 'ip', 512, 256, 'hash', 'unchanged IP dispatch'),
        ('control-update-native', 'update', 64, 16, 'json', 'changed JSON vector write/refresh/query'),
    ):
        native(label, mode, n, dim, 10, source, purpose)
    native('plain-kv-native', 'kv', 4096, 32, 0, 'hash', 'unchanged original native ordinary control')
    for surface in ('embedded', 'tcp'):
        service('plain-kv-' + surface, surface, 'plain-kv', 'kv', [],
                'unchanged original service ordinary control')
    native('cosine-zero-singleton-native', 'zero', 1, 256, 10, 'hash',
           'exceptional norm negative control: one point, NaN distance semantics')
    native('cosine-zero-many-native', 'zero', 512, 256, 10, 'hash',
           'exceptional norm negative control: many rows, NaN distance semantics')
    assert len(labels) == len(catalog) == 22
    return catalog, specifications, labels
