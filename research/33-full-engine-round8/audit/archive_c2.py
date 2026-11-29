#!/usr/bin/env python3
"""Losslessly preserve an audited complete C2 panel, including every job gzip.

Stores the canonical raw records once; restores exact original campaign files
and frozen source/build/audit evidence. Never launches benchmarks or reads a
live panel. Heavy operations acquire the common timing lock and use CPU 0.
"""
import argparse
import base64
import contextlib
from datetime import datetime, timezone
import fcntl
import gzip
import hashlib
import importlib.util
import json
import lzma
import os
from pathlib import Path, PurePosixPath
import platform
import sys
import tempfile
import zlib

sys.dont_write_bytecode = True
HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
ROUND = HERE.parent
LOCK = Path('/tmp/nazo-state-round5-timing.lock')
CODEC_PATH = ROUND / 'scripts/pack_results.py'
CODEC_SHA = 'b74f4faa47062ca956034d191e170fd8d2fa1ed7ebd2a09f2ddb1396f768b9ab'
AUDITOR_SHA = '99c62696774976dba9ea7c92d7e5e337de0dd192b796c11e701f0b62cc60cbd2'
CORE_SHA = 'd282a429d8bb67f817792e3013757179d7cf21fe5f1221ffd0a7a4c7c7b3053f'
PLAN_SHA = '027f15c32ef1857638931bbe53ad5e52e1af8f5338c2edb5fcb2044370b8be91'
BUILD_SHA = '771dd6316ce4a45f39f553311bd577e3017829e5365a9321ea93ca13f5c9ff3c'
FORMAT = 'nazo-locked-campaign-lossless-v1'
SMALL = ('manifest.json', 'receipt.json', 'attempt-ledger.json', 'summary.csv')


def require(ok, message):
    if not ok:
        raise ValueError(message)


def sha_bytes(data):
    return hashlib.sha256(data).hexdigest()


def sha(path):
    result = hashlib.sha256()
    with path.open('rb') as stream:
        for block in iter(lambda: stream.read(1 << 20), b''):
            result.update(block)
    return result.hexdigest()


def load(path):
    return json.loads(path.read_bytes())


def write_json(path, data):
    with path.open('x') as stream:
        json.dump(data, stream, indent=2, sort_keys=True)
        stream.write('\n')


def runtime():
    return dict(python=platform.python_version(), zlib_build=zlib.ZLIB_VERSION,
                zlib_runtime=zlib.ZLIB_RUNTIME_VERSION)


def codec():
    require(sha(CODEC_PATH) == CODEC_SHA, 'reviewed lossless codec changed')
    spec = importlib.util.spec_from_file_location('frozen_lossless_codec', CODEC_PATH)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


@contextlib.contextmanager
def coordinated():
    require(0 in os.sched_getaffinity(0), 'archive task requires CPU 0')
    os.sched_setaffinity(0, {0})
    with LOCK.open('a+b') as handle:
        print(json.dumps(dict(event='waiting_common_lock_for_c2_archive')), flush=True)
        fcntl.flock(handle.fileno(), fcntl.LOCK_EX)
        opened, named = os.fstat(handle.fileno()), LOCK.stat()
        identity = (opened.st_dev, opened.st_ino)
        require(identity == (named.st_dev, named.st_ino), 'common lock pathname replaced')
        try:
            yield
        finally:
            named = LOCK.stat()
            require(identity == (named.st_dev, named.st_ino), 'common lock replaced during archive operation')
            fcntl.flock(handle.fileno(), fcntl.LOCK_UN)


def safe_name(name):
    value = PurePosixPath(name)
    require(not value.is_absolute() and '..' not in value.parts and name == value.as_posix(),
            'unsafe archive member name')
    return Path(*value.parts)


def record_gzip(raw, header_hex):
    header = bytes.fromhex(header_hex)
    require(len(header) == 10 and header[:4] == b'\x1f\x8b\x08\0' and header[4:8] == b'\0' * 4,
            'unsupported original per-job gzip header')
    compressed = gzip.compress(raw, compresslevel=9, mtime=0)
    # Preserve the original OS/header bytes across Python versions. Never hide
    # a different DEFLATE body: the complete original SHA must still match.
    return header + compressed[10:]


