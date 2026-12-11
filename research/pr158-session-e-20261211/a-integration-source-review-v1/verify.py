#!/usr/bin/env python3
"""Verify this source/CI evidence packet offline; never run a product."""
import hashlib
import json
from pathlib import Path, PurePosixPath
import tarfile

ROOT = Path(__file__).resolve().parent


def digest(data):
    return hashlib.sha256(data).hexdigest()


def verify():
    manifest = json.loads((ROOT / 'raw-manifest.json').read_text())
    review_bytes = (ROOT / 'review.json').read_bytes()
    review = json.loads(review_bytes)
    assert digest(review_bytes) == manifest['review']['sha256']
    archive = ROOT / manifest['archive']['filename']
    assert archive.stat().st_size == manifest['archive']['bytes']
    assert digest(archive.read_bytes()) == manifest['archive']['sha256']
    expected = {row['name']: row for row in manifest['members']}
    data = {}
    with tarfile.open(archive, 'r:xz') as source:
        members = source.getmembers()
        assert len(members) == len(expected) and {m.name for m in members} == set(expected)
        for member in members:
            path = PurePosixPath(member.name)
            assert member.isfile() and not path.is_absolute() and '..' not in path.parts
            raw = source.extractfile(member).read()
            assert len(raw) == expected[member.name]['bytes']
            assert digest(raw) == expected[member.name]['sha256']
            data[member.name] = raw

    def record(name):
        return json.loads(data[name])

    for source in review['sources']:
        obj = record(source['record'])
        content = obj['content'].encode('utf-8')
        git_blob = hashlib.sha1(b'blob ' + str(len(content)).encode() + b'\0' + content).hexdigest()
        assert git_blob == obj['sha'] == source['blob_sha'], source['path']

    for pair in review['stages'][0]['compared_blob_pairs']:
        left, right = record(pair['left_record']), record(pair['right_record'])
        assert left['sha'] == right['sha'] == pair['blob_sha']
        assert left['content'] == right['content']
    ancestry = record('api/ef94-to-a63.normalized-tool.json')
    assert ancestry['status'] == 'ahead' and ancestry['behind_by'] == 0
    assert ancestry['merge_base_commit']['sha'] == review['stages'][0]['ancestry']['base']
    for stage, member in zip(review['stages'], ['api/a63-commit.json', 'api/a073-commit.json', 'api/e2-commit.json']):
        commit = record(member)
        assert commit['sha'] == stage['source'] and commit['tree']['sha'] == stage['tree']

    original = {}
    for name in ['api/json-original-7f65.json', 'api/knn-original-1395.json']:
        commit = record(name)
        for file in commit['files']:
            original[(commit['sha'], file['filename'])] = file['sha']
    integrated = {f['filename']: f['sha'] for f in record('api/a073-to-e2.compare.json')['files']}
    proof = review['stages'][2]['leaf_integration_proof']
    assert len(proof) == 4
    for row in proof:
        assert original[(row['original_commit'], row['path'])] == row['original_blob']
        assert integrated[row['path']] == row['integrated_blob'] == row['original_blob']

    run = record('api/a073-run.json')
    assert run['head_sha'] == review['stages'][1]['source']
    assert run['status'] == 'completed' and run['conclusion'] == 'failure'
    jobs = record('api/a073-jobs.json')['jobs']
    matrix = [job for job in jobs if job['name'].startswith('Capability ')]
    assert len(matrix) == 13
    assert sum(job['conclusion'] == 'success' for job in matrix) == 5
    assert sum(job['conclusion'] == 'failure' for job in matrix) == 8
    assert {row['job_id'] for row in review['ci_073d']['log_excerpt_index']} == {
        row['id'] for row in matrix if row['conclusion'] == 'failure'}
    for row in review['ci_073d']['log_excerpt_index']:
        assert all(part['record'] in data for part in row['excerpts'])
    latest = record('api/e2-run.json')
    assert latest['head_sha'] == review['stages'][2]['source']
    assert latest['status'] == 'queued' and latest['conclusion'] is None

    docs = json.loads(record('sources/a073-documentation.tool.json')['content'])
    catalog = json.loads(record('sources/a073-command-catalog.tool.json')['content'])
    scripts = {name for name, row in docs.items() if row.get('group') == 'scripting'}
    basic = {'vectorset': 'vector', 'timeseries': 'timeseries', 'bf': 'probabilistic'}
    modules = {**basic, 'ReJSON': 'json', 'search': 'search'}
    top = [name for name in catalog if '|' not in name]
    for case in review['count_oracle_analysis']['cases']:
        features = set(case['requested_service_features'])
        old = [name for name in top if ('lua' in features or name not in scripts)
               and (docs[name].get('module') not in basic or basic[docs[name]['module']] in features)]

        def admitted(name):
            if docs[name].get('group') == 'scripting' and 'lua' not in features:
                return False
            if 'replication' not in features and name in {'failover', 'psync', 'replconf', 'replicaof', 'slaveof', 'sync'}:
                return False
            if 'cluster' not in features and (name in {'cluster', 'asking', 'readonly', 'readwrite',
                                                       'search.clusterinfo', 'search.clusterrefresh'} or name.startswith('cluster|')):
                return False
            module = docs[name].get('module')
            return module not in modules or modules[module] in features

        closed = [name for name in top if admitted(name)]
        assert len(old) == case['fixture_expected_top']
        assert len(closed) == case['feature_closed_top']
        assert {module: sum(name not in closed and docs[name].get('module') == module for name in old)
                for module in ['ReJSON', 'search']} == case['omitted_module_counts']

    json_source = record('sources/e2-json-protocol.tool.json')['content']
    assert '#[cfg(any(not(feature = "json"), feature = "search"))]\nuse super::expect;' in json_source
    lua_source = record('sources/e2-lua-protocol.tool.json')['content']
    for token in ['Some("ReJSON") => cfg!(feature = "json")', 'Some("search") => cfg!(feature = "search")',
                  'cfg!(feature = "replication")', 'cfg!(feature = "cluster")']:
        assert token in lua_source
    assert 'format!(":{expected_top}\\r\\n")' in lua_source
    print(json.dumps({'verified': True, 'raw_members': len(data), 'git_blob_receipts': len(review['sources']),
                      'equal_original_E_leaf_blobs': 4, 'matrix_073d_success': 5, 'matrix_073d_failure': 8,
                      'latest_CI_snapshot': 'queued; no completion inferred',
                      'scope': 'offline evidence consistency only; no product execution'}, sort_keys=True))


if __name__ == '__main__':
    verify()
