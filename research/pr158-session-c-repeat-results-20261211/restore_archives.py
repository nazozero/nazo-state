#!/usr/bin/env python3
"""Verify sequential original-ZIP byte chunks and restore exact archives, without extraction."""
import argparse
import hashlib
import json
import os
from pathlib import Path, PurePosixPath
import tempfile

EXPECTED = {
    'tracking-isolated': (8976352, '3dafb7232df15fd6fc37d2daa14c5c70e7442ffb438003cee44c05a632c5ac49'),
    'tracking-two-reactor-smt': (8666266, '0d443cd0d7a3090dcce6ce964cff452b9d593951c2e1f5b0404ecef13a52e9bf'),
    'array-isolated': (6736334, '899b78b505797a533c26a3190accb8e94a1580080730176de315759d9fb6d9a2'),
}
CHUNK_BYTES = 4 * 1024 * 1024


def require(condition, message):
    if not condition:
        raise ValueError(message)


def git_blob(data):
    return hashlib.sha1(b'blob ' + str(len(data)).encode() + b'\0' + data).hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--manifest', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True, help='Directory for restored original ZIPs')
    args = parser.parse_args()
    manifest = json.loads(args.manifest.read_text())
    require(manifest['schema'] == 'session-c-repeat-original-zips-chunk-manifest-v1', 'Unexpected schema')
    require(manifest['run_id'] == 48774323348 and manifest['chunk_bytes'] == CHUNK_BYTES, 'Unexpected run/chunk size')
    entries = manifest['archives']
    require(len(entries) == len(EXPECTED) and {a['variant'] for a in entries} == set(EXPECTED), 'Wrong or duplicate archive roster')
    args.output.mkdir(parents=True, exist_ok=True)
    receipts = []
    for entry in entries:
        variant = entry['variant']
        size, sha = EXPECTED[variant]
        filename = f'session-c-repeat-{variant}-48774323348-1.zip'
        require(entry['filename'] == filename and entry['bytes'] == size and entry['sha256'] == sha, 'Original archive identity differs')
        parts = entry['parts']
        require(len(parts) == (size + CHUNK_BYTES - 1) // CHUNK_BYTES, 'Wrong chunk count')
        target = args.output / filename
        require(not target.exists(), f'Refusing to overwrite existing output: {target}')
        fd, temp_name = tempfile.mkstemp(prefix=filename + '.', suffix='.pending', dir=args.output)
        temporary = Path(temp_name)
        complete = False
        try:
            digest = hashlib.sha256()
            git_digest = hashlib.sha1(b'blob ' + str(size).encode() + b'\0')
            offset = 0
            with os.fdopen(fd, 'wb') as restored:
                for order, part in enumerate(parts, 1):
                    expected_path = f'archives/{filename}.part{order:03d}'
                    require(part['order'] == order and part['offset'] == offset and part['path'] == expected_path, 'Chunk order/path/offset differs')
                    rel = PurePosixPath(part['path'])
                    require(not rel.is_absolute() and '..' not in rel.parts, 'Invalid chunk path')
                    data = (args.manifest.parent / Path(*rel.parts)).read_bytes()
                    require(len(data) == part['bytes'] == min(CHUNK_BYTES, size - offset), 'Chunk size differs')
                    require(hashlib.sha256(data).hexdigest() == part['sha256'], 'Chunk SHA-256 differs')
                    require(git_blob(data) == part['git_blob_sha'], 'Chunk Git blob SHA differs')
                    restored.write(data)
                    digest.update(data)
                    git_digest.update(data)
                    offset += len(data)
            require(offset == size and digest.hexdigest() == sha, 'Restored archive size/SHA-256 differs')
            require(git_digest.hexdigest() == entry['git_blob_sha'], 'Restored archive Git blob SHA differs')
            # A hard link publishes only after full verification and refuses an existing name.
            os.link(temporary, target)
            complete = True
            receipts.append({'variant': variant, 'filename': filename, 'bytes': size,
                             'sha256': sha, 'git_blob_sha': git_digest.hexdigest(), 'parts': len(parts)})
        finally:
            temporary.unlink(missing_ok=True)
        require(complete, 'Archive was not restored')
    print(json.dumps({'run_id': 48774323348, 'restored': receipts}, indent=2))


if __name__ == '__main__':
    main()
