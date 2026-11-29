#!/usr/bin/env python3
"""Lossless portable IO-suffix archive/restore; never executes a benchmark."""
import argparse
import base64
import contextlib
import datetime
import fcntl
import gzip
import hashlib
import importlib.util
import json
import lzma
import os
from pathlib import Path, PurePosixPath
import platform
import tempfile
import zlib

ROOT = Path(__file__).resolve().parents[3]
LOCK = Path('/tmp/nazo-state-round5-timing.lock')
CODEC_PATH = ROOT / 'research/33-full-engine-round8/scripts/pack_results.py'
TOP_FILES = ('manifest.json', 'checkpoint.json', 'receipt.json')
INCIDENT_MANIFEST = 'evidence/original-campaign-manifest.json'
SMALL_JOB_FILES = ('attempt-start.json', 'result.json', 'lock-release.json')
JOB_FILES = (*SMALL_JOB_FILES, 'record.json.gz', 'stdout.txt', 'stderr.txt')
FORMAT = 'nazo-io-suffix-lossless-v1'


def require(ok, message):
    if not ok:
        raise ValueError(message)


def sha_bytes(data):
    return hashlib.sha256(data).hexdigest()


def sha(path):
    h = hashlib.sha256()
    with path.open('rb') as stream:
        for block in iter(lambda: stream.read(1 << 20), b''):
            h.update(block)
    return h.hexdigest()


def read_json(path):
    return json.loads(path.read_bytes())


def write_json(path, value):
    with path.open('x') as stream:
        json.dump(value, stream, indent=2, sort_keys=True)
        stream.write('\n')


def runtime():
    return dict(python=platform.python_version(), zlib_build=zlib.ZLIB_VERSION, zlib_runtime=zlib.ZLIB_RUNTIME_VERSION)


def codec():
    spec = importlib.util.spec_from_file_location('nazo_lossless_record_codec', CODEC_PATH)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


@contextlib.contextmanager
def lock_for_artifacts():
    allowed = os.sched_getaffinity(0)
    os.sched_setaffinity(0, {0 if 0 in allowed else min(allowed)})
    with LOCK.open('a+b') as handle:
        print(json.dumps(dict(event='waiting_common_lock_for_artifact_preservation')), flush=True)
        fcntl.flock(handle.fileno(), fcntl.LOCK_EX)
        opened, named = os.fstat(handle.fileno()), LOCK.stat()
        require((opened.st_dev, opened.st_ino) == (named.st_dev, named.st_ino), 'common lock path replaced')
        try:
            yield
        finally:
            named = LOCK.stat()
            require((opened.st_dev, opened.st_ino) == (named.st_dev, named.st_ino), 'common lock replaced during archival')
            fcntl.flock(handle.fileno(), fcntl.LOCK_UN)


def safe_name(name):
    path = PurePosixPath(name)
    require(not path.is_absolute() and '..' not in path.parts and name == path.as_posix(), 'unsafe archive member name')
    return Path(*path.parts)


def compressed_record(raw, original_header):
    compressed = gzip.compress(raw, compresslevel=1, mtime=0)
    header = bytes.fromhex(original_header)
    require(len(header) == 10 and header[:3] == b'\x1f\x8b\x08' and header[3] == 0 and header[4:8] == b'\0' * 4,
            'unsupported original gzip header')
    # Python versions/platforms differ in the gzip OS byte. Preserve the exact
    # observed original header; a differing DEFLATE body still fails its SHA.
    return header + compressed[10:]


def checked_write(root, name, data, index):
    require(name in index, 'unexpected reconstructed member: ' + name)
    wanted = index[name]
    require(len(data) == wanted['bytes'] and sha_bytes(data) == wanted['sha256'], 'reconstructed bytes differ: ' + name)
    path = root / safe_name(name)
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open('xb') as stream:
        stream.write(data)


