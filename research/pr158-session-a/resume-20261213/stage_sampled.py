#!/usr/bin/env python3
"""Verify sampled drivers against their unchanged default product artifacts."""
import hashlib
import json
import pathlib
import sys

P = pathlib.Path
root = P(sys.argv[1]).resolve()
harness = P(__file__).resolve().parent

def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()

for role in ('parent', 'candidate'):
    original = root/role
    target = root/'measured'/role
    direct = json.loads((original/'manifest.json').read_text())
    if 'measurement_driver' in direct:
        assert direct['complete']
        assert direct['measurement_driver']['source_sha256'] == digest(harness/'embedded-sampled.rs')
        target.mkdir()
        (target/'manifest.json').symlink_to(original/'manifest.json')
        for name, item in direct['binaries'].items():
            assert digest(original/name) == item['sha256'], (role, name)
            (target/name).symlink_to(original/name)
            (target/name).chmod(0o755)
        print(role, direct['source']['commit'])
        continue
    manifest = json.loads((target/'manifest.json').read_text())
    receipt = manifest['measurement_driver_relink']
    assert receipt['original_manifest_sha256'] == digest(original/'manifest.json')
    assert receipt['source_sha256'] == digest(harness/'embedded-sampled.rs')
    for name in ('server', 'tcp-client'):
        (target/name).symlink_to(original/name)
    for name, item in manifest['binaries'].items():
        assert digest(target/name) == item['sha256'], (role, name)
        (target/name).chmod(0o755)
    print(role, manifest['source']['commit'])