def checked_write(root, name, raw, index):
    require(name in index, 'unexpected restored member: ' + name)
    wanted = index[name]
    require(len(raw) == wanted['bytes'] and sha_bytes(raw) == wanted['sha256'],
            'restored member bytes differ: ' + name)
    path = root / safe_name(name)
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open('xb') as stream:
        stream.write(raw)


def validate_complete_c2(source, audit_path):
    """Read completion/audit metadata before any canonical records or histograms."""
    audit = load(audit_path)
    require(audit['status'] == 'passed' and audit['independent'] is True and
            audit['imported_runner_or_harness'] is False and audit['archived_processes'] == 144 and
            audit['total_completed_operations'] == 180_000_000, 'complete independent C2 audit required')
    require(audit['audit_source_sha256'] == sha(HERE / 'audit_locked_c2.py') == AUDITOR_SHA and
            audit['numeric_core_sha256'] == sha(HERE / 'audit_campaign.py') == CORE_SHA and
            audit['plan_sha256'] == PLAN_SHA and audit['build_receipt_sha256'] == BUILD_SHA,
            'unreviewed C2 audit/plan/build identity')
    require(sha(source / 'receipt.json') == audit['campaign_receipt_sha256'], 'receipt differs from passed audit')
    final, manifest, ledger = load(source / 'receipt.json'), load(source / 'manifest.json'), load(source / 'attempt-ledger.json')
    ids = [f'{i:03}' for i in range(144)]
    require(final['complete'] is True and final['failures'] == [] and
            final['completed'] == final['expected'] == 144 and final['completed_ids'] == ids,
            'live/incomplete panel is not eligible for archival')
    require([e['id'] for e in ledger] == ids and [j['id'] for j in manifest['plan']['jobs']] == ids,
            'original C2 job coverage differs')
    for filename, field in (('attempt-ledger.json', 'ledger_sha256'), ('summary.csv', 'summary_sha256')):
        require(sha(source / filename) == audit[field] == final[field], 'audited metadata identity differs: ' + filename)
    require(manifest['diagnostic'] is False and final['diagnostic'] is False and
            manifest['plan_sha256'] == PLAN_SHA and manifest['build_receipt_sha256'] == BUILD_SHA,
            'not the frozen normal C2 panel')
    for field in ('archive_sha256', 'raw_sha256', 'binary_sha256'):
        require(audit[field] == final[field], 'audit/receipt identity differs: ' + field)
    expected = set(SMALL) | {'runs.jsonl.gz', 'records'}
    require({p.name for p in source.iterdir()} <= expected | {'emergency-reserve.bin'} and
            expected <= {p.name for p in source.iterdir()}, 'unindexed campaign artifact would be omitted')
    require({p.name for p in (source / 'records').iterdir()} == {i + '.json.gz' for i in ids},
            'unexpected/missing immutable record file')
    return audit


def frozen_evidence(audit_path):
    binding_path = ROUND / 'unlock-order/validation/BUILD_NORMAL_BINDING.json'
    require(sha(binding_path) == BUILD_SHA, 'C2 build binding changed')
    binding = load(binding_path)
    paths = {ROOT / name for name in binding['source_sha256']}
    for name, wanted in binding['source_sha256'].items():
        require(sha(ROOT / name) == wanted, 'frozen source/configuration bytes differ: ' + name)
    paths.add(binding_path)
    for key in ('original_build_receipt', 'historical_raw_receipt', 'commit_binding_receipt'):
        ref = binding[key]
        require(sha(ROOT / ref['path']) == ref['sha256'], 'historical build evidence changed')
        paths.add(ROOT / ref['path'])
    paths.update((HERE / 'audit_locked_c2.py', HERE / 'audit_campaign.py', HERE / 'C2_BUILD_BINDING_REVIEW.json',
                  ROUND / 'scripts/run_locked_plan.py', ROUND / 'scripts/run_campaign.py', CODEC_PATH,
                  Path(__file__).resolve()))
    evidence = {'evidence/independent-audit.json': audit_path.read_bytes()}
    for path in sorted(paths):
        evidence['evidence/repo/' + path.relative_to(ROOT).as_posix()] = path.read_bytes()
    return evidence