def restore_archive(archive, out, packer):
    require(not out.exists(), 'refusing to overwrite a restored directory')
    description = read_json(archive / 'archive-receipt.json')
    require(description['format'] == FORMAT, 'unsupported suffix archive')
    for name, wanted in description['artifact_sha256'].items():
        require(sha(archive / safe_name(name)) == wanted, 'packed artifact SHA differs: ' + name)
    with lzma.open(archive / 'metadata.json.xz', 'rb') as stream:
        capsule = json.load(stream)
    require(capsule['format'] == FORMAT, 'metadata capsule format differs')
    require(capsule['job_ids'] == description['job_ids'], 'capsule job IDs differ')
    index, entries = description['original_file_index'], capsule['exact_files_base64']
    expected_small = set(TOP_FILES) | {INCIDENT_MANIFEST} | {f'jobs/{job_id}/{name}' for job_id in description['job_ids'] for name in SMALL_JOB_FILES}
    require(set(entries) == expected_small, 'small-file capsule coverage differs')
    out.mkdir(parents=True)
    for name, text in entries.items():
        checked_write(out, name, base64.b64decode(text, validate=True), index)

    class RestoreJobs:
        def __init__(self):
            self.ids = []

        def write(self, raw):
            require(raw.endswith(b'\n') and raw.count(b'\n') == 1, 'canonical record line framing differs')
            record = json.loads(raw)
            job_id = record['job']['id']
            require(len(self.ids) < len(description['job_ids']) and job_id == description['job_ids'][len(self.ids)],
                    'canonical job order/coverage differs')
            root_name = f'jobs/{job_id}/'
            recipe = description['record_gzip'][job_id]
            require(sha_bytes(raw) == recipe['raw_sha256'], 'original record JSONL identity differs')
            gz = compressed_record(raw, recipe['header_hex'])
            require(sha_bytes(gz) == index[root_name + 'record.json.gz']['sha256'],
                    'record.gz DEFLATE bytes differ; use a compatible original Python/zlib runtime; no identity claim made')
            checked_write(out, root_name + 'record.json.gz', gz, index)
            for role in ('stdout', 'stderr'):
                checked_write(out, root_name + role + '.txt', record[role].encode(), index)
            self.ids.append(job_id)
            return len(raw)

    writer = RestoreJobs()
    footer = packer.consume(archive / 'records.hist.jsonl.xz', output=writer,
                            receipt=archive / 'canonical-stream-receipt.json')
    require(writer.ids == description['job_ids'], 'not every original job folder restored')
    expected_names = set(TOP_FILES) | {INCIDENT_MANIFEST} | {f'jobs/{job_id}/{name}' for job_id in description['job_ids'] for name in JOB_FILES}
    require(set(index) == expected_names, 'original member index coverage differs')
    for name, wanted in index.items():
        path = out / safe_name(name)
        require(path.stat().st_size == wanted['bytes'] and sha(path) == wanted['sha256'], 'final restored member differs: ' + name)
    result = dict(status='verified_exact_original_files', format=FORMAT, jobs=len(writer.ids), files=len(index),
                  canonical_raw_sha256=footer['raw_sha256'], archive_receipt_sha256=sha(archive / 'archive-receipt.json'),
                  original_runtime=description['compression_runtime'], restore_runtime=runtime(),
                  every_record_gzip_bit_identical=True, every_stdout_stderr_bit_identical=True,
                  every_small_receipt_bit_identical=True, benchmark_executed=False)
    write_json(out / 'RESTORE_CHECK.json', result)
    return result


