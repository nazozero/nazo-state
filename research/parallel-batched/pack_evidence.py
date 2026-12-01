#!/usr/bin/env python3
"""Archive retained evidence and exact ELF files after all measurements finish."""
import argparse
import fcntl
import hashlib
import io
import json
import os
from pathlib import Path
import subprocess
import tarfile

TEXT = {'.json', '.jsonl', '.csv', '.txt', '.log', '.trace', '.md', '.py',
        '.rs', '.c', '.h', '.toml', '.patch'}
BUILD_LABELS = ['candidate-v2', 's3-final', 's4', 'baseline-final',
                'acceptance-baseline', 'acceptance-s3', 'cold-base', 'cold-s3']
COHORTS = ['screen-v2', 'diag-v2', 'diag-s4', 'adjacent-screen',
           'qualified-tail', 'ordinary-memory', 'cold-final',
           'checkpoint-memory', 'final-correctness']


def sha_bytes(value):
    return hashlib.sha256(value).hexdigest()


def add_tree(inputs, source, prefix, all_files=False):
    if not source.is_dir():
        raise FileNotFoundError(source)
    for folder, dirs, files in os.walk(source):
        dirs[:] = sorted(d for d in dirs if not d.startswith('.')
                         and d not in ('target', '__pycache__', 'artifacts', 'data', 'input', 'io')
                         and not d.endswith('-prepared') and not d.endswith('-data'))
        for name in sorted(files):
            if name.startswith('.'):
                continue
            path = Path(folder)/name
            if name.endswith('.so') or name == 'state.lock':
                continue
            if all_files or path.suffix in TEXT or name in ('Cargo.lock', 'LICENSE'):
                inputs[str(Path(prefix)/path.relative_to(source))] = path


