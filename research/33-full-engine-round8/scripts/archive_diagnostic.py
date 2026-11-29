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


ROOT = Path(__file__).resolve().parents[3]
LOCK_PATH = Path('/tmp/nazo-state-round5-timing.lock')
PROTOCOL = 'full subprocess under common advisory flock; not physical exclusivity'


def sha(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def lock_identity(lock):
    held, named = os.fstat(lock.fileno()), LOCK_PATH.stat()
    assert (held.st_dev, held.st_ino) == (named.st_dev, named.st_ino), 'common lock path changed'
    return dict(device=held.st_dev, inode=held.st_ino)


def unchanged(protected):
    for path, wanted in protected.items():
        assert sha(path) == wanted, 'input changed: ' + str(path)


def bind_inputs(root, folder, plan_path, build_path, audit_path):
    """Check small provenance inputs; do not parse measurement records."""
    paths = dict(plan=plan_path, build=build_path, audit=audit_path,
                 manifest=folder / 'manifest.json', receipt=folder / 'receipt.json',
                 ledger=folder / 'attempt-ledger.json')
    payloads = {key: path.read_bytes() for key, path in paths.items()}
    data = {key: json.loads(value) for key, value in payloads.items()}
    protected = {str(paths[key]): hashlib.sha256(value).hexdigest() for key, value in payloads.items()}
    plan, build, audit = (data[key] for key in ('plan', 'build', 'audit'))
    manifest, receipt, ledger = (data[key] for key in ('manifest', 'receipt', 'ledger'))
    assert receipt['complete'] is True and receipt['diagnostic'] is True and receipt['failures'] == []
    count = receipt['completed']
    assert receipt['expected'] == count in (16, 34)
    assert all(receipt[key] is True for key in
               ('source_unchanged', 'binary_unchanged', 'plan_unchanged', 'build_receipt_unchanged'))
    assert receipt['source_changed'] == []
    assert audit['status'] == 'passed' and audit['independent'] is True
    assert audit['campaign_receipt_sha256'] == protected[str(paths['receipt'])]
    assert plan['total_processes'] == len(plan['jobs']) == count
    assert manifest['plan'] == plan
    assert audit['plan_sha256'] == receipt['plan_sha256'] == manifest['plan_sha256'] == protected[str(plan_path)]
    assert audit['build_receipt_sha256'] == receipt['build_receipt_sha256'] == manifest['build_receipt_sha256'] == protected[str(build_path)]
    assert audit['binary_sha256'] == receipt['binary_sha256'] == manifest['binary_sha256'] == build['binary_sha256']
    assert build['features'] == ['phases'] and manifest['diagnostic'] is True
    assert manifest['source_commit'] == build.get('source_commit')
    assert manifest['source_sha256'] == build['source_sha256']
    assert manifest['protocol'] == receipt['protocol'] == PROTOCOL
    assert manifest['lock_path'] == str(LOCK_PATH) and manifest['controller_affinity'] == [0]
    expected_ids = [job['id'] for job in plan['jobs']]
    assert len(set(expected_ids)) == count
    assert receipt['completed_ids'] == [entry['id'] for entry in ledger] == expected_ids
    assert all(entry['status'] == 'recorded' and entry['result_ok'] is True and entry['protocol_ok'] is True
               for entry in ledger)
    audit_dir = root / 'research/33-full-engine-round8/audit'
    if count == 34:
        assert audit['archived_processes'] == count
        assert audit['total_completed_operations'] == receipt['total_completed_operations']
        assert audit['source_sha256'] == build['source_sha256']
        assert audit['runner_sha256'] == manifest['runner_sha256']
        auditor = audit_dir / 'audit_original_phases.py'
    else:
        assert audit['planned_processes'] == audit['successful_processes'] == count and audit['failures'] == []
        assert audit['completed_operations'] == receipt['total_completed_operations']
        assert plan['source_sha256'] == build['source_sha256']
        review_path = audit_dir / 'SCHEDULER_STATIC_REVIEW.json'
        review_bytes = review_path.read_bytes()
        protected[str(review_path)] = hashlib.sha256(review_bytes).hexdigest()
        assert audit['review_sha256'] == protected[str(review_path)]
        review = json.loads(review_bytes)
        assert review['status'] == 'passed_frozen_source_and_build_review' and review['independent'] is True
        assert review['source_sha256'] == build['source_sha256']
        assert review['runner_sha256'] == manifest['runner_sha256']
        auditor = audit_dir / 'audit_scheduler_diagnostic.py'
    bindings = {auditor: audit['audit_source_sha256'],
                audit_dir / 'audit_campaign.py': audit['numeric_core_sha256'],
                root / 'research/33-full-engine-round8/scripts/run_locked_plan.py': manifest['runner_sha256']}
    for name, wanted in build['source_sha256'].items():
        relative = Path(name)
        assert not relative.is_absolute() and '..' not in relative.parts
        bindings[root / relative] = wanted
    for path, wanted in bindings.items():
        assert sha(path) == wanted, 'source identity differs: ' + str(path)
        assert str(path) not in protected or protected[str(path)] == wanted
        protected[str(path)] = wanted
    protected[str(Path(__file__).resolve())] = sha(__file__)
    unchanged(protected)
    return data, payloads, protected


def main():
    if not __debug__:
        raise RuntimeError('optimized Python disables admission checks; run without -O')
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--root', type=Path, default=ROOT)
    parser.add_argument('--campaign', type=Path, required=True)
    parser.add_argument('--audit', type=Path, required=True)
    parser.add_argument('--plan', type=Path, required=True)
    parser.add_argument('--build-receipt', type=Path, required=True)
    parser.add_argument('--out', type=Path, required=True)
    args = parser.parse_args()
    folder, out = args.campaign.resolve(), args.out.resolve()
    assert folder != out and not out.is_relative_to(folder) and not out.exists()
    assert (folder / 'records').is_dir() and not (folder / 'records').is_symlink()
    os.sched_setaffinity(0, {0})
    with LOCK_PATH.open('a+b') as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        identity_before = lock_identity(lock)
        acquired_utc = datetime.now(timezone.utc).isoformat()
        data, payloads, protected = bind_inputs(args.root.resolve(), folder, args.plan.resolve(),
                                               args.build_receipt.resolve(), args.audit.resolve())
        receipt, audit, manifest, ledger = (data[key] for key in ('receipt', 'audit', 'manifest', 'ledger'))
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
        by_name = {item['path']: item for item in index}
        assert by_name['runs.jsonl.gz']['sha256'] == audit['archive_sha256']
        assert by_name['summary.csv']['sha256'] == audit['summary_sha256']
        for entry in ledger:
            assert by_name[entry['record_path']]['sha256'] == entry['record_sha256'], 'audited record changed'
        for item in index:
            path = str(folder / item['path'])
            assert path not in protected or protected[path] == item['sha256']
            protected[path] = item['sha256']
        unchanged(protected)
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
        unchanged(protected)
        identity_after = lock_identity(lock)
        assert identity_after == identity_before
        result = dict(status='passed', format='ustar+xz-original-files-v1',
                      completed_utc=datetime.now(timezone.utc).isoformat(), processes=receipt['completed'],
                      source_file_count=len(index), source_bytes=sum(i['bytes'] for i in index),
                      files=index, archive_bytes=archive.stat().st_size, archive_sha256=sha(archive),
                      original_audit_sha256=protected[str(args.audit.resolve())], original_audit_path=str(args.audit),
                      source_receipt_sha256=protected[str(folder / 'receipt.json')],
                      plan_sha256=audit['plan_sha256'], build_receipt_sha256=audit['build_receipt_sha256'],
                      binary_sha256=audit['binary_sha256'], source_sha256=manifest['source_sha256'],
                      protected_inputs_sha256=protected, protected_inputs_unchanged=True,
                      common_lock_path=str(LOCK_PATH), lock_acquired_utc=acquired_utc,
                      lock_identity_before=identity_before, lock_identity_after=identity_after,
                      lock_path_stable=True,
                      all_restored_file_bytes_identical=True, original_files_changed=False,
                      benchmark_executed=False, numeric_audit_reexecuted=False,
                      scope='Bound measurement files restored and compared; no scientific transformation.',
                      manifest_scope='Scientific fields rebound to passed audit/plan/build. Manifest byte hash is observed at archiving; prior auditors did not bind unconstrained manifest metadata bytes.',
                      archive_script_sha256=sha(__file__))
        (out / 'ROUNDTRIP_CHECK.json').write_text(json.dumps(result, indent=2, sort_keys=True) + '\n')
        (out / 'INDEPENDENT_AUDIT.json').write_bytes(payloads['audit'])
        (out / 'PLAN.json').write_bytes(payloads['plan'])
        (out / 'BUILD_RECEIPT.json').write_bytes(payloads['build'])
        (out / 'README.md').write_text(
            '# Original diagnostic records\n\n'
            '`campaign.tar.xz` retains the exact original manifest, receipt, ledger, CSV, canonical gzip '
            'and every immutable per-job gzip. `ROUNDTRIP_CHECK.json` lists all original file SHA-256 '
            'values and records the actual extraction-and-byte-comparison check.\n\n'
            'Extract into a **new empty directory** with `tar -xJf campaign.tar.xz -C /path/to/new-directory`. '
            'No original measurement or source file is overwritten. Compare every restored file to the '
            'index before rerunning its independent audit. The ELF itself is not bundled; its exact '
            'source/build/hash identity remains in the unchanged `BUILD_RECEIPT.json` and `PLAN.json` copies. '
            'The original source files and auditor dependencies are retained in the research repository.\n\n'
            'The manifest scientific fields are bound to the passed audit, plan and build receipt. '
            'The manifest file hash records its bytes at archiving time; the earlier auditors did not '
            'bind every unconstrained metadata byte, so this is not retroactive proof of those bytes.\n\n'
            'These are diagnostic observations. Their throughput and sampled tails are not normal '
            'performance claims. The original independent audit is copied unchanged alongside the archive.\n')
        print(json.dumps({key: value for key, value in result.items()
                          if key not in ('files', 'protected_inputs_sha256', 'source_sha256')}), flush=True)


if __name__ == '__main__':
    main()
