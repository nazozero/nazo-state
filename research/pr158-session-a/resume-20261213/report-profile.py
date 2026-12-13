#!/usr/bin/env python3
"""Decode retained CPU samples; never executes a product or a benchmark."""
import hashlib
import json
import pathlib
import subprocess as sp
import sys

P = pathlib.Path
inputs, retained, output = map(lambda x: P(x).resolve(), sys.argv[1:])
output.mkdir(exist_ok=False)
digest = lambda p: hashlib.sha256(p.read_bytes()).hexdigest()
expected = {
    'main-get': '5b2db5cd0ea044a5f416c21c0da455ec09b98c782176c1826fb6cd5ded2adc61',
    'candidate-set': '5bbcf1d0b09a0f87a836e06f445160232738cca47a44d92dc16cae42484a8f87',
    'candidate-mget': '361b49819fc1c37f93f46b621df93ab2e77380ccd1aefc01d341952f027f95b8',
    'candidate-mix': '9dd5fb7f9262169b449d71a48796db7a3756088f9ca3966bd32d3ffcb344dff9',
}
receipt = {'scope': 'Offline decoding only. Original failed receipts remain authoritative; no traffic rerun or timing claim.',
           'controller_sha256': digest(P(__file__)), 'reports': []}
try:
    perf = sorted(P('/usr/lib/linux-tools').glob('*/perf'))[-1]
    receipt['perf_version'] = sp.check_output([str(perf), '--version'], text=True).strip()
    for role, operations in [('main', ['get']), ('candidate', ['get', 'set', 'mget', 'mix'])]:
        product = inputs/role
        manifest = json.loads((product/'manifest.json').read_text())
        assert manifest['complete']
        assert digest(product/'server') == manifest['binaries']['server']['sha256']
        sp.run([str(perf), 'buildid-cache', '-a', str(product/'server')], check=True)
        for op in operations:
            original_get = role == 'candidate' and op == 'get'
            directory = product/'profile' if original_get else retained/('profile-'+role)/'profile'
            data = directory/(op+'.data')
            original = json.loads((directory/'receipt.json').read_text())
            name = role+'-'+op
            sample_hash = digest(data)
            if name in expected:
                assert sample_hash == expected[name]
            assert original['server']['sha256'] == manifest['binaries']['server']['sha256']
            row = {'name': name, 'sample_sha256': sample_hash,
                   'source': manifest['source']['commit'], 'elf': manifest['binaries']['server'],
                   'original_receipt_sha256': digest(directory/'receipt.json'),
                   'original_receipt_complete': original['complete'], 'reports': {}}
            receipt['reports'].append(row)
            ids = sp.check_output([str(perf), 'buildid-list', '-i', str(data)], text=True)
            assert manifest['binaries']['server']['build_id'][0] in ids
            (output/(name+'-buildids.txt')).write_text(ids)
            for mode, flag in [('self', '--no-children'), ('inclusive', '--children')]:
                path = output/(name+'-'+mode+'.txt')
                command = [str(perf), 'report', '--stdio', flag, '--show-nr-samples',
                           '--percent-limit', '0.5', '--sort', 'dso,symbol',
                           '--call-graph', 'none', '-i', str(data)]
                with path.open('w') as out, (output/(name+'-'+mode+'-stderr.txt')).open('w') as err:
                    sp.run(command, stdout=out, stderr=err, check=True)
                row['reports'][mode] = {'sha256': digest(path), 'command': command}
    receipt['complete'] = True
except BaseException as error:
    receipt.update(complete=False, error=repr(error))
    raise
finally:
    (output/'receipt.json').write_text(json.dumps(receipt, indent=2, sort_keys=True)+'\n')
