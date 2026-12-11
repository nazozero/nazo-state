#!/usr/bin/env python3
"""Recompute the completed two-cell continuation from retained raw evidence."""
import argparse
import ast
import hashlib
import importlib.util
import json
from pathlib import Path, PurePosixPath
import re
import subprocess
import zipfile

HEAD = '101e99c5d4f9e0f5ebc99b81ce5915ac17d54dd5'
TREE = '4e1ffd6f965eb1acab2f7d9314c0f81748203bf0'
ARCHIVE = '0c3649c3c964730c6a8ee03af0dc513e2cd10d7d9a3930b50e6b4f301abd4e4e'
H = 'tools/research/pr158_session_f_capabilities/'
parser = argparse.ArgumentParser()
parser.add_argument('--repo', type=Path, required=True)
parser.add_argument('--output', type=Path, required=True)
args = parser.parse_args()
checks = 0
def check(value, label):
    global checks
    checks += 1
    if not value:
        raise AssertionError(label)
def git(*argv):
    return subprocess.check_output(['git', '-C', str(args.repo), *argv])
def sha(data):
    return hashlib.sha256(data).hexdigest()
def function(text, name):
    return ast.get_source_segment(text, next(x for x in ast.parse(text).body
        if isinstance(x, ast.FunctionDef) and x.name == name))
here = Path(__file__).resolve().parent
raw = (here / 'actual-run-48786788278.zip').read_bytes()
check(len(raw) == 196844 and sha(raw) == ARCHIVE, 'original archive identity')
with zipfile.ZipFile(here / 'actual-run-48786788278.zip') as z:
    check(z.testzip() is None, 'archive CRC')
    for n in z.namelist():
        check(not PurePosixPath(n).is_absolute() and '..' not in PurePosixPath(n).parts, 'member path')
    members = {n:z.read(n) for n in z.namelist() if not n.endswith('/')}
def read(name):
    return members['f-capability-output/' + name]
def doc(name):
    return json.loads(read(name))
def messages(name):
    return [json.loads(x) for x in read(name).splitlines() if x.strip()]
r, matrix, steps, preflight = map(doc, ('results.json', 'matrix.json', 'steps.json', 'preflight.json'))
check(r['source'] == r['source_after'] == {'head':HEAD,'tree':TREE,'clean':True}, 'clean immutable source')
check(git('rev-parse', HEAD+'^{tree}').decode().strip() == TREE, 'Git tree identity')
check(r['state'] == 'passed' and r['executed_exact_tests'] == 2, 'two exact tests completed')
check([c['id'] for c in r['cases']] == ['feature-union-positive','core-api-absent'], 'only remaining cells')
for path, digest in preflight['source_sha256'].items():
    check(sha(git('show', HEAD+':'+path)) == digest, 'source '+path)
for path, digest in doc('harness-identity.json').items():
    check(sha(git('show', HEAD+':'+H+path)) == digest, 'harness '+path)
for step in steps:
    check(step['state'] == 'completed' and not step['timed_out'] and not step['remaining_owned_processes'], 'step completed')
    check(step['returncode'] == (101 if step['name']=='core-api-absent' else 0), 'step exact exit')
by_name = {s['name']:s for s in steps}
fields = ('package_id','target','features','profile','fresh','executable')
for cell in r['cases']:
    check(cell['state']=='passed', 'cell passed')
    name = cell['id']+'-build-tests' if cell['id']=='feature-union-positive' else cell['id']
    cargo = messages(by_name[name]['stdout'])
    for package, records in cell['product_artifacts'].items():
        for record in records:
            check(record['features'] == cell['expected_artifact_features'][package], 'actual artifact features')
            check(any(m.get('reason')=='compiler-artifact' and all(m.get(k)==record.get(k) for k in fields) for m in cargo), 'raw Cargo artifact')
    for test in cell['tests']:
        text=read(test['stdout']).decode()
        check(re.findall(r'test result: ok\. (\d+) passed; (\d+) failed; (\d+) ignored;',text)[-1] == ('1','0','0'), 'one actual passing test')
        check('test '+test['exact']+' ... ok' in text, 'exact test name')
        listing=read(by_name['feature-union-positive-list-lib']['stdout']).decode().splitlines()
        check(test['exact']+': test' in listing, 'compiled test list')
current=(args.repo/H/'run_capability_ci.py').read_text()
original=git('show','b266f875110e982443b9a03512973e52739253b2:'+H+'run_capability_ci.py').decode()
check(function(current,'negative_gate') == function(original,'negative_gate'), 'unchanged strict oracle')
spec=importlib.util.spec_from_file_location('capability_contract',args.repo/H/'run_capability_ci.py')
module=importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)
negative=by_name['core-api-absent']
check('--message-format=json' in negative['command'], 'structured diagnostic command')
metadata=doc('logs/0010-core-api-absent-metadata.stdout')
fixture=next(p['id'] for p in metadata['packages'] if p['name']=='nazo-replication-feature-union')
actual=module.negative_gate(messages(negative['stdout']),negative['returncode'],matrix['cases'][1],fixture,args.repo)
check(actual == r['cases'][1]['negative_oracle'], 'strict original predicate accepts exact product error')
result={'checks':checks,'failures':0,'head':HEAD,'tree':TREE,'run':48786788278,
        'passed_cells':['feature-union-positive','core-api-absent'],'exact_tests':2,
        'negative_error':'E0599','negative_warning_count':actual['warning_count'],
        'limits':['Only the two-cell continuation was rerun; original full-matrix run remains failed.',
                  'Original 191 exact tests include these two controls; total distinct exact claims are not inflated.',
                  'This is O0 correctness, not performance or reduced-feature Clippy -D warnings.',
                  'Actual ELF hashes are runner receipts; the ZIP does not retain ELF bytes.']}
args.output.write_text(json.dumps(result,indent=2)+'\n')
print(json.dumps(result))
