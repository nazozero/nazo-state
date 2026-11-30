#!/usr/bin/env python3
"""Verify frozen inputs and active registry bytes without hiding research additions."""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tarfile
import tomllib

ROOT = Path(__file__).resolve().parents[2]
CANDIDATE = 'af3f425c13d345e168eddb91dec60ee53baee237'

def sha(data):
    return hashlib.sha256(data).hexdigest()

def main():
    os.chdir(ROOT)
    frozen = json.loads(subprocess.check_output(['git','show',CANDIDATE+':docs/convergence/source-manifest.json']))
    failures = []
    for rel, expected in frozen['files'].items():
        p = ROOT / rel
        actual = {'sha256':sha(p.read_bytes()),'bytes':p.stat().st_size}
        if actual != expected:
            failures.append({'path':rel,'expected':expected,'actual':actual})
    cargo_home = Path(os.environ['CARGO_HOME'])
    registry = cargo_home/'registry/src/index.crates.io-1949cf8c6b5b557f'
    cache = cargo_home/'registry/cache'/registry.name
    active = subprocess.check_output(['cargo','+1.100.0','tree','--manifest-path','acceptance/Cargo.toml',
          '--locked','--offline','--target','x86_64-unknown-linux-gnu','--prefix','none',
          '-e','normal,build','-f','{p}'],text=True)
    used = {tuple(line.split()[:2]) for line in active.splitlines()}
    checks, skipped = [], []
    for p in tomllib.loads((ROOT/'acceptance/Cargo.lock').read_text())['package']:
        if not p.get('source','').startswith('registry'):
            continue
        name = f"{p['name']}-{p['version']}"
        if (p['name'],'v'+p['version']) not in used:
            skipped.append(name)
            continue
        crate = cache/(name+'.crate')
        assert sha(crate.read_bytes()) == p['checksum'], name
        n = 0
        with tarfile.open(crate,'r:*') as archive:
            for member in archive.getmembers():
                if not member.isfile():
                    continue
                raw = archive.extractfile(member).read()
                local = registry/member.name
                n += 1
                if not local.exists() or local.read_bytes() != raw:
                    failures.append({'crate':name,'path':member.name})
        checks.append({'crate':name,'package_sha256':p['checksum'],'files_verified':n})
    build = Path(os.environ.get('READ_BUILD_DIR',str(ROOT.parent/'build')))
    result = {'candidate':CANDIDATE,'compiler':subprocess.check_output(['rustc','+1.100.0','-Vv'],text=True),
              'frozen_manifest_files_verified':len(frozen['files']),
              'manifest_scope':'107 original inputs verified; new research is additional and separately inventoried',
              'crates':checks,'not_in_target_dependency_tree':skipped,'failures':failures,'binary':{}}
    for name in ['acceptance-closed','acceptance-observer','read-path-counts','nazo-prepared-lifecycle']:
        p = build/'release'/name
        if p.exists():
            result['binary'][name] = {'sha256':sha(p.read_bytes()),'bytes':p.stat().st_size}
    out = Path(__file__).resolve().parent/'evidence/build-receipt.json'
    out.write_text(json.dumps(result,indent=2)+'\n')
    print(json.dumps({'frozen_inputs':len(frozen['files']),'active_registry_packages':len(checks),
                      'failures':failures,'binary':result['binary']},indent=2))
    assert not failures

if __name__ == '__main__':
    main()
