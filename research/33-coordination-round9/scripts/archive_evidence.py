#!/usr/bin/env python3
"""Create or restore a deterministic, chunked, lossless P9 evidence package.

No measurements are launched. All compression, extraction and verification run
under the shared advisory timing flock, with the controller pinned to guest CPU 0.
"""
from __future__ import annotations

import argparse
import datetime
import fcntl
import hashlib
import json
import lzma
import os
from pathlib import Path, PurePosixPath
import platform
import shutil
import sys
import tarfile
import tempfile

HERE = Path(__file__).resolve().parents[1]
REPO = HERE.parents[1]
LOCK = Path('/tmp/nazo-state-round5-timing.lock')
MAX_CHUNK = 192 * 1024
MAX_MEMBER_MANIFEST = 180 * 1024
PREFIXES = ('results/formal', 'validation/admission', 'results/profiles', 'results/phases',
            'results/processed/summary.json', 'audit/elf',
            'audit/PREFIX_NUMERIC_REVIEW.json', 'audit/FINAL_NUMERIC_REVIEW.json')


def utc():
    return datetime.datetime.now(datetime.timezone.utc).isoformat()


def digest(path):
    h = hashlib.sha256()
    with Path(path).open('rb') as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b''):
            h.update(block)
    return h.hexdigest()


def write_json(path, value):
    raw = (json.dumps(value, indent=2, ensure_ascii=False) + '\n').encode()
    with Path(path).open('xb') as stream:
        stream.write(raw)
    return {'path': Path(path).name, 'bytes': len(raw), 'sha256': hashlib.sha256(raw).hexdigest()}


def relative_name(name):
    path = PurePosixPath(name)
    if not name or path.is_absolute() or '..' in path.parts or '.' in path.parts or '\\' in name:
        raise ValueError(f'unsafe relative member path: {name!r}')
    if str(path) != name:
        raise ValueError(f'non-canonical member path: {name!r}')
    return path


def collect_members(source):
    members = []
    counts = {}
    for prefix in PREFIXES:
        directory = source / prefix
        if directory.is_symlink() or not directory.exists():
            raise RuntimeError(f'missing or linked evidence source: {directory}')
        paths = [directory] if directory.is_file() else sorted(directory.rglob('*'))
        count = 0
        for path in paths:
            if path.is_symlink():
                raise RuntimeError(f'symlinks are not admitted: {path}')
            if not path.is_file():
                continue
            name = path.relative_to(source).as_posix()
            relative_name(name)
            with path.open('rb') as stream:
                if stream.read(4) == b'\x7fELF':
                    raise RuntimeError(f'ELF binaries are not admitted: {path}')
            members.append({'path': name, 'bytes': path.stat().st_size, 'sha256': digest(path)})
            count += 1
        counts[prefix] = count
    members.sort(key=lambda member: member['path'])
    if len({m['path'] for m in members}) != len(members):
        raise RuntimeError('duplicate evidence member paths')
    return members, counts


def formal_gate(source):
    plan = json.loads((source / 'PLAN.json').read_text())
    jobs = plan['jobs']
    if len(jobs) != 330:
        raise RuntimeError(f'expected 330 fixed formal jobs, found {len(jobs)}')
    files = sorted((source / 'results/formal').glob('*'))
    if len(files) != 990 or not all(path.is_file() for path in files):
        raise RuntimeError(f'formal evidence is not ready: {len(files)}/990 files')
    expected_paths = set()
    for job in jobs:
        stem = job['id']
        receipt_path = source / 'results/formal' / f'{stem}.receipt.json'
        receipt = json.loads(receipt_path.read_text())
        if receipt['job'] != job or receipt.get('status') != 'complete':
            raise RuntimeError(f'formal job not complete or mismatched: {stem}')
        expected_paths.update(f'{stem}.{suffix}' for suffix in ['receipt.json', 'stdout.gz', 'stderr.gz'])
    if {path.name for path in files} != expected_paths:
        raise RuntimeError('unexpected or missing formal files')
    return {'jobs': len(jobs), 'all_complete': True, 'files': len(files),
            'plan_sha256': digest(source / 'PLAN.json')}


