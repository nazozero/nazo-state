#!/usr/bin/env python3
"""Verify lossless D continuation evidence; optionally restore original files.

This helper never executes a product, compiler, benchmark or audit script.
"""
import argparse
import hashlib
import io
import json
from pathlib import Path, PurePosixPath
import tarfile
import zipfile


def sha(data):
    return hashlib.sha256(data).hexdigest()


def safe_name(name):
    path = PurePosixPath(name)
    if path.is_absolute() or not path.parts or any(p in ('', '.', '..') for p in path.parts):
        raise ValueError(f'unsafe member name: {name}')
    return path


def write_exact(root, name, data):
    path = root.joinpath(*safe_name(name).parts)
    path.parent.mkdir(parents=True, exist_ok=True)
    if path.exists():
        if not path.is_file() or path.is_symlink() or path.read_bytes() != data:
            raise FileExistsError(f'refusing to replace different existing file: {path}')
    else:
        with path.open('xb') as output:
            output.write(data)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', type=Path, help='Restore into this directory; omit for verification only')
    parser.add_argument('--expand-originals', action='store_true', help='Also restore ZIP contents at the archived audit scripts expected relative paths')
    args = parser.parse_args()
    if args.expand_originals and args.output is None:
        parser.error('--expand-originals requires --output')
    base = Path(__file__).resolve().parent
    index = json.loads((base / 'evidence-index.json').read_text())
    receipts = []
    for package, description in sorted(index['packages'].items()):
        archive = base / description['path']
        raw = archive.read_bytes()
        if len(raw) != description['bytes'] or sha(raw) != description['sha256']:
            raise ValueError(f'package identity mismatch: {archive}')
        with tarfile.open(fileobj=io.BytesIO(raw), mode='r:xz') as source:
            members = source.getmembers()
            names = [m.name for m in members]
            if len(names) != len(set(names)) or len(names) != description['members_including_manifest']:
                raise ValueError(f'package inventory count mismatch: {package}')
            for member in members:
                safe_name(member.name)
                if not member.isfile():
                    raise ValueError(f'non-regular archive member: {member.name}')
            manifest_data = source.extractfile('MANIFEST.json').read()
            if sha(manifest_data) != description['manifest_sha256']:
                raise ValueError(f'package manifest mismatch: {package}')
            manifest = json.loads(manifest_data)
            if set(manifest['members']) != set(names) - {'MANIFEST.json'}:
                raise ValueError(f'package member coverage mismatch: {package}')
            for name, expected in manifest['members'].items():
                data = source.extractfile(name).read()
                if len(data) != expected['bytes'] or sha(data) != expected['sha256']:
                    raise ValueError(f'package member mismatch: {name}')
                if name.endswith('.zip'):
                    with zipfile.ZipFile(io.BytesIO(data)) as original:
                        if original.testzip() is not None or len(original.namelist()) != len(set(original.namelist())):
                            raise ValueError(f'original ZIP CRC/duplicate failure: {name}')
                        if args.expand_originals:
                            destination = {'warm/raw.zip': 'warm/raw',
                                'mixed/eager-lua-mixed-embedded-evidence.zip': 'mixed/mixed',
                                'mixed/directory-sync-48789452465.zip': 'mixed/release-original'}[name]
                            for item in original.infolist():
                                safe_name(item.filename)
                                if not item.is_dir():
                                    write_exact(args.output / destination, item.filename, original.read(item))
                if args.output:
                    write_exact(args.output, name, data)
            if args.output:
                write_exact(args.output, package + '/archive-members.json', manifest_data)
            receipts.append({'package': package, 'verified': True, 'files': len(manifest['members']),
                             'bytes': len(raw), 'sha256': sha(raw)})
    print(json.dumps({'verified': True, 'restored': str(args.output) if args.output else None,
                      'expanded_originals': args.expand_originals, 'packages': receipts}, indent=2))


if __name__ == '__main__':
    main()
