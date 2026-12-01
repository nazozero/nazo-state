#!/usr/bin/env python3
"""Verify measured source snapshots, ELF identities, and official Kevy crate against build receipts."""
import argparse
import hashlib
import json
import subprocess
import tomllib
from pathlib import Path


def digest(file):
    with file.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


parser = argparse.ArgumentParser(description=__doc__)
for label in ['base', 'g1', 'g2', 'kevy']:
    parser.add_argument('--' + label, required=True, type=Path)
args = parser.parse_args()
study = Path(__file__).resolve().parent
all_sources = {}
for name, folder, engine in [('g1',study,args.g1), ('g2',study/'scalar',args.g2)]:
    build = json.loads((folder/'public-build.json').read_text())
    plan = json.loads((folder/'public/plan.json').read_text())
    for variant, checkout in [('base',args.base),('candidate',engine)]:
        expected = build['variants'][variant]
        file_list = subprocess.check_output(['git','-C',str(checkout),'ls-files','src','acceptance','Cargo.toml','Cargo.lock','rust-toolchain.toml'],text=True).splitlines()
        file_list = sorted(file_list, key=str.encode)
        files = {file:digest(checkout/file) for file in file_list}
        total = hashlib.sha256(''.join(f'{value}  {file}\n' for file,value in files.items()).encode()).hexdigest()
        assert len(file_list)==expected['files'] and total==expected['source_sha256']
        for file, prop in [('Cargo.toml','root_manifest'),('Cargo.lock','root_lock'),('acceptance/Cargo.lock','acceptance_lock'),('src/store.rs','store_rs_sha256')]:
            assert files[file]==expected[prop]
        target = plan['binaries'][variant]
        assert digest(Path(target['path'])) == expected['elf_sha256'] == target['sha256']
        all_sources[f'{name}/{variant}'] = dict(files=len(files), sha256=total, elf=expected['elf_sha256'])
    lock = tomllib.loads((args.base/'acceptance/Cargo.lock').read_text())
    dep, = [p for p in lock['package'] if p['name']=='kevy-embedded']
    assert dep['version']=='7.0.0' and dep['checksum']==digest(args.kevy)==build['kevy_official_crate_sha256_verified']
receipt = {'verified_sources':all_sources,'kevy_7.0.0_crate_sha256':digest(args.kevy),'script_sha256':digest(Path(__file__))}
(study/'independent-sources.json').write_text(json.dumps(receipt,indent=2)+'\n')