def archive(path, inputs):
    entries = []
    with tarfile.open(path, 'w:xz', preset=6) as output:
        for name, source in sorted(inputs.items()):
            payload = source if isinstance(source, bytes) else source.read_bytes()
            item = tarfile.TarInfo(name)
            item.size = len(payload)
            item.mode = 0o755 if not isinstance(source, bytes) and os.access(source, os.X_OK) else 0o644
            item.mtime = 0
            output.addfile(item, io.BytesIO(payload))
            entries.append(dict(path=name, bytes=len(payload), sha256=sha_bytes(payload)))
        manifest = json.dumps(entries, indent=2, ensure_ascii=False).encode()+b'\n'
        item = tarfile.TarInfo('CONTENT_MANIFEST.json')
        item.size, item.mode, item.mtime = len(manifest), 0o644, 0
        output.addfile(item, io.BytesIO(manifest))
    # Verify the actual compressed archive, including every retained ELF byte.
    by_name = {x['path']: x for x in entries}
    with tarfile.open(path, 'r:xz') as check:
        seen = set()
        for member in check:
            data = check.extractfile(member).read()
            if member.name == 'CONTENT_MANIFEST.json':
                if json.loads(data) != entries:
                    raise RuntimeError('embedded manifest differs')
            else:
                record = by_name[member.name]
                if len(data) != record['bytes'] or sha_bytes(data) != record['sha256']:
                    raise RuntimeError('archive member differs: '+member.name)
                seen.add(member.name)
        if seen != set(by_name):
            raise RuntimeError('archive is incomplete')
    return dict(file=path.name, bytes=path.stat().st_size,
                sha256=sha_bytes(path.read_bytes()), files=len(entries),
                uncompressed_bytes=sum(x['bytes'] for x in entries), verified=True)


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument('--root', type=Path, required=True)
    ap.add_argument('--out', type=Path, required=True)
    ap.add_argument('--lock', type=Path, default=Path('/tmp/nazo-state-round5-timing.lock'))
    args = ap.parse_args()
    root, out = args.root.resolve(), args.out.resolve()
    with args.lock.open('a') as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        out.mkdir(parents=True, exist_ok=False)
        data, binaries, unavailable_historical_binaries = {}, {}, []
        for name in COHORTS:
            add_tree(data, root/'results'/name, 'results/'+name)
        # Keep failed attempts and fault images; they are small correctness data,
        # not the large generated performance WAL/snapshot databases.
        for source in sorted((root/'results').glob('faults-*')):
            add_tree(data, source, 'results/'+source.name, all_files=True)
        add_tree(data, root/'device/gate', 'device/gate')
        add_tree(data, root/'previous/research/persistence-sync-concurrency/device', 'methods/device')
        for label in BUILD_LABELS:
            folder = root/'build'/label
            for name in ('build.json', 'build.log', 'memory-build.json',
                         'memory-build.initial.json', 'memory-build.log'):
                source = folder/name
                if source.is_file():
                    data['builds/'+label+'/'+name] = source
            receipt_path = folder/('memory-build.json' if label.startswith('acceptance-') else 'build.json')
            record = json.loads(receipt_path.read_text())
            for relative, expected in record['source_files'].items():
                source = Path(record['source']) / relative
                payload = source.read_bytes()
                if sha_bytes(payload) != expected and label == 'candidate-v2' and relative == 'research/parallel-batched/main.rs':
                    # The initial cohort predates only the later threads=2
                    # validation change. Recover its exact measured input;
                    # never substitute the newer common harness silently.
                    payload = subprocess.check_output(['git', 'show',
                        '828c736c8e73a80f69ba1bb2c41c1189484290e5:' + relative],
                        cwd=root/'nazo-state')
                if sha_bytes(payload) != expected:
                    raise RuntimeError('changed measured source: ' + label + '/' + relative)
                data['source-by-build/' + label + '/' + relative] = payload
            binary = Path(record['binary'])
            if sha_bytes(binary.read_bytes()) != record['binary_sha256']:
                raise RuntimeError('changed ELF: '+label)
            binaries['binaries/'+label+'/'+binary.name] = binary
        for variant in ('nazo-state', 'baseline', 'batched'):
            source = root/variant
            add_tree(data, source/'src', 'source/'+variant+'/src')
            for name in ('Cargo.toml', 'Cargo.lock', 'rust-toolchain.toml', 'LICENSE', 'README.md'):
                if (source/name).is_file():
                    data['source/'+variant+'/'+name] = source/name
        add_tree(data, root/'nazo-state/tests', 'source/nazo-state/tests')
        add_tree(data, root/'batched/tests', 'source/batched/tests')
        for name in ('parallel-batched', 'parallel-cold', 'parallel-faults'):
            add_tree(data, root/'nazo-state/research'/name, 'methods/'+name)
        add_tree(data, root/'batched/research/parallel-faults', 'methods/s4-faults')
        add_tree(data, root/'nazo-state/acceptance', 'source/nazo-state/acceptance')
        for source in sorted((root/'evidence').iterdir()):
            if source.name in ('METHOD_HANDOFF.md', 'archive-receipts.json',
                    'pr65-inheritance-receipt.json', 'recalculated66.json',
                    'rechecked-pr65.json', 'rank-validation.json'):
                data['inheritance/'+source.name] = source
        for stage in sorted((root/'results/final-correctness').glob('*/executables.json')):
            receipt = json.loads((stage.parent/'receipt.json').read_text())
            if receipt['kind'] != 'all':
                continue
            for record in json.loads(stage.read_text()):
                if record['target'] == 'parallel_durability':
                    binary = stage.parent/'actor.bin'
                    if not binary.exists():
                        binary = Path(record['path'])
                    if sha_bytes(binary.read_bytes()) != record['sha256']:
                        if receipt.get('passed'):
                            raise RuntimeError('changed successful fault actor')
                        unavailable_historical_binaries.append(dict(stage=stage.parent.name,
                            expected_sha256=record['sha256'], reason='failed attempt was rebuilt; source/receipt retained'))
                        continue
                    binaries['binaries/correctness/'+stage.parent.name+'/parallel_durability'] = binary
        old_actor = root/'nazo-state/target/debug/build/nazo-state/4cd85753203d2267/out/parallel_durability-4cd85753203d2267'
        old_hash = 'e962d06867915a46ed98a308708dc95cd1931ec09a593e7b738da2530fab0b0b'
        if old_actor.is_file() and sha_bytes(old_actor.read_bytes()) == old_hash:
            binaries['binaries/faults-v1/'+old_actor.name] = old_actor
        else:
            unavailable_historical_binaries.append(dict(stage='faults-v1', expected_sha256=old_hash,
                reason='original path no longer contains exact early actor; historical receipt and final rerun retained'))
        for source in sorted((root/'results').glob('**/*.so')):
            binaries['binaries/probes/'+str(source.relative_to(root/'results'))] = source
        binaries['binaries/device/sync_control'] = root/'device/sync_control'
        # This historical executable is correctness-only, Rust 1.100.1.
        for name in ('probe', 'crash_after_sync.so'):
            binaries['binaries/kevy-semantic-1.100.1/'+name] = root/'kevy-probe'/name
        add_tree(data, root/'kevy-probe/data', 'correctness/kevy-semantic-data', all_files=True)
        receipts = [archive(out/'evidence-data.tar.xz', data),
                    archive(out/'evidence-binaries.tar.xz', binaries)]
        result = dict(schema='nazo-parallel-batched-evidence-v1', archives=receipts,
            packer_sha256=sha_bytes(Path(__file__).read_bytes()),
            omitted='large generated performance WAL/snapshot images and Cargo target intermediates',
            prior_evidence='canonical #64/#66/PR65 archives are referenced; independent inheritance receipts included',
            unavailable_historical_binaries=unavailable_historical_binaries,
            binary_note='exact measured/actor bytes, not stripped; Kevy semantic 1.100.1 is explicitly separate')
        (out/'manifest.json').write_text(json.dumps(result, indent=2, ensure_ascii=False)+'\n')
        print(json.dumps(result, ensure_ascii=False), flush=True)


if __name__ == '__main__':
    main()