def make_archive(source, members, archive):
    # A sorted PAX stream with normalized file metadata. No source mtime, uid,
    # owner names or permissions enter the archive; the original bytes are intact.
    with lzma.open(archive, 'wb', format=lzma.FORMAT_XZ, check=lzma.CHECK_CRC64, preset=6) as compressed:
        with tarfile.open(fileobj=compressed, mode='w|', format=tarfile.PAX_FORMAT) as tar:
            for member in members:
                info = tarfile.TarInfo(member['path'])
                info.size = member['bytes']
                info.mode = 0o644
                info.uid = info.gid = 0
                info.mtime = 0
                info.uname = info.gname = ''
                info.pax_headers = {}
                with (source / member['path']).open('rb') as stream:
                    tar.addfile(info, stream)


def split_archive(archive, package):
    chunks = []
    with archive.open('rb') as stream:
        index = 0
        while block := stream.read(MAX_CHUNK):
            name = f'archive.part-{index:03d}'
            path = package / name
            with path.open('xb') as out:
                out.write(block)
            chunks.append({'path': name, 'bytes': len(block), 'sha256': hashlib.sha256(block).hexdigest()})
            index += 1
    return chunks


def member_manifests(members, package):
    manifests = []
    batch = []
    def body(rows):
        return {'schema': 1, 'columns': ['path', 'bytes', 'sha256'], 'members': rows}
    for member in members:
        row = [member['path'], member['bytes'], member['sha256']]
        prospective = batch + [row]
        size = len((json.dumps(body(prospective), indent=2, ensure_ascii=False) + '\n').encode())
        if batch and size > MAX_MEMBER_MANIFEST:
            entry = write_json(package / f'members-{len(manifests):03d}.json', body(batch))
            entry['members'] = len(batch)
            manifests.append(entry)
            batch = [row]
        else:
            batch = prospective
    if batch:
        entry = write_json(package / f'members-{len(manifests):03d}.json', body(batch))
        entry['members'] = len(batch)
        manifests.append(entry)
    return manifests


def load_members(package, manifest):
    members = []
    for entry in manifest['member_manifests']:
        path = package / relative_name(entry['path'])
        if path.stat().st_size != entry['bytes'] or digest(path) != entry['sha256']:
            raise RuntimeError(f'member manifest checksum mismatch: {path}')
        data = json.loads(path.read_text())
        if data['columns'] != ['path', 'bytes', 'sha256'] or len(data['members']) != entry['members']:
            raise RuntimeError(f'member manifest schema/count mismatch: {path}')
        for name, size, sha in data['members']:
            relative_name(name)
            members.append({'path': name, 'bytes': size, 'sha256': sha})
    if len(members) != manifest['member_count'] or members != sorted(members, key=lambda m: m['path']):
        raise RuntimeError('member count/order mismatch')
    if len({m['path'] for m in members}) != len(members):
        raise RuntimeError('duplicate manifest member')
    return members


