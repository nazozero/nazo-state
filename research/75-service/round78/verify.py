#!/usr/bin/env python3
"""Verify receipts and reconstruct tested sources without modifying the checkout."""
import hashlib
import json
import subprocess
import tempfile
from pathlib import Path

Q = Path(__file__).resolve().parent
REPO = Q.parents[2]
PARENT = '49d1cd59afd024985e770cdaa101c49a762d3615'

def digest(data):
    return hashlib.sha256(data.replace(b'\r\n', b'\n')).hexdigest()

def git(*args, cwd=REPO):
    return subprocess.check_output(['git', *args], cwd=cwd)

def receipt(site):
    return json.loads((Q/'evidence'/f'receipt-{site}.json').read_text())

def rows(name):
    return [json.loads(line) for line in (Q/'evidence'/name).read_text().splitlines()]

for line in (Q/'SHA256SUMS').read_text().splitlines():
    expected, name = line.split('  ', 1)
    assert digest((Q/name).read_bytes()) == expected, name

a, b = receipt('a'), receipt('b')
assert a['source_sha256'] == b['source_sha256']
assert a['core_source_sha256'] == b['core_source_sha256']
for name, expected in a['core_source_sha256'].items():
    assert digest(git('show', 'af3f425:'+name)) == expected, name
with tempfile.TemporaryDirectory(prefix='nazo78-source-check-') as tmp:
    root = Path(tmp)
    git('init', '-q', str(root))
    git('config', 'core.autocrlf', 'false', cwd=root)
    for name in a['source_sha256']:
        if name == 'src/durable_reactor.rs':
            continue
        p = root/'research/75-service'/name
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_bytes(git('show', PARENT+':research/75-service/'+name))
    git('apply', '--check', str(Q/'bounded-execution.patch'), cwd=root)
    git('apply', str(Q/'bounded-execution.patch'), cwd=root)
    for name, expected in a['source_sha256'].items():
        assert digest((root/'research/75-service'/name).read_bytes()) == expected, name
    git('apply', str(Q/'prototype-v1-from-final.patch'), cwd=root)
    for name, expected in json.loads((Q/'evidence/prototype-v1-source.json').read_text()).items():
        assert digest((root/name).read_bytes()) == expected, name

for name, count in [('count-v3-b.jsonl',36),('performance-v3-b.jsonl',54),('deployment-v3-b.jsonl',27),('open-v3-b.jsonl',9)]:
    data = rows(name)
    assert len(data) == count
    for r in data:
        expected = b['vendors'][r['arm']]['binary_sha256'] if r['arm'] in ('redis','valkey') else b['binary_sha256']['final-service' if name.startswith('deployment') else 'final-study']
        assert r['binary_sha256'] == expected, (name, r['arm'])
        assert r['correct']
        if name.startswith('count') and (r['arm'] != 'pool' or r['clients'] == 1 or r['shared']):
            assert r['sync_calls'] == 1024
for r in rows('long-v3-a.jsonl'):
    assert r['binary_sha256'] == a['binary_sha256']['final-service']
    assert r['correct'] and r['completed'] == 600000 and r['dropped'] == 0
for r in rows('semantic-final-a.jsonl'):
    assert r['binary_sha256'] == a['binary_sha256']['final-service']
    assert r['correct'] and r['conditional_nx_waves'] == 24
for r in rows('saturation-v3-a.jsonl'):
    assert r['correct'] and r['saturated_first'] and r['before_release'] == ['ping']
for r in rows('open-a.jsonl'):
    assert r['binary_sha256'] == 'fbd59094fe136511ef9028ded0cfe785204eb4d71ce783d0a758cba692226424'
assert any(r['arm']=='pool' and r['dropped']==71168 for r in rows('open-a.jsonl'))
print('Checksums, core identity, both candidate source reconstructions and measured ELF/row identities verified.')
