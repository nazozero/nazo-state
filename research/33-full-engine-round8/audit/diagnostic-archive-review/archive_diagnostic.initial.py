#!/usr/bin/env python3
"""Keep a completed diagnostic's original files in an ordinary tar.xz archive.

Unlike the large normal panels these diagnostic records are small enough to
retain both the canonical gzip and the immutable per-job gzip files directly.
No new histogram codec or scientific data transformation is introduced here.
"""
import argparse
from datetime import datetime, timezone
import fcntl
import hashlib
import json
import os
from pathlib import Path
import tarfile
import tempfile


def sha(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--campaign', type=Path, required=True)
    parser.add_argument('--audit', type=Path, required=True)
    parser.add_argument('--out', type=Path, required=True)
    args = parser.parse_args()
    folder, out = args.campaign.resolve(), args.out.resolve()
    assert folder != out and not out.exists()
    os.sched_setaffinity(0, {0})
    with open('/tmp/nazo-state-round5-timing.lock', 'a+b') as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        receipt = json.loads((folder / 'receipt.json').read_text())
        audit = json.loads(args.audit.read_text())
        manifest = json.loads((folder / 'manifest.json').read_text())
        ledger = json.loads((folder / 'attempt-ledger.json').read_text())
        assert receipt['complete'] and receipt['diagnostic'] and not receipt['failures']
        assert receipt['expected'] == receipt['completed'] in (16, 34)
        assert audit['status'] == 'passed' and audit['independent']
        assert audit['campaign_receipt_sha256'] == sha(folder / 'receipt.json')
        assert audit['archive_sha256'] == receipt['archive_sha256'] == sha(folder / 'runs.jsonl.gz')
        assert audit['raw_sha256'] == receipt['raw_sha256']
        assert audit['ledger_sha256'] == receipt['ledger_sha256'] == sha(folder / 'attempt-ledger.json')
        assert audit['summary_sha256'] == receipt['summary_sha256'] == sha(folder / 'summary.csv')
        assert [entry['id'] for entry in ledger] == [job['id'] for job in manifest['plan']['jobs']]
        records = [entry['record_path'] for entry in ledger]
        assert records == [f'records/{job["id"]}.json.gz' for job in manifest['plan']['jobs']]
        assert sorted(p.name for p in (folder / 'records').iterdir()) == sorted(Path(p).name for p in records)
        names = sorted(['manifest.json', 'receipt.json', 'attempt-ledger.json', 'summary.csv', 'runs.jsonl.gz', *records])
        assert len(names) == receipt['completed'] + 5
        for name in names:
            assert not Path(name).is_absolute() and '..' not in Path(name).parts
            assert (folder / name).is_file() and not (folder / name).is_symlink()
        index = [dict(path=name, bytes=(folder / name).stat().st_size, sha256=sha(folder / name)) for name in names]
        out.mkdir(parents=True, exist_ok=False)
        archive = out / 'campaign.tar.xz'
        with tarfile.open(archive, 'w:xz', preset=6, format=tarfile.USTAR_FORMAT) as target:
            for item in index:
                path = folder / item['path']
                info = tarfile.TarInfo(item['path'])
                info.size, info.mode, info.mtime = item['bytes'], 0o644, 0
                with path.open('rb') as source:
                    target.addfile(info, source)
        with tempfile.TemporaryDirectory(prefix='nazo-p8-diagnostic-roundtrip-') as temporary:
            restored = Path(temporary)
            with tarfile.open(archive, 'r:xz') as source:
                members = source.getmembers()
                assert [m.name for m in members] == names and all(m.isfile() for m in members)
                source.extractall(restored, filter='data')
            for item in index:
                copy = restored / item['path']
                assert copy.stat().st_size == item['bytes'] and sha(copy) == item['sha256']
                assert copy.read_bytes() == (folder / item['path']).read_bytes()
        result = dict(status='passed', format='ustar+xz-original-files-v1',
                      completed_utc=datetime.now(timezone.utc).isoformat(), processes=receipt['completed'],
                      source_file_count=len(index), source_bytes=sum(i['bytes'] for i in index),
                      files=index, archive_bytes=archive.stat().st_size, archive_sha256=sha(archive),
                      original_audit_sha256=sha(args.audit), original_audit_path=str(args.audit),
                      source_receipt_sha256=sha(folder / 'receipt.json'),
                      all_restored_file_bytes_identical=True, original_files_changed=False,
                      benchmark_executed=False, numeric_audit_reexecuted=False,
                      scope='Original already-audited bytes restored and compared; no scientific transformation.',
                      archive_script_sha256=sha(__file__))
        (out / 'ROUNDTRIP_CHECK.json').write_text(json.dumps(result, indent=2, sort_keys=True) + '\n')
        (out / 'INDEPENDENT_AUDIT.json').write_bytes(args.audit.read_bytes())
        (out / 'README.md').write_text(
            '# Original diagnostic records\n\n'
            '`campaign.tar.xz` retains the exact original manifest, receipt, ledger, CSV, canonical gzip '
            'and every immutable per-job gzip. `ROUNDTRIP_CHECK.json` lists all original file SHA-256 '
            'values and records the actual extraction-and-byte-comparison check.\n\n'
            'Extract into a **new empty directory** with `tar -xJf campaign.tar.xz -C /path/to/new-directory`. '
            'No original measurement or source file is overwritten. Compare every restored file to the '
            'index before rerunning its independent audit. The ELF itself is not bundled; its exact '
            'source/build/hash identity remains in the referenced build receipt.\n\n'
            'These are diagnostic observations. Their throughput and sampled tails are not normal '
            'performance claims. The original independent audit is copied unchanged alongside the archive.\n')
        print(json.dumps({key: value for key, value in result.items() if key != 'files'}), flush=True)


if __name__ == '__main__':
    main()
