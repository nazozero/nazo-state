#!/usr/bin/env python3
"""Resolve the existing combined sample lines; no server or traffic is started."""
import hashlib
import json
import pathlib
import subprocess as sp
import sys

P = pathlib.Path
product, retained, output = [P(x).resolve() for x in sys.argv[1:]]
output.mkdir(exist_ok=False)
digest = lambda p: hashlib.sha256(p.read_bytes()).hexdigest()
expected = {
    'get': '1ffd20743a015d17f7e79f8e452d35fc03dd8e55c6d92b38ad1ae92e0a94edfc',
    'set': 'd383cbefaaa65eaf1cbf6d111fc229087da27da56dbdd7f372ba0b767039630d',
    'mget': '55659f68120348d6f98ea7a3502daa1c610dc3b21ecb33fc0452c6e2d295fc8b',
    'mix': 'fad700f5ed4f393a0ebfcb34bf3b915987890f19ed6f050cd3b99324a1636abe',
}
receipt = {'scope': 'Offline decoding of run49097718325 only; no new traffic or timing evidence.',
           'controller_sha256': digest(P(__file__)), 'reports': []}
try:
    manifest = json.loads((product/'manifest.json').read_text())
    original = json.loads((retained/'receipt.json').read_text())
    assert manifest['complete'] and original['complete']
    assert manifest['source']['commit'] == '6e3e7b702e1b67314ed31a56c7298ca3f620c8f1'
    assert manifest['binaries']['server']['sha256'] == original['server']['sha256']
    assert digest(product/'server') == original['server']['sha256']
    assert all(x['complete'] for x in original['runs'])
    perf = sorted(P('/usr/lib/linux-tools').glob('*/perf'))[-1]
    receipt['perf_version'] = sp.check_output([str(perf), '--version'], text=True).strip()
    receipt['product'] = manifest['source']
    receipt['server'] = original['server']
    sp.run([str(perf), 'buildid-cache', '-a', str(product/'server')], check=True)
    for op, sha in expected.items():
        data = retained/(op+'.data')
        assert digest(data) == sha
        ids = sp.check_output([str(perf), 'buildid-list', '-i', str(data)], text=True)
        assert original['server']['build_id'][0] in ids
        (output/(op+'-buildids.txt')).write_text(ids)
        row = {'operation': op, 'sample_sha256': sha, 'reports': {}}
        receipt['reports'].append(row)
        # Source-line grouping resolves the large wrapper's own sampled work.
        # Inline and kernel limitations remain visible; no causal subtraction.
        for name, sort in [('lines', 'dso,symbol,srcline'), ('symbols', 'dso,symbol')]:
            path = output/(op+'-'+name+'.txt')
            command = [str(perf), 'report', '--stdio', '--no-children',
                       '--show-nr-samples', '--percent-limit', '0.2',
                       '--sort', sort, '--call-graph', 'none', '-i', str(data)]
            with path.open('w') as out, (output/(op+'-'+name+'-stderr.txt')).open('w') as err:
                sp.run(command, stdout=out, stderr=err, check=True)
            row['reports'][name] = {'sha256': digest(path), 'command': command}
    receipt['complete'] = True
except BaseException as error:
    receipt.update(complete=False, error=repr(error))
    raise
finally:
    (output/'receipt.json').write_text(json.dumps(receipt, indent=2, sort_keys=True)+'\n')