def restore_package(package, destination, against=None):
    if destination.exists():
        raise RuntimeError(f'restore destination must not exist: {destination}')
    manifest = json.loads((package / 'MANIFEST.json').read_text())
    members = load_members(package, manifest)
    lookup = {m['path']: m for m in members}
    destination.parent.mkdir(parents=True, exist_ok=True)
    destination.mkdir()
    with tempfile.TemporaryDirectory(prefix='nazo-p9-archive-replay-', dir=str(REPO.parent)) as temporary:
        archive = Path(temporary) / 'evidence.tar.xz'
        with archive.open('xb') as out:
            for index, chunk in enumerate(manifest['archive']['chunks']):
                if chunk['path'] != f'archive.part-{index:03d}' or chunk['bytes'] > MAX_CHUNK:
                    raise RuntimeError('invalid chunk order or size')
                path = package / relative_name(chunk['path'])
                raw = path.read_bytes()
                if len(raw) != chunk['bytes'] or hashlib.sha256(raw).hexdigest() != chunk['sha256']:
                    raise RuntimeError(f'archive chunk checksum mismatch: {path}')
                out.write(raw)
        if archive.stat().st_size != manifest['archive']['bytes'] or digest(archive) != manifest['archive']['sha256']:
            raise RuntimeError('whole archive checksum mismatch')
        seen = []
        with tarfile.open(archive, mode='r:xz') as tar:
            for info in tar:
                name = str(relative_name(info.name))
                if not info.isfile() or name not in lookup or name in seen:
                    raise RuntimeError(f'unexpected archive entry: {name}')
                expected = lookup[name]
                if info.size != expected['bytes']:
                    raise RuntimeError(f'archive entry size mismatch: {name}')
                target = destination / name
                target.parent.mkdir(parents=True, exist_ok=True)
                stream = tar.extractfile(info)
                if stream is None:
                    raise RuntimeError(f'cannot extract regular file: {name}')
                with stream, target.open('xb') as out:
                    shutil.copyfileobj(stream, out, length=1024 * 1024)
                if target.stat().st_size != expected['bytes'] or digest(target) != expected['sha256']:
                    raise RuntimeError(f'restored member checksum mismatch: {name}')
                if against is not None:
                    original = against / name
                    if original.stat().st_size != target.stat().st_size:
                        raise RuntimeError(f'original size changed: {name}')
                    # Actual byte comparisons, not merely a hash equivalence claim.
                    with original.open('rb') as left, target.open('rb') as right:
                        while True:
                            a = left.read(1024 * 1024)
                            b = right.read(1024 * 1024)
                            if a != b:
                                raise RuntimeError(f'original/restored bytes differ: {name}')
                            if not a:
                                break
                seen.append(name)
        if seen != [m['path'] for m in members]:
            raise RuntimeError('restored member order/set mismatch')
    return {'members_restored': len(seen), 'member_bytes': sum(m['bytes'] for m in members),
            'archive_sha256': manifest['archive']['sha256'],
            'manifest_sha256': digest(package / 'MANIFEST.json'),
            'all_member_hashes_verified': True,
            'actual_byte_comparison_against_originals': against is not None,
            'destination': str(destination)}


def write_readme(package, manifest):
    archive = manifest['archive']
    text = f'''# P9 compact lossless evidence package

This package preserves **{manifest['member_count']:,} original evidence files**
({manifest['member_bytes']:,} bytes) in a deterministic normalized tar.xz archive
of **{archive['bytes']:,} bytes**, split into **{len(archive['chunks'])} chunks**.
Every chunk is at most 192 KiB. No ELF binary is included.

| Evidence prefix | Files |
|---|---:|
'''
    for prefix, count in manifest['prefix_counts'].items():
        text += f'| `{prefix}` | {count:,} |\n'
    text += f'''
The package was created only after all 330 fixed formal receipts were complete.
Original files were left untouched. Small plans, analyses, scripts and review
reports may also remain directly browsable outside this package; their duplication
does not represent extra measurements. `results/processed/summary.json` and
textual disassembly under `audit/elf`, plus the prefix/final numeric review JSON,
are included; the review Markdown and human summary tables remain directly browsable.

## Verify and restore

From the repository root, choose a destination that does not already exist:

```bash
python3 research/33-coordination-round9/scripts/archive_evidence.py restore \\
  --package research/33-coordination-round9/evidence \\
  --destination /tmp/nazo-p9-evidence-restored
```

The restored directory contains `results/formal`, `validation/admission`,
`results/profiles`, `results/phases`, `results/processed/summary.json` and `audit/elf`,
plus `audit/PREFIX_NUMERIC_REVIEW.json` and `audit/FINAL_NUMERIC_REVIEW.json`,
with exactly their original file bytes.
To compare every restored file byte-for-byte against an expanded source tree:

```bash
python3 research/33-coordination-round9/scripts/archive_evidence.py restore \\
  --package research/33-coordination-round9/evidence \\
  --destination /tmp/nazo-p9-evidence-compared \\
  --against research/33-coordination-round9
```

`MANIFEST.json` binds the full archive, each chunk, and each `members-*.json`
manifest. Those member manifests bind every original relative path, byte length
and SHA-256. The restore command validates each level, rejects unsafe paths and
nonregular entries, and refuses to overwrite an existing destination.

Whole archive SHA-256:
`{archive['sha256']}`.

`VERIFY.json` records the actual local reconstruction, extraction, every-member
hash verification and byte comparisons against all originals. This was performed
under the same public timing flock, with CPU 0 affinity, after packaging. It is
not just a dry-run or a list of hashes. The temporary validation extraction was
removed after successful comparison. Restore runs no benchmarks or tests.

The tar stream uses lexical member order, uid/gid 0, empty owner names, mode 0644
and mtime 0; XZ uses preset 6 and CRC64. Payload bytes, including existing gzip
files, remain exact. Original filesystem permissions/timestamps are intentionally
not reconstructed because this is a data-evidence package. Runtime versions are
recorded in the manifest. No plan, runner, measured source or frozen ELF was edited.
'''
    (package / 'README.md').write_text(text)


