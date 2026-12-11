#!/usr/bin/env python3
"""Inventory original ZIP bytes and unpack analysis inputs, retaining raw ZIP."""
import argparse
import hashlib
import json
from pathlib import Path, PurePosixPath
import stat
import zipfile


def sha(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def main():
    p = argparse.ArgumentParser()
    p.add_argument('archive', type=Path)
    p.add_argument('output', type=Path)
    p.add_argument('--max-extracted-mib', type=int, default=220)
    a = p.parse_args()
    a.output.mkdir(parents=True, exist_ok=False)
    inventory = {'archive': str(a.archive.resolve()), 'sha256': sha(a.archive),
                 'bytes': a.archive.stat().st_size, 'members': []}
    used, limit, seen = 0, a.max_extracted_mib * 1024**2, set()
    with zipfile.ZipFile(a.archive) as z:
        for info in z.infolist():
            name = PurePosixPath(info.filename)
            if name.is_absolute() or '..' in name.parts or '\\' in info.filename:
                raise ValueError('unsafe ZIP path: ' + info.filename)
            if info.filename in seen:
                raise ValueError('duplicate ZIP member: ' + info.filename)
            seen.add(info.filename)
            if info.is_dir():
                continue
            if stat.S_ISLNK(info.external_attr >> 16):
                raise ValueError('unexpected symlink: ' + info.filename)
            h = hashlib.sha256()
            data = bytearray()
            keep = (name.suffix in {'.json', '.jsonl', '.log', '.stdout', '.stderr',
                                    '.toml', '.txt', '.rs', '.py', '.yml', '.md'}
                    or 'hist' in name.parts)
            keep = keep and info.file_size <= 32*1024**2 and used + info.file_size <= limit
            with z.open(info) as stream:
                while block := stream.read(1024**2):
                    h.update(block)
                    if keep:
                        data.extend(block)
            row = {'path': info.filename, 'bytes': info.file_size, 'sha256': h.hexdigest(),
                   'crc32': f'{info.CRC:08x}', 'extracted_for_analysis': keep}
            inventory['members'].append(row)
            if keep:
                target = a.output.joinpath(*name.parts)
                target.parent.mkdir(parents=True, exist_ok=True)
                target.write_bytes(data)
                used += len(data)
    inventory['extracted_bytes'] = used
    inventory['total_uncompressed_bytes'] = sum(r['bytes'] for r in inventory['members'])
    (a.output / 'artifact-inventory.json').write_text(json.dumps(inventory, indent=2)+'\n')
    print(json.dumps({k: v for k,v in inventory.items() if k != 'members'}))


if __name__ == '__main__':
    main()
