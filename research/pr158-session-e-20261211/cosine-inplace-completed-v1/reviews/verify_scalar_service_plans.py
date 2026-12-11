#!/usr/bin/env python3
"""Reconstruct four saved finite cosine service oracles from RESP bytes only.

Reads an original or compact ZIP without extracting anything. Imports no study
code and executes no product. This verifies saved plans, not unlogged runtime
responses, numerical performance, build profiles, or excluded ELF bodies.
"""
import argparse
import hashlib
import json
from pathlib import Path, PurePosixPath
import struct
import zipfile

CASES = {
    'cosine-hash-d16': (2048, 16, 10, 'hash'),
    'cosine-json-d16': (512, 16, 10, 'json'),
    'cosine-hash-d256': (512, 256, 10, 'hash'),
    'cosine-json-d256': (256, 256, 10, 'json'),
}
EXPECTED_COMMITS = {
    'baseline': '5699fc94e7710cb2545d1ae94d2f4383583ff3f3',
    'cosine': '8aa3052c902ba23257fcc59b21bb217742c8c6cc',
}


def require(condition, message):
    if not condition:
        raise AssertionError(message)


def sha(data):
    return hashlib.sha256(data).hexdigest()


def parse_resp(data, offset=0, depth=0):
    require(depth <= 8 and offset < len(data), 'Incomplete or overly nested fixture RESP')
    tag = data[offset:offset + 1]
    end = data.find(b'\r\n', offset + 1)
    require(end >= 0, 'Missing fixture RESP line ending')
    line, position = data[offset + 1:end], end + 2
    if tag == b'+':
        return ('simple', line), position
    require(tag in (b':', b'$', b'*'), 'Unexpected fixture RESP token')
    number = int(line)
    require(str(number).encode() == line, 'Noncanonical fixture RESP integer')
    if tag == b':':
        return ('integer', number), position
    require(number >= 0, 'Unexpected null fixture RESP value')
    if tag == b'$':
        finish = position + number
        require(finish + 2 <= len(data) and data[finish:finish + 2] == b'\r\n',
                'Wrong fixture bulk length')
        return ('bulk', data[position:finish]), finish + 2
    values = []
    require(number <= len(data), 'Impossible fixture RESP array count')
    for _ in range(number):
        value, position = parse_resp(data, position, depth + 1)
        values.append(value)
    return ('array', values), position


def decode_pair(pair):
    require(isinstance(pair, list) and len(pair) == 2 and all(isinstance(x, str) for x in pair),
            'Expected request/response hex pair')
    request, response = (bytes.fromhex(value) for value in pair)
    require(request.hex() == pair[0] and response.hex() == pair[1], 'Noncanonical fixture hex')
    value, finish = parse_resp(request)
    require(finish == len(request) and value[0] == 'array', 'Wrong request framing')
    require(all(item[0] == 'bulk' for item in value[1]), 'Command argument is not a bulk string')
    _, finish = parse_resp(response)
    require(finish == len(response), 'Trailing response bytes')
    return [item[1] for item in value[1]], response, request


def binary_point(raw, dim):
    require(len(raw) == dim * 4, 'FLOAT32 query/vector byte length differs from schema')
    coordinates = struct.unpack('<' + 'f' * dim, raw)
    require(all(value in (-1.0, 1.0) for value in coordinates), 'Fixture is not finite signed-unit FLOAT32')
    return tuple(int(value) for value in coordinates)


def unique_object(items):
    require(len({key for key, _ in items}) == len(items), 'Duplicate JSON member in fixture')
    return dict(items)


def reject_constant(value):
    raise AssertionError('Nonfinite JSON constant in finite fixture: ' + value)


def decimal_ratio(numerator, denominator):
    """Exact terminating decimal using only integer division, not float format."""
    whole, remainder = divmod(numerator, denominator)
    text = str(whole)
    if remainder:
        digits = []
        while remainder:
            digit, remainder = divmod(remainder * 10, denominator)
            digits.append(str(digit))
            require(len(digits) <= 8, 'Expected only d16/d256 terminating fractions')
        text += '.' + ''.join(digits)
    return text.encode()