def pack(source, package):
    if package.exists():
        raise RuntimeError(f'package already exists; refusing overwrite: {package}')
    gate = formal_gate(source)
    members, counts = collect_members(source)
    package.mkdir(parents=True)
    with tempfile.TemporaryDirectory(prefix='nazo-p9-evidence-pack-', dir=str(REPO.parent)) as temporary:
        archive = Path(temporary) / 'evidence.tar.xz'
        make_archive(source, members, archive)
        chunks = split_archive(archive, package)
        manifests = member_manifests(members, package)
        manifest = {'schema': 1, 'created_utc': utc(), 'source_root': str(source),
                    'member_root': 'research/33-coordination-round9',
                    'prefix_counts': counts, 'member_count': len(members),
                    'member_bytes': sum(m['bytes'] for m in members),
                    'formal_completion_gate': gate,
                    'source_freeze_sha256': digest(source / 'validation/FROZEN.json'),
                    'member_manifests': manifests,
                    'archive': {'format': 'normalized-pax-tar+xz', 'bytes': archive.stat().st_size,
                                'sha256': digest(archive), 'max_chunk_bytes': MAX_CHUNK, 'chunks': chunks},
                    'normalization': {'member_order': 'lexical', 'uid': 0, 'gid': 0, 'uname': '',
                                      'gname': '', 'mode_octal': '0644', 'mtime': 0,
                                      'xz_preset': 6, 'xz_check': 'CRC64'},
                    'runtime': {'python': sys.version, 'platform': platform.platform()},
                    'lock': str(LOCK), 'cpu_affinity': sorted(os.sched_getaffinity(0)),
                    'elf_binaries_included': False, 'originals_modified': False}
        write_json(package / 'MANIFEST.json', manifest)
        restored = Path(temporary) / 'restored'
        verification = restore_package(package, restored, against=source)
        # This second manifest pass verifies originals still have their recorded
        # identities after the actual complete archive extraction and comparison.
        after, after_counts = collect_members(source)
        if members != after or counts != after_counts:
            raise RuntimeError('original evidence tree changed during packaging')
        verification.update({'verified_utc': utc(), 'source_root': str(source),
                             'originals_unchanged': True, 'temporary_restore_removed_after_verification': True,
                             'lock': str(LOCK), 'cpu_affinity': sorted(os.sched_getaffinity(0))})
        write_json(package / 'VERIFY.json', verification)
        write_readme(package, manifest)
    return {'package': str(package), 'members': len(members), 'member_bytes': manifest['member_bytes'],
            'archive_bytes': manifest['archive']['bytes'], 'archive_sha256': manifest['archive']['sha256'],
            'chunks': len(chunks), 'manifest_files': len(manifests), 'verified': True}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest='command', required=True)
    p = commands.add_parser('pack')
    p.add_argument('--source', type=Path, default=HERE)
    p.add_argument('--package', type=Path, default=HERE / 'evidence')
    r = commands.add_parser('restore')
    r.add_argument('--package', type=Path, default=HERE / 'evidence')
    r.add_argument('--destination', type=Path, required=True)
    r.add_argument('--against', type=Path)
    args = parser.parse_args()
    if 0 not in os.sched_getaffinity(0):
        raise SystemExit('CPU 0 must be available for evidence packaging/replay')
    os.sched_setaffinity(0, {0})
    with LOCK.open('a') as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        if args.command == 'pack':
            result = pack(args.source.resolve(), args.package.resolve())
        else:
            result = restore_package(args.package.resolve(), args.destination.resolve(),
                                     args.against.resolve() if args.against else None)
    print(json.dumps(result, indent=2))


if __name__ == '__main__':
    main()
