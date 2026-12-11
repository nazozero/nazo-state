#!/usr/bin/env python3
"""Pack exact completed evidence without exposing raw logs to source rewriting."""
from datetime import datetime, timezone
from pathlib import Path
import hashlib
import io
import json
import tarfile

ROOT = Path('/workspace/scratch/1eb3a89e1b7b')
DEST = ROOT / 'nazo-state-d-results/research/pr158-session-d/continuation-20261211/completed-evidence'
LIMIT = 5 * 1024 * 1024


def sha(data):
    return hashlib.sha256(data).hexdigest()


def main():
    plan = json.loads((ROOT / 'continuation-archive-preparation/completed-evidence-plan.json').read_text())
    for item in plan['files']:
        raw = (ROOT / item['source']).read_bytes()
        assert len(raw) == item['bytes'] and sha(raw) == item['sha256'], item['source']
    paths = json.loads((ROOT / 'completed-evidence-input-paths.json').read_text())
    assert len(paths) == len(set(paths)) and not DEST.exists()
    archive = ROOT / 'completed-evidence-originals.tar.xz'
    assert not archive.exists()
    files = []
    with tarfile.open(archive, 'w:xz', preset=1) as stream:
        for relative in paths:
            path = ROOT / relative
            assert path.is_file() and not path.is_symlink()
            raw = path.read_bytes()
            info = tarfile.TarInfo(relative)
            info.size, info.mode, info.mtime = len(raw), 0o644, 0
            stream.addfile(info, io.BytesIO(raw))
            files.append({'path': relative, 'bytes': len(raw), 'sha256': sha(raw)})
    DEST.mkdir()
    parts = []
    total = hashlib.sha256()
    with archive.open('rb') as stream:
        while raw := stream.read(LIMIT):
            name = f'evidence.tar.xz.part{len(parts):02d}'
            (DEST / name).write_bytes(raw)
            total.update(raw)
            parts.append({'path': name, 'bytes': len(raw), 'sha256': sha(raw)})
    manifest = {'schema': 'pr158.session-d.completed-archive.v1',
                'created_at': datetime.now(timezone.utc).isoformat(),
                'historical_results_parent': 'be24361ab2e28806f0534a0296d43731c910f6df',
                'max_part_bytes': LIMIT, 'parts': parts,
                'archive_bytes': archive.stat().st_size,
                'archive_sha256': total.hexdigest(), 'files': files,
                'source_bytes': sum(row['bytes'] for row in files),
                'original_raw_zips_unchanged': True,
                'storage_decision': 'Exact source files are contained in one lossless tar.xz, split into bounded parts. Raw logs retain trailing whitespace and original newlines. The earlier direct-parts proposal is preserved as preparation history.'}
    (DEST / 'manifest.json').write_text(json.dumps(manifest, indent=2) + '\n')
    print(json.dumps({'files': len(files), 'source_bytes': manifest['source_bytes'],
                      'archive_bytes': manifest['archive_bytes'], 'parts': len(parts),
                      'archive_sha256': manifest['archive_sha256']}))


if __name__ == '__main__':
    main()
