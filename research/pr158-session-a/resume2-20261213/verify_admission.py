#!/usr/bin/env python3
"""Verify retained receipts and replay all admission reports; no workload runs."""
import gzip
import hashlib
import json
from pathlib import Path, PurePosixPath
import subprocess
import sys
import tempfile
import zipfile

HERE = Path(__file__).resolve().parent
DATA = HERE / 'admission-evidence'


def digest(data):
    return hashlib.sha256(data).hexdigest()


def main():
    receipt = json.loads((DATA / 'receipt.json').read_text())
    for name, expected in receipt['files'].items():
        data = (DATA / name).read_bytes()
        assert len(data) == expected['bytes']
        assert digest(data) == expected['sha256'], name
    manifest = json.loads(gzip.decompress((DATA / 'build-manifest.json.gz').read_bytes()))
    assert manifest['source'] == receipt['candidate']
    assert manifest['binaries'] == receipt['binaries']
    assert manifest['complete'] and manifest['build_exit'] == 0
    count = 0
    with tempfile.TemporaryDirectory() as temporary:
        for name in ['tcp', 'commands', 'resource']:
            output = Path(temporary) / name
            with zipfile.ZipFile(DATA / f'{name}.zip') as archive:
                assert all(not PurePosixPath(p).is_absolute()
                           and '..' not in PurePosixPath(p).parts
                           for p in archive.namelist())
                archive.extractall(output)
            if name == 'resource':
                resources = json.loads((output / 'receipt.json').read_text())
                assert resources['complete'] and len(resources['runs']) == 4
                assert all(r['complete'] and r['exit'] == 0 for r in resources['runs'])
                continue
            names = ['SUMMARY.md', 'summary.json', 'paired.csv']
            original = {n: (output / n).read_bytes() for n in names}
            summary = json.loads(original['summary.json'])
            assert digest((HERE / 'report.py').read_bytes()) == summary['reporter_sha256']
            subprocess.run([sys.executable, str(HERE / 'report.py'), str(output)], check=True)
            assert original == {n: (output / n).read_bytes() for n in names}
            count += summary['complete_windows']
    assert count == receipt['complete_windows'] == 372
    print(json.dumps({'replayed_windows': count, 'resource_processes': 4,
                      'new_measurements': 0, 'decision': receipt['decision'],
                      'elf_check': 'streamed hashes in receipt; large producer ZIP not re-read here'}))


if __name__ == '__main__':
    main()
