#!/usr/bin/env python3
"""Verify every part and original file; optionally restore into a new folder."""
from pathlib import Path, PurePosixPath
import argparse
import hashlib
import io
import json
import tarfile


def sha(raw):
    return hashlib.sha256(raw).hexdigest()


def safe_path(name):
    path = PurePosixPath(name)
    assert path.parts and not path.is_absolute() and '..' not in path.parts
    assert str(path) == name
    return Path(*path.parts)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--restore', type=Path)
    args = parser.parse_args()
    root = Path(__file__).resolve().parent
    manifest = json.loads((root / 'manifest.json').read_text())
    assert manifest['schema'] == 'pr158.session-d.completed-archive.v1'
    pieces, names = [], set()
    for part in manifest['parts']:
        assert part['path'] not in names
        names.add(part['path'])
        path = root / safe_path(part['path'])
        assert path.is_file() and not path.is_symlink()
        raw = path.read_bytes()
        assert len(raw) == part['bytes'] <= manifest['max_part_bytes'] == 5 * 1024 * 1024
        assert sha(raw) == part['sha256']
        pieces.append(raw)
    raw = b''.join(pieces)
    assert len(raw) == manifest['archive_bytes'] and sha(raw) == manifest['archive_sha256']
    expected = {item['path']: item for item in manifest['files']}
    assert len(expected) == len(manifest['files'])
    assert sum(item['bytes'] for item in expected.values()) == manifest['source_bytes']
    if args.restore:
        assert not args.restore.exists(), 'restore requires a new directory'
    with tarfile.open(fileobj=io.BytesIO(raw), mode='r:xz') as archive:
        members = archive.getmembers()
        assert len(members) == len(expected) and {m.name for m in members} == set(expected)
        for member in members:
            safe_path(member.name)
            assert member.isfile() and member.size == expected[member.name]['bytes']
            content = archive.extractfile(member).read()
            assert sha(content) == expected[member.name]['sha256']
        if args.restore:
            args.restore.mkdir(parents=True)
            for member in members:
                output = args.restore / safe_path(member.name)
                output.parent.mkdir(parents=True, exist_ok=True)
                with output.open('xb') as stream:
                    stream.write(archive.extractfile(member).read())
    print(json.dumps({'passed': True, 'parts': len(pieces), 'original_files': len(expected),
                      'original_bytes': manifest['source_bytes'],
                      'archive_sha256': manifest['archive_sha256'],
                      'restored': str(args.restore) if args.restore else None,
                      'product_executions': 0, 'zip_extractions': 0}))


if __name__ == '__main__':
    main()
