#!/usr/bin/env python3
"""Check the durable subset only. Never extract or execute ZIP members."""
from pathlib import Path
import hashlib
import json
import zipfile

root = Path(__file__).resolve().parent
files = json.loads((root / 'file-manifest.json').read_text())
for name, receipt in files.items():
    path = root / name
    assert path.stat().st_size == receipt['bytes'], name
    with path.open('rb') as stream:
        assert hashlib.file_digest(stream, 'sha256').hexdigest() == receipt['sha256'], name
derivation = json.loads((root / 'manifests/derivation.json').read_text())
checked = {}
for label, relative in [('semantic', 'artifacts/semantic-original.zip'),
                        ('cluster', 'artifacts/cluster-nonelf-members.zip')]:
    original = json.loads((root / f'manifests/{label}-original-artifact-members.json').read_text())
    omitted = {row['name'] for row in derivation['omitted_elf_members']} if label == 'cluster' else set()
    with zipfile.ZipFile(root / relative) as archive:
        assert set(archive.namelist()) == set(original['members']) - omitted
        assert len(archive.namelist()) == len(set(archive.namelist()))
        for info in archive.infolist():
            receipt = original['members'][info.filename]
            assert info.file_size == receipt['bytes']
            with archive.open(info) as stream:
                assert hashlib.file_digest(stream, 'sha256').hexdigest() == receipt['sha256']
    checked[label] = len(original['members']) - len(omitted)
print(json.dumps({'passed': True, 'file_receipts': len(files), 'retained_members_verified': checked,
                  'excluded_ELFs_rehashed_from_package': False, 'product_execution': False}))
