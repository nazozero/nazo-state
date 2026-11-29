#!/usr/bin/env python3
"""Archive the observed local ELFs without rebuilding; verify every byte twice."""
import argparse
import fcntl
import gzip
import hashlib
import io
import json
from pathlib import Path
import tarfile

ROOT = Path(__file__).resolve().parents[3]
PREFIX = 'research/42-complete-engine-round8/'
FILES = [
    ('external-final', '/tmp/nazo42-r8-external-target/release/nazo-complete-r8-bench', 'eecf462bc55ace653be0c1639999e5ba80f1b20a8686bb4d5ca05bec9e1587b4', PREFIX+'bench/qualification-final.json'),
    ('native', '/tmp/nazo42-r8-native-target/release/nazo-round8-native', '3d71f4edf0541d5d1a3c071d55894af775bc6455fc7dac7852b77a46db267160', PREFIX+'results/native/build-receipt.json'),
    ('census-final', '/tmp/nazo42-r8-census-target/release/round8-retirement-census', '239588e4a043e226718e66c298d4af04dbf1d23efe1398ff81ab5085d61b5e4e', PREFIX+'census/final-receipt.json'),
    ('crash-final', '/tmp/nazo-round8-crash-target/release/nazo-crash-r8', '4ffb6d5c655bb9457622c9726ae53703416547c5e549fdc897621312460eb822', PREFIX+'crash/build-02-lint/receipt.json'),
    ('external-pre-appendonly', '/tmp/nazo42-r8-qualified-pre-appendonly/nazo-complete-r8-bench', 'bb4f4403f8b7b268086ecbed848978c16389a387b3dcce10abb0a1e690488b66', PREFIX+'bench/qualification-before-appendonly.json'),
    ('crash-pre-lint', '/tmp/nazo-round8-crash-pre-lint-07b1222/nazo-crash-r8', '1e8eb5381b6e81edf400bb67c4912afd66c4f026882c569e370fe195f4f77c82', PREFIX+'crash/build-01/receipt.json'),
    ('redis-8.12.0', '/workspace/scratch/7aa62d3af272/redis-8.12.0/src/redis-server', 'cbe53b6da9309e370f02eb197193bf0590b9840d2222561c22b934df4e8d2164', PREFIX+'bench/qualification-final.json'),
    ('valkey-9.2.1', '/workspace/scratch/f24e11454917/toolchain/valkey-9.2.1/src/valkey-server', '8cc017f08079d4561883d5e6bf5302f85e22ec420c9456dd659776a881db4937', PREFIX+'bench/qualification-final.json'),
]


def sha(path):
    with open(path, 'rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--receipt', type=Path, required=True)
    args = parser.parse_args()
    if args.output.exists() or args.receipt.exists():
        raise FileExistsError('Refusing to overwrite an existing archive or receipt')
    with open('/tmp/nazo-state-round5-timing.lock', 'a') as lock:
        print('waiting for shared timing lock to archive exact binaries', flush=True)
        fcntl.flock(lock, fcntl.LOCK_EX)
        manifest = {
            'scope': 'Original measured/qualified ELF bytes, not rebuilt binaries. Source and data remain in the Git research branch.',
            'repository': 'https://github.com/nazozero/nazo-state',
            'source_receipt_commit': '9e9b16ff332ddf2f3f1a992a30137ff608fb881c',
            'limits': ['The first lazy-min4 census binary had already been overwritten; its source and counts remain, but no original ELF is claimed.', 'CI profiling ELFs are separately identified in the retained CI receipts; this archive does not contain those remote ELFs.', 'Pre-appendonly and pre-lint binaries retain their historical qualification scope, not the final performance identity.'],
            'files': [],
        }
        for label, raw, expected, binding in FILES:
            path = Path(raw)
            actual = sha(path)
            if actual != expected:
                raise ValueError(f'{label}: ELF hash mismatch: {actual}')
            if not (ROOT/binding).is_file():
                raise FileNotFoundError(binding)
            manifest['files'].append({'label': label, 'member': f'{label}/{path.name}', 'sha256': expected, 'bytes': path.stat().st_size, 'original_path': raw, 'source_receipt': binding})
        body = (json.dumps(manifest, indent=2)+'\n').encode()
        with open(args.output, 'xb') as output:
            with gzip.GzipFile(filename='', fileobj=output, mode='wb', compresslevel=6, mtime=0) as compressed:
                with tarfile.open(fileobj=compressed, mode='w') as archive:
                    info = tarfile.TarInfo('MANIFEST.json')
                    info.size = len(body)
                    info.mode = 0o644
                    archive.addfile(info, io.BytesIO(body))
                    for entry in manifest['files']:
                        info = tarfile.TarInfo(entry['member'])
                        info.size = entry['bytes']
                        info.mode = 0o755
                        with open(entry['original_path'], 'rb') as stream:
                            archive.addfile(info, stream)
        with tarfile.open(args.output, 'r:gz') as archive:
            if archive.extractfile('MANIFEST.json').read() != body:
                raise ValueError('manifest mismatch')
            for entry in manifest['files']:
                with archive.extractfile(entry['member']) as stream:
                    actual = hashlib.file_digest(stream, 'sha256').hexdigest()
                if actual != entry['sha256']:
                    raise ValueError(f"archive bytes mismatch: {entry['label']}")
        receipt = {'archive_name': args.output.name, 'archive_local_path': str(args.output.resolve()), 'archive_sha256': sha(args.output), 'archive_bytes': args.output.stat().st_size, 'all_original_and_archived_hashes_match': True, 'manifest': manifest}
        args.receipt.write_text(json.dumps(receipt, indent=2)+'\n')
        print(json.dumps({k:v for k,v in receipt.items() if k != 'manifest'}), flush=True)


if __name__ == '__main__':
    main()
