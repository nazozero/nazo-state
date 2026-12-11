#!/usr/bin/env python3
"""Verify or restore byte-identical original GitHub experiment ZIPs."""
import argparse
import hashlib
import json
from pathlib import Path


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', type=Path, help='Write verified originals into this directory; omit to verify only')
    args = parser.parse_args()
    base = Path(__file__).resolve().parent
    index = json.loads((base / 'bridge-evidence-index.json').read_text())
    receipts = []
    for name, artifact in sorted(index['artifacts'].items()):
        whole = hashlib.sha256()
        total = 0
        parts = []
        for item in artifact['parts']:
            path = base / item['path']
            data = path.read_bytes()
            if len(data) != item['bytes'] or hashlib.sha256(data).hexdigest() != item['sha256']:
                raise ValueError(f'invalid evidence part: {path}')
            whole.update(data)
            total += len(data)
            parts.append(path)
        if total != artifact['bytes'] or whole.hexdigest() != artifact['sha256']:
            raise ValueError(f'original artifact identity does not match: {name}')
        if args.output:
            args.output.mkdir(parents=True, exist_ok=True)
            target = args.output / artifact['original_filename']
            if target.exists():
                existing = target.read_bytes()
                if len(existing) != total or hashlib.sha256(existing).hexdigest() != whole.hexdigest():
                    raise FileExistsError(f'refusing to replace a different file: {target}')
            else:
                with target.open('xb') as output:
                    for part in parts:
                        output.write(part.read_bytes())
                written = target.read_bytes()
                if len(written) != total or hashlib.sha256(written).hexdigest() != whole.hexdigest():
                    raise ValueError(f'written artifact identity does not match: {target}')
        receipts.append({'artifact': name, 'bytes': total, 'sha256': whole.hexdigest(), 'parts': len(parts)})
    print(json.dumps({'verified': True, 'artifacts': receipts}, indent=2))


if __name__ == '__main__':
    main()
