#!/usr/bin/env python3
"""Restore and verify the original ZIP; never extract or execute its members."""
import argparse
import hashlib
import json
import lzma
from pathlib import Path
import zipfile

def sha(data):
    return hashlib.sha256(data).hexdigest()

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    root = Path(__file__).resolve().parent
    manifest = json.loads((root/'artifact-manifest.json').read_text())
    args.output.mkdir(parents=True, exist_ok=False)
    archive = args.output/'session-c-framing-48791883188.zip'
    with archive.open('wb') as handle:
        for part in manifest['archive']['parts']:
            raw = (root/part['file']).read_bytes()
            assert len(raw) == part['bytes'] and sha(raw) == part['sha256'], part['file']
            handle.write(raw)
    raw = archive.read_bytes()
    assert len(raw) == manifest['archive']['bytes'] and sha(raw) == manifest['archive']['sha256']
    for record in manifest['derived_files']:
        raw = (root/record['file']).read_bytes()
        assert len(raw) == record['bytes'] and sha(raw) == record['sha256'], record['file']
        if 'decoded_sha256' in record:
            decoded = lzma.decompress(raw)
            assert len(decoded) == record['decoded_bytes'] and sha(decoded) == record['decoded_sha256']
    members = json.loads(lzma.decompress((root/'archive-members.json.xz').read_bytes()))
    with zipfile.ZipFile(archive) as z:
        assert z.testzip() is None
        assert z.namelist() == [item['name'] for item in members]
        for item in members:
            info = z.getinfo(item['name'])
            assert info.file_size == item['bytes'] and f'{info.CRC:08x}' == item['crc32']
            assert sha(z.read(info)) == item['sha256'], item['name']
    print(json.dumps({'archive': str(archive), 'bytes': archive.stat().st_size,
        'sha256': manifest['archive']['sha256'], 'members': len(members), 'verified': True}))

if __name__ == '__main__':
    main()