def restore_archive(archive, out, packer):
    require(not out.exists(), 'restored destination already exists')
    description = load(archive / 'archive-receipt.json')
    require(description['format'] == FORMAT and description['codec_sha256'] == CODEC_SHA,
            'unsupported archive/codec identity')
    for name, wanted in description['artifact_sha256'].items():
        require(sha(archive / safe_name(name)) == wanted, 'packed artifact SHA differs: ' + name)
    with lzma.open(archive / 'metadata.json.xz', 'rb') as stream:
        metadata = json.load(stream)
    index, ids = description['member_index'], description['job_ids']
    require(metadata['format'] == FORMAT and metadata['job_ids'] == ids, 'metadata coverage differs')
    small = metadata['exact_files_base64']
    expected_small = set(SMALL) | set(description['evidence_members'])
    require(set(small) == expected_small and all(n.startswith('evidence/') for n in description['evidence_members']),
            'metadata/external evidence coverage differs')
    require(set(index) == expected_small | {'runs.jsonl.gz'} | {f'records/{i}.json.gz' for i in ids},
            'original member index coverage differs')
    require(set(description['record_gzip']) == set(ids), 'record gzip recipes omitted/added')
    out.mkdir(parents=True)
    for name, encoded in small.items():
        checked_write(out, name, base64.b64decode(encoded, validate=True), index)
    ledger = load(out / 'attempt-ledger.json')
    require([e['id'] for e in ledger] == ids, 'restored ledger job order differs')
    entries = {e['id']: e for e in ledger}
    jobs = load(out / 'manifest.json')['plan']['jobs']
    require([j['id'] for j in jobs] == ids, 'restored manifest job order differs')

    class RestoreRecords:
        def __init__(self, canonical):
            self.canonical, self.index = canonical, 0

        def write(self, raw):
            require(raw.endswith(b'\n') and raw.count(b'\n') == 1 and self.index < len(ids),
                    'raw record framing/coverage differs')
            record, job_id = json.loads(raw), ids[self.index]
            require(record['job'] == jobs[self.index], 'restored original job differs')
            entry, recipe = entries[job_id], description['record_gzip'][job_id]
            require(sha_bytes(raw) == entry['raw_line_sha256'] == recipe['raw_sha256'], 'original raw record differs')
            require(record['stdout_sha256'] == entry['stdout_sha256'], 'ledger stdout identity differs')
            compressed = record_gzip(raw, recipe['header_hex'])
            require(sha_bytes(compressed) == entry['record_sha256'],
                    'per-job DEFLATE bytes differ; compatible compressor required; no identity claim made')
            checked_write(out, f'records/{job_id}.json.gz', compressed, index)
            self.canonical.write(raw)
            self.canonical.flush()
            self.index += 1
            return len(raw)

    with (out / 'runs.jsonl.gz').open('xb') as disk:
        with gzip.GzipFile(filename='runs.jsonl', fileobj=disk, mode='wb', mtime=0, compresslevel=9) as canonical:
            writer = RestoreRecords(canonical)
            footer = packer.consume(archive / 'runs.hist.jsonl.xz', output=writer, receipt=out / 'receipt.json')
    require(writer.index == len(ids), 'some original records were not restored')
    require(footer['receipt_sha256'] == sha(out / 'receipt.json'), 'packed footer/original receipt SHA differs')
    for name, wanted in index.items():
        path = out / safe_name(name)
        require(path.stat().st_size == wanted['bytes'] and sha(path) == wanted['sha256'],
                'restored full-file identity differs: ' + name)
    result = dict(status='verified_exact_original_files', format=FORMAT, records=len(ids),
                  campaign_files=len(ids) + 5, evidence_files=len(description['evidence_members']),
                  raw_sha256=footer['raw_sha256'], canonical_gzip_sha256=sha(out / 'runs.jsonl.gz'),
                  archive_receipt_sha256=sha(archive / 'archive-receipt.json'),
                  verification_runtime=runtime(), packed_verification_runtime=description['verification_runtime'],
                  canonical_gzip_bit_identical=True, every_per_job_gzip_bit_identical=True,
                  every_ledger_metadata_and_source_byte_identical=True, benchmark_executed=False)
    write_json(out / 'RESTORE_CHECK.json', result)
    return result


