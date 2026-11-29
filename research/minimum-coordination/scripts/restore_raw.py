#!/usr/bin/env python3
"""Restore exactly hashed child stdout from the compact lossless archive."""
from pathlib import Path
import gzip
import hashlib
import json
import lzma

root = Path(__file__).resolve().parents[1] / 'results/campaign'
records = [json.loads(line) for line in (root / 'runs.jsonl').read_text().splitlines()]
packing = json.loads((root / 'PACKING.json').read_text())
archive = root / packing['archive']
assert hashlib.sha256(archive.read_bytes()).hexdigest() == packing['archive_sha256']
restored = 0
with lzma.open(archive, 'rb') as stream:
    for record in records:
        raw = stream.readline()
        assert hashlib.sha256(raw).hexdigest() == record['stdout_sha256']
        path = root / record['stdout']
        path.parent.mkdir(exist_ok=True)
        if path.exists():
            assert gzip.decompress(path.read_bytes()) == raw
        else:
            path.write_bytes(gzip.compress(raw, mtime=0))
        restored += 1
    assert stream.read(1) == b''
assert restored == packing['stdout_count']
print(f'{restored} exact stdout records verified/restored; no measurements rerun')
