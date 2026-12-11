#!/usr/bin/env python3
"""Verify the exact retained semantic evidence without executing archive code."""
from pathlib import Path
import hashlib
import json
import zipfile
root=Path(__file__).resolve().parent
assert not __import__('sys').flags.optimize
files=json.loads((root/'file-manifest.json').read_text())
for name, receipt in files.items():
    path=root/name
    assert path.stat().st_size==receipt['bytes'], name
    with path.open('rb') as stream:
        assert hashlib.file_digest(stream,'sha256').hexdigest()==receipt['sha256'], name
inspection=json.loads((root/'semantic-artifact-inspection.json').read_text())
with zipfile.ZipFile(root/'cosine-inplace-semantics-48802012398.zip') as archive:
    assert len(archive.namelist())==len(set(archive.namelist()))==45
    assert set(archive.namelist())==set(inspection['members'])
    for info in archive.infolist():
        assert info.file_size==inspection['members'][info.filename]['bytes']
        with archive.open(info) as stream:
            assert hashlib.file_digest(stream,'sha256').hexdigest()==inspection['members'][info.filename]['sha256']
print(json.dumps({'passed':True,'file_receipts':len(files),'archive_members_rehashed':45,'excluded_test_ELFs_rehashed':0,'product_execution':False}))