def pack_payload(source, destination, evidence, packer, preset=6, synthetic=False):
    """Data codec; production CLI applies the strict complete-C2 gate first."""
    require(not destination.exists(), 'refusing to overwrite an archive')
    final, manifest, ledger = load(source / 'receipt.json'), load(source / 'manifest.json'), load(source / 'attempt-ledger.json')
    ids = [j['id'] for j in manifest['plan']['jobs']]
    require([e['id'] for e in ledger] == ids, 'canonical/ledger coverage differs')
    require(sha(source / 'runs.jsonl.gz') == final['archive_sha256'], 'canonical source SHA differs')
    index, small, recipes = {}, {}, {}

    def retain(name, raw, include=True):
        index[name] = dict(bytes=len(raw), sha256=sha_bytes(raw))
        if include:
            small[name] = base64.b64encode(raw).decode('ascii')

    for name in SMALL:
        retain(name, (source / name).read_bytes())
    for name, data in evidence.items():
        require(name.startswith('evidence/'), 'external evidence must be under evidence/')
        safe_name(name)
        retain(name, data)
    index['runs.jsonl.gz'] = dict(bytes=(source / 'runs.jsonl.gz').stat().st_size, sha256=final['archive_sha256'])
    raw_sha, nrecords = hashlib.sha256(), 0
    with gzip.open(source / 'runs.jsonl.gz', 'rb') as stream:
        for at, raw in enumerate(stream):
            require(at < len(ids) and raw.endswith(b'\n'), 'canonical source framing differs')
            entry, job = ledger[at], manifest['plan']['jobs'][at]
            name = f"records/{job['id']}.json.gz"
            compressed = (source / name).read_bytes()
            require(gzip.decompress(compressed) == raw and sha_bytes(compressed) == entry['record_sha256'] and
                    sha_bytes(raw) == entry['raw_line_sha256'], 'canonical/per-job/ledger bytes differ')
            require(json.loads(raw)['job'] == job, 'canonical original job differs')
            packer.check_stdout(raw)
            require(record_gzip(raw, compressed[:10].hex()) == compressed, 'current compressor cannot reproduce per-job bytes')
            retain(name, compressed, False)
            recipes[job['id']] = dict(header_hex=compressed[:10].hex(), raw_sha256=sha_bytes(raw))
            raw_sha.update(raw)
            nrecords += 1
    require(nrecords == len(ids) and raw_sha.hexdigest() == final['raw_sha256'], 'canonical raw stream differs')
    destination.mkdir(parents=True)
    packed = packer.pack(source / 'runs.jsonl.gz', destination / 'runs.hist.jsonl.xz', source / 'receipt.json', preset)
    capsule = dict(format=FORMAT, job_ids=ids, exact_files_base64=small)
    with (destination / 'metadata.json.xz').open('xb') as disk, lzma.LZMAFile(disk, 'w', preset=preset) as output:
        output.write((json.dumps(capsule, separators=(',', ':')) + '\n').encode())
    description = dict(format=FORMAT, created_utc=datetime.now(timezone.utc).isoformat(), synthetic_only=synthetic,
                       job_ids=ids, member_index=index, evidence_members=sorted(evidence), record_gzip=recipes,
                       verification_runtime=runtime(), codec_sha256=CODEC_SHA, archive_tool_sha256=sha(Path(__file__)),
                       artifact_sha256={n: sha(destination / n) for n in ('runs.hist.jsonl.xz', 'metadata.json.xz')},
                       packed_stream=packed, original_source_directory_historical=str(source.resolve()),
                       compression='canonical GzipFile FNAME=runs.jsonl, level9, mtime0, flush every exact row; per-job gzip.compress level9 mtime0 with original 10-byte header',
                       compatibility='Raw record/source bytes are portable. Exact DEFLATE restoration requires a compatible compressor and always checks original whole-file SHA.',
                       original_source_untouched=True, omitted_nonmeasurement_file='emergency-reserve.bin')
    write_json(destination / 'archive-receipt.json', description)
    with tempfile.TemporaryDirectory(prefix='nazo-c2-roundtrip-', dir='/tmp') as temporary:
        restored = Path(temporary) / 'restored'
        proof = restore_archive(destination, restored, packer)
        for name in index:
            if name in evidence:
                require((restored / name).read_bytes() == evidence[name], 'restored frozen evidence changed')
            else:
                require(sha(source / name) == sha(restored / name), 'original/restored file identity differs')
        proof.update(original_to_restored_files_checked=len(index), original_directory_untouched=True,
                     original_campaign_bytes=sum(v['bytes'] for n, v in index.items() if n not in evidence),
                     packed_payload_and_index_bytes=sum(p.stat().st_size for p in destination.iterdir()),
                     source_and_protocol_evidence_preserved=True, synthetic_only=synthetic)
        write_json(destination / 'ROUNDTRIP_CHECK.json', proof)
    return proof