def pack_archive(source, destination, packer):
    require(not destination.exists(), 'refusing to overwrite an archive')
    manifest, final = read_json(source / 'manifest.json'), read_json(source / 'receipt.json')
    jobs = manifest['remaining_jobs']
    ids = [job['id'] for job in jobs]
    require(manifest['kind'] == 'explicit_io_recovery' and ids == [f'{i:03}' for i in range(165, 282)], 'wrong recovery segment')
    require(final['complete'] is True and final['failures'] == [] and final['attempted_ids'] == final['completed_ids'] == ids,
            'finalized clean suffix receipt required; live or incomplete output is not archived')
    require(read_json(source / 'checkpoint.json') == final, 'final checkpoint/receipt differ')
    require(final['measurements_complete_for_original_plan'] is False and final['accounting_expected_unavailable_ids'] == ['164'] and
            manifest['do_not_pool_segments_for_adoption'] is True, 'missing-result/segment protocol disclosure changed')
    require(sorted(p.name for p in (source / 'jobs').iterdir()) == ids, 'unexpected or missing job directories')
    destination.mkdir(parents=True)
    index, small, recipes = {}, {}, {}

    def retain(name, data, capsule=False):
        index[name] = dict(bytes=len(data), sha256=sha_bytes(data))
        if capsule:
            small[name] = base64.b64encode(data).decode('ascii')

    for name in TOP_FILES:
        retain(name, (source / name).read_bytes(), True)
    incident_manifest_ref = manifest['incident']['original_manifest']
    incident_manifest_path = Path(incident_manifest_ref['path'])
    incident_manifest_bytes = incident_manifest_path.read_bytes()
    require(sha_bytes(incident_manifest_bytes) == incident_manifest_ref['sha256'], 'original interrupted manifest identity differs')
    retain(INCIDENT_MANIFEST, incident_manifest_bytes, True)
    with tempfile.TemporaryDirectory(prefix='nazo-io-pack-', dir='/tmp') as temporary:
        working = Path(temporary)
        canonical = working / 'runs.jsonl.gz'
        raw_hash, raw_bytes = hashlib.sha256(), 0
        with canonical.open('xb') as disk, gzip.GzipFile(filename='runs.jsonl', fileobj=disk, mode='wb', mtime=0, compresslevel=9) as output:
            for job in jobs:
                folder = source / 'jobs' / job['id']
                require(set(p.name for p in folder.iterdir()) == set(JOB_FILES), 'unexpected job artifact; refuse silent omission')
                original_gz = (folder / 'record.json.gz').read_bytes()
                raw = gzip.decompress(original_gz)
                require(raw.endswith(b'\n') and raw.count(b'\n') == 1, 'original record framing differs')
                record = json.loads(raw)
                require(record['job'] == job and record['exit_code'] == 0 and 'error' not in record, 'unsuccessful/mismatched job record')
                packer.check_stdout(raw)
                require(compressed_record(raw, original_gz[:10].hex()) == original_gz, 'frozen per-record gzip recipe did not reproduce original')
                result = read_json(folder / 'result.json')
                require(result['status'] == 'success' and result['raw_record_sha256'] == sha_bytes(raw) and
                        result['record_sha256'] == sha_bytes(original_gz), 'job result receipt identity differs')
                recipes[job['id']] = dict(header_hex=original_gz[:10].hex(), raw_sha256=sha_bytes(raw))
                for name in JOB_FILES:
                    data = (folder / name).read_bytes()
                    retain(f"jobs/{job['id']}/{name}", data, name in SMALL_JOB_FILES)
                    if name in ('stdout.txt', 'stderr.txt'):
                        role = name.split('.')[0]
                        require(data == record[role].encode() and sha_bytes(data) == record[role + '_file_sha256'] == result[role + '_file_sha256'],
                                'original process stream cannot be exactly reconstructed from record text')
                output.write(raw)
                output.flush()
                raw_hash.update(raw)
                raw_bytes += len(raw)
        canonical_receipt = dict(raw_sha256=raw_hash.hexdigest(), archive_sha256=sha(canonical), raw_bytes=raw_bytes,
                                 records=len(ids), job_ids=ids, derived_stream=True, original_per_job_bytes_preserved=True,
                                 format_scope='canonical concatenation of exact original raw JSONL record lines')
        write_json(destination / 'canonical-stream-receipt.json', canonical_receipt)
        packed = packer.pack(canonical, destination / 'records.hist.jsonl.xz', destination / 'canonical-stream-receipt.json')
        capsule = dict(format=FORMAT, job_ids=ids, exact_files_base64=small)
        with (destination / 'metadata.json.xz').open('xb') as disk, lzma.LZMAFile(disk, 'w', preset=6) as output:
            output.write((json.dumps(capsule, separators=(',', ':')) + '\n').encode())
        description = dict(format=FORMAT, created_at_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),
                           job_ids=ids, original_file_index=index, record_gzip=recipes,
                           compression_runtime=runtime(), gzip_recipe='gzip.compress(exact_raw_line, compresslevel=1, mtime=0); preserve original 10-byte header',
                           gzip_compatibility='raw/text recovery is portable; exact DEFLATE identity requires a compatible compressor and is always checked',
                           codec_sha256=sha(CODEC_PATH), archive_tool_sha256=sha(Path(__file__)),
                           artifact_sha256={name: sha(destination / name) for name in
                                            ('records.hist.jsonl.xz', 'metadata.json.xz', 'canonical-stream-receipt.json')},
                           packed_stream=packed, source_directory_historical=str(source.resolve()),
                           source_manifest_sha256=sha(source / 'manifest.json'), source_receipt_sha256=sha(source / 'receipt.json'),
                           original_plan_unavailable_attempts=['164'], original_segment='original_nonexclusive', suffix_segment='io_recovery_locked',
                           do_not_pool_segments_for_adoption=True, omitted_nonmeasurement_file='io-emergency-reserve.bin',
                           large_uncompressed_records_stored_in_repository=False)
        write_json(destination / 'archive-receipt.json', description)
        restored = working / 'restored'
        proof = restore_archive(destination, restored, packer)
        for name in index:
            original_path = incident_manifest_path if name == INCIDENT_MANIFEST else source / safe_name(name)
            require(sha(original_path) == sha(restored / safe_name(name)), 'original/restored final comparison differs')
        proof.update(original_to_restored_files_checked=len(index), original_directory_untouched=True,
                     packed_payload_and_index_bytes=sum(p.stat().st_size for p in destination.iterdir()),
                     original_measurement_file_bytes=sum(v['bytes'] for v in index.values()))
        write_json(destination / 'ROUNDTRIP_CHECK.json', proof)
    return proof


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest='action', required=True)
    pack = sub.add_parser('pack')
    pack.add_argument('--source', type=Path, default=Path('/tmp/nazo-p8-io-suffix-9a14c82de1a3'))
    pack.add_argument('--out', type=Path, default=Path('/tmp/nazo-p8-io-suffix-packed-9a14c82de1a3'))
    restore = sub.add_parser('restore')
    restore.add_argument('--archive', type=Path, required=True)
    restore.add_argument('--out', type=Path, required=True)
    args = parser.parse_args()
    args.out = args.out.resolve()
    if args.action == 'restore':
        require(not args.out.is_relative_to(ROOT), 'restore large original folders outside the git repository')
    with lock_for_artifacts():
        packer = codec()
        result = pack_archive(args.source.resolve(), args.out, packer) if args.action == 'pack' else restore_archive(args.archive.resolve(), args.out, packer)
    print(json.dumps(result, indent=2, sort_keys=True))


if __name__ == '__main__':
    main()