def bulk(value):
    return b'$' + str(len(value)).encode() + b'\r\n' + value + b'\r\n'


def array(items):
    return b'*' + str(len(items)).encode() + b'\r\n' + b''.join(items)


def verify_plan(plan, specification):
    n, dim, k, source = specification
    require(plan['label'] == f'cosine-{source}-n{n}-d{dim}-k{k}', 'Plan label/spec mismatch')
    require(len(plan['seed']) == n + 1 and len(plan['queries']) == 8, 'Wrong write/query count')
    schema, answer, _ = decode_pair(plan['seed'][0])
    field = b'$.points[*]' if source == 'json' else b'v'
    require(schema == [b'FT.CREATE', b'e', b'ON', source.upper().encode(), b'PREFIX', b'1', b'd:',
                       b'SCHEMA', field, b'AS', b'v', b'VECTOR', b'FLAT', b'6', b'TYPE',
                       b'FLOAT32', b'DIM', str(dim).encode(), b'DISTANCE_METRIC', b'COSINE'],
            'Schema/type/dimension/alias differs from finite cosine declaration')
    require(answer == b'+OK\r\n', 'Wrong schema reply')
    documents, seed_hash = [], hashlib.sha256()
    seen = set()
    for identity, pair in enumerate(plan['seed'][1:]):
        command, answer, wire = decode_pair(pair)
        seed_hash.update(wire)
        require(len(command) == 4, 'Wrong fixture source command arity')
        key = command[1]
        require(key == f'd:{n - identity - 1:08}:'.encode() + b'x' * ((identity % 3) * 16),
                'Key does not bind descending name to actual insertion sequence')
        require(key not in seen, 'Unexpected overwrite instead of ordered insertion')
        seen.add(key)
        if source == 'hash':
            require(command[0] == b'HSET' and command[2] == b'v' and answer == b':1\r\n',
                    'Wrong Hash field/write reply')
            points = [binary_point(command[3], dim)]
        else:
            require(command[0] == b'JSON.SET' and command[2] == b'$' and answer == b'+OK\r\n',
                    'Wrong JSON path/write reply')
            value = json.loads(command[3].decode('utf-8'), object_pairs_hook=unique_object,
                               parse_constant=reject_constant)
            require(set(value) == {'points', 'marker', 'phase'} and value['marker'] == identity
                    and type(value['marker']) is int and value['phase'] is False, 'Wrong JSON source metadata')
            require(isinstance(value['points'], list) and len(value['points']) == 4
                    and value['points'][0] is None, 'Expected null plus exactly three JSON vector points')
            points = []
            for point in value['points'][1:]:
                require(isinstance(point, list) and len(point) == dim
                        and all(type(v) is int and v in (-1, 1) for v in point),
                        'Wrong JSON point dimension or finite coordinate')
                points.append(tuple(point))
        if identity % 2:
            require(points == documents[-1]['points'], 'Declared adjacent-pair point ties differ')
        documents.append(dict(key=key, sequence=identity + 1, points=points))

    observations = []
    for query_id, pair in enumerate(plan['queries']):
        command, expected, wire = decode_pair(pair)
        require(len(command) == 18, 'Wrong finite cosine query arity')
        query_blob = command[12]
        query = binary_point(query_blob, dim)
        require(command == [b'FT.SEARCH', b'e', f'*=>[KNN {k} @v $q AS distance]'.encode(),
                            b'SORTBY', b'distance', b'ASC', b'RETURN', b'1', b'distance',
                            b'PARAMS', b'2', b'q', query_blob, b'LIMIT', b'0', str(k).encode(),
                            b'DIALECT', b'2'], 'Query KNN/alias/projection/parameter/limit/dialect mismatch')
        # Common denominator: integer mismatch count orders exactly as 2m/D.
        # Input bytes, not a generator or saved expected distance, supply rows.
        candidates = []
        for document in documents:
            mismatch = min(sum(a != b for a, b in zip(point, query)) for point in document['points'])
            candidates.append((mismatch, document['sequence'], document['key']))
        ordered = sorted(candidates)[:k]
        fields = [b':' + str(len(ordered)).encode() + b'\r\n']
        for mismatch, _, key in ordered:
            fields.extend([bulk(key), array([bulk(b'distance'), bulk(decimal_ratio(2 * mismatch, dim))])])
        actual = array(fields)
        require(actual == expected, f'Full response oracle mismatch: {plan["label"]} query {query_id}')
        observations.append(dict(query_id=query_id, result_count=len(ordered),
                                 query_blob_sha256=sha(query_blob), request_sha256=sha(wire),
                                 reconstructed_response_sha256=sha(actual)))
    require(plan['post'] == plan['queries'][:1], 'Postcheck differs from first verified query')
    decode_pair(plan['post'][0])
    return dict(label=plan['label'], source=source, documents=n, dimension=dim, k=k,
                points_per_document=3 if source == 'json' else 1,
                seed_write_commands_reconstructed=n, seed_request_chain_sha256=seed_hash.hexdigest(),
                query_responses_reconstructed=8, post_responses_bound=1,
                local_order='integer mismatch, actual insertion sequence, raw key bytes',
                projected_distance='exact integer long division for 2m/D; no floating formatter',
                queries=observations)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('archive', type=Path)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    with zipfile.ZipFile(args.archive) as archive:
        require(len(archive.namelist()) == len(set(archive.namelist())), 'Duplicate archive members')
        declaration_bytes = archive.read('declaration.json')
        declaration = json.loads(declaration_bytes)
        result = json.loads(archive.read('result.json'))
        require(sha(declaration_bytes) == result['declaration']['sha256'], 'Declaration receipt mismatch')
        prefix = str(PurePosixPath(result['declaration']['path']).parent) + '/'
        require(set(declaration['refs']) == set(EXPECTED_COMMITS), 'Unexpected source role set')
        for role, expected in EXPECTED_COMMITS.items():
            require(declaration['refs'][role]['commit'] == expected, 'Wrong source pair: ' + role)
        receipts = json.loads(archive.read('plans-manifest.json'))
        checked = {}
        for slug, specification in CASES.items():
            n, dim, k, source = specification
            generator = dict(generator='cosine', arguments=[n, dim, k, source])
            require(declaration['plan_generators'][slug] == generator, 'Generator/spec mismatch: ' + slug)
            native = declaration['cases'][slug + '-native']
            require(native['kind'] == 'native' and native['args'] == ['cosine', n, dim, k, source],
                    'Native/service dimension/count/source configuration differs')
            for surface in ('embedded', 'tcp'):
                case = declaration['cases'][slug + '-' + surface]
                require(case['kind'] == 'service' and case['surface'] == surface
                        and case['plan_key'] == slug, 'Service surface/plan binding mismatch')
            receipt = receipts[slug]
            member = 'plans/' + slug + '.json'
            raw = archive.read(member)
            require(receipt['path'] == prefix + member and receipt['generator'] == generator,
                    'Saved plan path/generator receipt mismatch')
            require(receipt['bytes'] == len(raw) and receipt['sha256'] == sha(raw), 'Saved plan bytes differ')
            checked[slug] = dict(plan_sha256=sha(raw), **verify_plan(json.loads(raw), specification))
    report = dict(passed=True, run=48802012398, product_source_pair=EXPECTED_COMMITS,
                  planned_schemas_reconstructed=4, source_write_commands_reconstructed=3328,
                  finite_query_responses_reconstructed=32, postcheck_responses_bound=4,
                  archive_read_mode='ZIP reads only, original or compact; no extraction or archived imports',
                  product_execution=False, archived_harness_execution=False,
                  limits=['Only four finite FLOAT32 signed-unit service plans; no native, zero, update or graph oracle claim.',
                          'Reconstructs saved expected RESP2 bytes from saved writes/queries; does not replay unlogged timed responses.',
                          'No performance, compiler-profile, running-process or ELF-byte audit; those remain separate.'],
                  plans=checked)
    args.output.write_text(json.dumps(report, indent=2) + '\n')
    print(json.dumps({key: value for key, value in report.items() if key != 'plans'}, indent=2))


if __name__ == '__main__':
    main()
