#!/usr/bin/env python3
"""Deterministic public RESP workloads with independently calculated replies."""
import argparse
import json
from pathlib import Path
import struct


def frame(args):
    args = [v if isinstance(v, bytes) else str(v).encode() for v in args]
    return b'*%d\r\n' % len(args) + b''.join(b'$%d\r\n' % len(v) + v + b'\r\n' for v in args)


def bulk(value):
    return b'$%d\r\n' % len(value) + value + b'\r\n'


def array(items):
    return b'*%d\r\n' % len(items) + b''.join(items)


def pair(args, expected):
    return [frame(args).hex(), expected.hex()]


def f32(value):
    return struct.unpack('<f', struct.pack('<f', value))[0]


def mix(value):
    mask = (1 << 64) - 1
    value &= mask
    value = ((value ^ (value >> 30)) * 0xbf58476d1ce4e5b9) & mask
    value = ((value ^ (value >> 27)) * 0x94d049bb133111eb) & mask
    return value ^ (value >> 31)


def point(identity, row, dim):
    # Independent integer coordinates, with only the deliberately shared seed
    # of neighboring documents. Applying %127 to the document identity first
    # would accidentally repeat complete vectors every 254 documents.
    seed = (identity // 2) ^ (row * 0x632be59bd9b4e019)
    return [float(mix(seed ^ (axis * 0x9e3779b97f4a7c15)) % 127 - 63)
            for axis in range(dim)]


def knn(n, dim, k, source):
    if n <= 0 or dim <= 0 or k <= 0 or source not in ('hash', 'json'):
        raise ValueError('service KNN plans require positive n/dim/k and hash or json source')
    seed = []
    field = '$.points[*]' if source == 'json' else 'v'
    schema = ['FT.CREATE', 'e', 'ON', source.upper(), 'PREFIX', 1, 'd:', 'SCHEMA',
              field, 'AS', 'v', 'VECTOR', 'FLAT', 6, 'TYPE', 'FLOAT32', 'DIM', dim,
              'DISTANCE_METRIC', 'L2']
    seed.append(pair(schema, b'+OK\r\n'))
    documents = []
    for identity in range(n):
        name = f'd:{n-identity-1:08}:'.encode() + b'x' * ((identity % 3) * 16)
        points = [point(identity, row, dim) for row in range(3 if source == 'json' else 1)]
        documents.append((name, identity, points))
        if source == 'json':
            value = json.dumps({'points': [None, *points], 'marker': identity}, separators=(',', ':'))
            seed.append(pair(['JSON.SET', name, '$', value], b'+OK\r\n'))
        else:
            value = struct.pack('<' + 'f' * dim, *points[0])
            seed.append(pair(['HSET', name, 'v', value], b':1\r\n'))
    queries = []
    for query_id in range(8):
        q = [float((query_id * 11 + axis * 7) % 101 - 50) for axis in range(dim)]
        def distance(points):
            best = float('inf')
            for p in points:
                total = 0.0
                for a, b in zip(q, p):
                    delta = f32(a-b)
                    total = f32(total + f32(delta*delta))
                best = min(best, total)
            return best
        ordered = sorted(documents, key=lambda doc: (distance(doc[2]), doc[1], doc[0]))[:k]
        expected = array([b':%d\r\n' % len(ordered), *[bulk(doc[0]) for doc in ordered]])
        command = ['FT.SEARCH', 'e', f'*=>[KNN {k} @v $q AS distance]',
                   'NOCONTENT', 'SORTBY', 'distance', 'ASC', 'PARAMS', 2, 'q',
                   struct.pack('<' + 'f' * dim, *q), 'LIMIT', 0, max(k, 1), 'DIALECT', 2]
        queries.append(pair(command, expected))
    return {'label': f'knn-{source}-n{n}-d{dim}-k{k}', 'seed': seed,
            'queries': queries, 'post': queries[:1],
            'distribution': 'mixed64-v1 integer coordinates, adjacent document pairs share points',
            'oracle': 'independent FP32 exhaustive document sort',
            'verified_fields': 'RESP2 count and ordered document names; distances are not returned'}


def json_read(rows):
    document = {'rows': [{'deep': {'value': i, 'text': f'row-{i}'}, 'group': i % 3}
                         for i in range(rows)], 'fixed': {'a/b~雪': 17}}
    value = json.dumps(document, ensure_ascii=False, separators=(',', ':')).encode()
    all_values = list(range(rows))
    cases = [
        ('$.rows[*].deep.value', all_values),
        ('$..value', all_values),
        ('$.rows[0].deep.value', [0]),
        ('$.rows[-1].deep.value', [rows-1]),
        ('$.rows[0,0,-1].deep.value', [0, 0, rows-1]),
        ('$.rows[?(@.group == 1)].deep.value', [i for i in all_values if i % 3 == 1]),
        ('$["fixed"]["a/b~雪"]', [17]),
        ('$.rows[1:8:2].deep.value', all_values[1:8:2]),
    ]
    queries = [pair(['JSON.GET', 'doc', path], bulk(json.dumps(expected, separators=(',', ':')).encode()))
               for path, expected in cases]
    return {'label': f'json-read-r{rows}', 'seed': [pair(['JSON.SET', 'doc', '$', value], b'+OK\r\n')],
            'queries': queries, 'post': queries, 'oracle': 'constructed path results'}


def vector(n, dim, k):
    if n <= 0 or k <= 0 or not 1 <= dim <= 65536:
        raise ValueError('service vector plans require positive n/k and 1 <= dim <= 65536')
    if dim < 1 or dim & (dim - 1) or (dim.bit_length() - 1) % 2:
        raise ValueError('vector oracle needs powers-of-four dimensions')
    scale = 1.0 / dim ** 0.5
    def signs(seed):
        return [1 if mix(seed ^ (axis * 0x9e3779b97f4a7c15)) & 1 else -1
                for axis in range(dim)]
    documents, seed = [], []
    for identity in range(n):
        name = f'member:{n-identity-1:08}:'.encode() + b'x' * (identity % 3 * 16)
        values = signs(identity // 2)
        blob = struct.pack('<' + 'f' * dim, *[scale * x for x in values])
        seed.append(pair(['VADD', 'vectors', 'FP32', blob, name, 'NOQUANT', 'M', 4, 'EF', 16], b':1\r\n'))
        documents.append((name, values))
    queries = []
    for query_id in range(8):
        q = signs(100_000 + query_id)
        ordered = sorted(documents, key=lambda doc: (-sum(x == y for x, y in zip(q, doc[1])), doc[0]))[:k]
        queries.append(pair(['VSIM', 'vectors', 'FP32', struct.pack('<' + 'f' * dim, *[scale * x for x in q]),
                             'COUNT', k, 'TRUTH'], array([bulk(doc[0]) for doc in ordered])))
    return {'label': f'vector-truth-n{n}-d{dim}-k{k}', 'seed': seed, 'queries': queries, 'post': queries[:1],
            'distribution': 'dense signed unit vectors, exactly representable FP32 cosine products',
            'oracle': 'independent integer sign agreements, names break ties',
            'verified_fields': 'RESP2 count and ordered names; native driver also verifies score bits and attributes'}


def json_write(rows):
    value = json.dumps({'rows': [{'value': i} for i in range(rows)]}, separators=(',', ':'))
    queries = [pair(['JSON.SET', 'doc', '$.rows[0].value', 1000 + i], b'+OK\r\n') for i in range(8)]
    return {'label': f'json-write-r{rows}', 'seed': [pair(['JSON.SET', 'doc', '$', value], b'+OK\r\n')],
            'queries': queries,
            'post': [pair(['JSON.GET', 'doc', '$.rows[0].value'], bulk(b'[1007]'))],
            'oracle': 'every edit acknowledged and final changed leaf read back'}


def kv():
    queries = []
    for index in range(4):
        value = bytes([65 + index]) * 32
        queries += [pair(['SET', 'plain', value], b'+OK\r\n'), pair(['GET', 'plain'], bulk(value))]
    return {'label': 'plain-kv-32b-mixed50', 'seed': [], 'queries': queries,
            'post': [pair(['GET', 'plain'], bulk(b'D' * 32))], 'oracle': 'exact changed-value readback'}


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('output', type=Path)
    args = p.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    plans = [knn(4096, 16, 10, 'hash'), knn(2048, 128, 10, 'hash'),
             knn(1024, 16, 1023, 'hash'), knn(2048, 16, 10, 'json'),
             json_read(8), json_read(128), json_write(128), kv(),
             vector(1024, 16, 10), vector(1024, 256, 10)]
    for plan in plans:
        path = args.output / (plan['label'] + '.json')
        path.write_text(json.dumps(plan, ensure_ascii=False, separators=(',', ':')) + '\n')
        print(path)


if __name__ == '__main__':
    main()
