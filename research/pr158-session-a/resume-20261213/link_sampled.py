#!/usr/bin/env python3
"""Retain the default product, link only a corrected latency measurement driver."""
import hashlib
import json
import pathlib
import shutil
import subprocess as sp
import sys

P = pathlib.Path
root = P(sys.argv[1]).resolve()
harness = P(__file__).resolve().parent
dest = root/'measured'
dest.mkdir(exist_ok=True)
rustc = sp.check_output(['rustc', '-vV'], text=True)
assert 'rustc 1.100.0 ' in rustc
flags = ['rustc', '--edition=2024', '-C', 'opt-level=3', '-C', 'codegen-units=1',
         '-C', 'lto=thin', '-C', 'debuginfo=1']

def digest(p):
    return hashlib.sha256(p.read_bytes()).hexdigest()

for role in sys.argv[2:] or ('main', 'parent', 'candidate'):
    assert role in ('main', 'parent', 'candidate')
    source = root/role
    out = dest/role
    out.mkdir()
    original = source/'manifest.json'
    manifest = json.loads(original.read_text())
    assert manifest['complete']
    for name, receipt in manifest['binaries'].items():
        assert digest(source/name) == receipt['sha256']
    inputs = source/'link-inputs'
    for name, receipt in manifest['retained_link_inputs'].items():
        assert digest(inputs/name) == receipt['sha256']
    for name in ('server', 'tcp-client'):
        (out/name).symlink_to(source/name)
    relink = {'original_manifest_sha256': digest(original), 'rustc': rustc,
              'source_sha256': digest(harness/'embedded-sampled.rs'),
              'reason': 'P99 of sampled complete public API calls, not batches of 16.', 'commands': {}}
    for mode in ('native', 'commands'):
        if mode == 'commands' and role == 'main':
            continue
        core = list(inputs.glob('libnazo_state-*.rlib'))
        assert len(core) == 1, core
        cmd = flags + [str(harness/'embedded-sampled.rs'), '-L', 'dependency='+str(inputs),
                       '--extern', 'nazo_state='+str(core[0])]
        if mode == 'native':
            cmd += ['--cfg', 'native_only']
        else:
            server = list(inputs.glob('libnazo_state_server-*.rlib'))
            assert len(server) == 1, server
            cmd += ['--extern', 'nazo_state_server='+str(server[0])]
        path = out/('embedded-'+mode)
        cmd += ['-o', str(path)]
        with (out/(mode+'-link.log')).open('w') as log:
            sp.run(cmd, stdout=log, stderr=log, check=True)
        manifest['binaries'][path.name] = {'sha256': digest(path), 'bytes': path.stat().st_size}
        relink['commands'][mode] = cmd
    manifest['measurement_driver_relink'] = relink
    (out/'manifest.json').write_text(json.dumps(manifest, indent=2, sort_keys=True)+'\n')
    print(json.dumps({'role': role, 'binaries': manifest['binaries']}), flush=True)
