#!/usr/bin/env python3
"""Audit service Cargo.lock archives and extracted sources using F's algorithm."""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tarfile
import tomllib

root=Path.cwd()
sha=lambda p:hashlib.file_digest(p.open('rb'),'sha256').hexdigest()
result={}
for arm,man in [('candidate','repo/Cargo.toml'),('baseline','base/research/75-service/Cargo.toml')]:
    manifest=root/man
    lock=manifest.with_name('Cargo.lock')
    cmd=['cargo','+1.100.0','metadata','--locked','--offline','--format-version','1','--manifest-path',str(manifest)]
    metadata=json.loads(subprocess.check_output(cmd,text=True))
    candidates={(p['name'],p['version']):p for p in tomllib.loads(lock.read_text())['package']}
    packages={}
    for package in metadata['packages']:
        if not str(package.get('source') or '').startswith('registry+'):
            continue
        base=Path(package['manifest_path']).parent
        expected=candidates[package['name'],package['version']]['checksum']
        archive=base.parents[2]/'cache'/base.parent.name/(base.name+'.crate')
        assert sha(archive)==expected,(arm,base)
        with tarfile.open(archive,'r:gz') as archive_file:
            files={}
            for entry in archive_file:
                if entry.isfile():
                    relative=Path(entry.name).relative_to(base.name)
                    digest=hashlib.sha256(archive_file.extractfile(entry).read()).hexdigest()
                    assert sha(base/relative)==digest,(arm,relative)
                    files[str(relative)]=digest
        actual={str(x.relative_to(base)) for x in base.rglob('*') if x.is_file()}
        assert not actual-set(files)-{'.cargo-ok','.cargo-checksum.json'},(arm,base)
        packages[base.name]=dict(archive_sha256=expected,files=len(files),
                                 source_map_sha256=hashlib.sha256(json.dumps(files,sort_keys=True).encode()).hexdigest())
    parent_paths=[manifest.parent,*manifest.parents]
    locations=[p/'.cargo'/n for p in parent_paths for n in ('config','config.toml')]
    locations.extend(Path(os.environ['CARGO_HOME'])/n for n in ('config','config.toml'))
    result[arm]=dict(metadata_argv=cmd,cargo_lock_sha256=sha(lock),packages=packages,
                     existing_cargo_configs=sorted({str(p) for p in locations if p.exists()}))
print(json.dumps(result,indent=2))
