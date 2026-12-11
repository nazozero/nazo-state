#!/usr/bin/env python3
"""Stream all ZIP members for integrity; inspect JSON without executing members."""
import argparse
import hashlib
import json
from pathlib import Path, PurePosixPath
import zipfile

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('archive', type=Path)
parser.add_argument('--artifact-id', type=int, required=True)
parser.add_argument('--expected-sha256', required=True)
parser.add_argument('--expected-bytes', type=int, required=True)
parser.add_argument('--output', type=Path, required=True)
args = parser.parse_args()
with args.archive.open('rb') as stream:
    archive_sha = hashlib.file_digest(stream, 'sha256').hexdigest()
assert archive_sha == args.expected_sha256 and args.archive.stat().st_size == args.expected_bytes
with zipfile.ZipFile(args.archive) as archive:
    infos = archive.infolist()
    names = [info.filename for info in infos]
    assert len(names) == len(set(names))
    assert all(not PurePosixPath(name).is_absolute() and '..' not in PurePosixPath(name).parts for name in names)
    members = {}
    for info in infos:
        digest, count = hashlib.sha256(), 0
        with archive.open(info) as stream:
            while block := stream.read(1024 * 1024):
                digest.update(block)
                count += len(block)
        assert count == info.file_size
        members[info.filename] = {'bytes': count, 'compressed_bytes': info.compress_size,
            'crc32': f'{info.CRC:08x}', 'sha256': digest.hexdigest()}
    result = json.loads(archive.read('result.json'))
    declaration = json.loads(archive.read('declaration.json')) if 'declaration.json' in names else None
    summaries = {}
    for name in names:
        if name.endswith('/paired-summary.json'):
            summaries[name] = json.loads(archive.read(name))
    incomplete = [stage for stage in result.get('stages', []) if not stage.get('complete')]
    children = {}
    for name in names:
        if name.startswith(('runs/', 'correctness/', 'commands/')) and name.endswith('/result.json'):
            row = json.loads(archive.read(name))
            if row.get('error') or row.get('fatal_error') or row.get('complete') is False:
                children[name] = row
    review = {'archive': str(args.archive), 'artifact_id': args.artifact_id,
        'archive_sha256': archive_sha, 'archive_bytes': args.expected_bytes,
        'integrity': 'All members streamed to EOF; ZIP CRC checked and SHA-256 computed; no ELF extraction or execution',
        'member_count': len(members), 'members': members, 'result': result, 'declaration': declaration,
        'incomplete_stages': incomplete, 'child_failures': children, 'paired_summaries': summaries}
    args.output.write_text(json.dumps(review, indent=2) + '\n')
    print(json.dumps({'artifact_id': args.artifact_id, 'archive_sha256': archive_sha,
        'member_count': len(members), 'status': result.get('status'), 'failure': result.get('failure'),
        'incomplete_stages': incomplete, 'child_failure_files': list(children),
        'summaries': {name: {'passed': summary.get('passed'),
            'failed_gates': [{'case': case['label'], 'metric': metric, **gate}
                for case in summary.get('cases', []) for metric, gate in case.get('gates', {}).items()
                if not gate.get('passed')]} for name, summary in summaries.items()}}, indent=2))