def self_test(packer):
    with tempfile.TemporaryDirectory(prefix='nazo-c2-archive-synthetic-', dir='/tmp') as temporary:
        base = Path(temporary)
        source = base / 'source'
        (source / 'records').mkdir(parents=True)
        ledger, jobs, raw_hash = [], [], hashlib.sha256()
        with (source / 'runs.jsonl.gz').open('xb') as disk:
            with gzip.GzipFile(filename='runs.jsonl', fileobj=disk, mode='wb', mtime=0, compresslevel=9) as canonical:
                for i in range(3):
                    job = dict(id=f'{i:03}', synthetic_only=True)
                    stdout = '{"histogram":[[0,1],[19,2]],"float":1.23000e+03,"negative_zero":-0.0}\n'
                    record = dict(job=job, stdout=stdout, stdout_sha256=sha_bytes(stdout.encode()), runner_wall_seconds=0.125)
                    raw = (json.dumps(record, separators=(',', ':')) + '\n').encode().replace(b':0.125', b':1.25000e-01')
                    compressed = gzip.compress(raw, compresslevel=9, mtime=0)
                    compressed = compressed[:9] + bytes([255 if i % 2 else 3]) + compressed[10:]
                    (source / 'records' / f'{i:03}.json.gz').write_bytes(compressed)
                    ledger.append(dict(id=job['id'], record_sha256=sha_bytes(compressed), raw_line_sha256=sha_bytes(raw),
                                       stdout_sha256=record['stdout_sha256']))
                    jobs.append(job)
                    raw_hash.update(raw)
                    canonical.write(raw)
                    canonical.flush()
        write_json(source / 'manifest.json', dict(plan=dict(jobs=jobs), synthetic_only=True))
        write_json(source / 'attempt-ledger.json', ledger)
        (source / 'summary.csv').write_bytes(b'id,value\r\n000,1.25000e-01\r\n')
        write_json(source / 'receipt.json', dict(raw_sha256=raw_hash.hexdigest(), archive_sha256=sha(source / 'runs.jsonl.gz'), synthetic_only=True))
        result = pack_payload(source, base / 'packed', {'evidence/repo/toy.rs': b'// synthetic source\n'}, packer,
                              preset=0, synthetic=True)
        require(result['canonical_gzip_bit_identical'] and result['every_per_job_gzip_bit_identical'], 'synthetic gzip identity failed')
        restore_archive(base / 'packed', base / 'second-restore', packer)
        print(json.dumps(dict(status='passed', synthetic_only=True, formal_measurement_data_read=False,
                              records=3, exact_canonical_and_per_job_gzip=True,
                              checks=['histogram/raw-float bytes', 'ledger/source/CSV bytes',
                                      'original gzip OS-header restoration', 'independent second restore']), sort_keys=True))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    subs = parser.add_subparsers(dest='action', required=True)
    pack = subs.add_parser('pack')
    pack.add_argument('--source', type=Path, required=True)
    pack.add_argument('--audit', type=Path, required=True)
    pack.add_argument('--out', type=Path, required=True)
    restore = subs.add_parser('restore')
    restore.add_argument('--archive', type=Path, required=True)
    restore.add_argument('--out', type=Path, required=True)
    subs.add_parser('self-test')
    args = parser.parse_args()
    packer = codec()
    if args.action == 'self-test':
        require(0 in os.sched_getaffinity(0), 'synthetic checks require CPU 0')
        os.sched_setaffinity(0, {0})
        self_test(packer)
        return
    require(not args.out.resolve().exists(), 'output path already exists')
    if args.action == 'restore':
        require(not args.out.resolve().is_relative_to(ROOT), 'restore large records outside the git repository')
    with coordinated():
        if args.action == 'pack':
            validate_complete_c2(args.source, args.audit)
            result = pack_payload(args.source, args.out, frozen_evidence(args.audit), packer)
        else:
            result = restore_archive(args.archive, args.out, packer)
    print(json.dumps(result, indent=2, sort_keys=True))


if __name__ == '__main__':
    main()
