#!/usr/bin/env python3
"""Independently recover and compact this frozen interrupted archive; no workloads."""
import base64
import gzip
import hashlib
import importlib.util
import json
import lzma
import os
from pathlib import Path
import sys
import zlib

sys.dont_write_bytecode = True
ROOT = Path('/workspace/scratch/9a14c82de1a3/nazo-state')
SOURCE = Path('/tmp/nazo-p8-recovery-9a14c82de1a3')
OUT = SOURCE / 'independent'
PACK_SCRIPT = ROOT / 'research/33-full-engine-round8/scripts/pack_results.py'
SPEC = importlib.util.spec_from_file_location('round8_pack', PACK_SCRIPT)
PACK = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(PACK)
EXPECTED = 'c8a0f576e8ac27c9143f1e7c23b7ced048ee99a96e6b95ac53f1c7b04b535157'


def emit(phase, **data):
    print(json.dumps(dict(phase=phase, **data), separators=(',', ':')), flush=True)


def save(name, value):
    with (OUT / name).open('x') as output:
        json.dump(value, output, indent=2)
        output.write('\n')


def longest_common_prefix(left, right):
    offset = 0
    with left.open('rb') as a, right.open('rb') as b:
        while True:
            aa, bb = a.read(1 << 20), b.read(1 << 20)
            size = min(len(aa), len(bb))
            if aa[:size] != bb[:size]:
                return offset + next(i for i in range(size) if aa[i] != bb[i])
            offset += size
            if len(aa) != len(bb) or not aa:
                return offset


def main():
    PACK.require(os.sched_getaffinity(0) == {0}, 'run on CPU 0 under the common timing flock')
    original = SOURCE / 'interrupted.gz'
    prefix = SOURCE / 'valid-prefix.jsonl'
    provided_fragment = (SOURCE / 'partial-record.bin').read_bytes()
    plan_path = ROOT / 'research/33-full-engine-round8/PLAN.json'
    plan = json.loads(plan_path.read_text())
    decoded = zlib.decompressobj(16 + zlib.MAX_WBITS)
    raw_hash, compressed_hash = hashlib.sha256(), hashlib.sha256()
    carry, fragment, rows, broken = b'', bytearray(), [], False
    decoded_bytes = 0
    first_invalid_reason = None
    canonical = OUT / 'prefix.canonical.jsonl.gz'
    emit('independent_decode_started', source_bytes=original.stat().st_size)
    with original.open('rb') as source, prefix.open('rb') as expected_prefix, \
            PACK.new_output(canonical) as disk, \
            gzip.GzipFile(filename='runs.jsonl', fileobj=disk, mode='wb', mtime=0, compresslevel=9) as output:
        def process(data):
            nonlocal carry, broken, decoded_bytes, first_invalid_reason
            decoded_bytes += len(data)
            if broken:
                fragment.extend(data)
                return
            carry += data
            while b'\n' in carry:
                end = carry.index(b'\n') + 1
                line = carry[:end]
                try:
                    PACK.check_stdout(line)
                    row = json.loads(line)
                    PACK.require(row['job'] == plan['jobs'][len(rows)], 'job does not match the next original plan entry')
                except (ValueError, KeyError, IndexError) as error:
                    first_invalid_reason = str(error)
                    fragment.extend(carry)
                    carry = b''
                    broken = True
                    return
                PACK.require(expected_prefix.read(len(line)) == line, 'supplied complete prefix differs byte-for-byte')
                raw_hash.update(line)
                output.write(line)
                output.flush()
                rows.append(dict(id=row['job']['id'], exit_code=row.get('exit_code'),
                                 stdout_sha256=row['stdout_sha256'], has_error='error' in row))
                carry = carry[end:]
                if len(rows) % 40 == 0:
                    emit('complete_records_checked', records=len(rows))
        for block in iter(lambda: source.read(1 << 20), b''):
            compressed_hash.update(block)
            process(decoded.decompress(block))
        process(decoded.flush())
        fragment.extend(carry)
        PACK.require(not expected_prefix.read(1), 'supplied prefix has unread records')
        PACK.require(compressed_hash.hexdigest() == EXPECTED, 'interrupted gzip differs from the stated frozen hash')
        PACK.require(bytes(fragment) == provided_fragment, 'supplied raw fragment differs byte-for-byte')
        PACK.require(not decoded.eof and not decoded.unused_data and not decoded.unconsumed_tail,
                     'unexpected gzip ending or additional members')
        PACK.require(len(rows) == 164, 'expected 164 complete preserved records')
    raw_sha = raw_hash.hexdigest()
    canonical_sha = PACK.sha_file(canonical)
    scope = dict(common_timing_flock_held_for_original_measurements=False,
                 classification='nonexclusive observational', adoption_eligible=False,
                 note='Archive recovery under the lock does not change original measurement provenance.')
    missing = plan['jobs'][164]
    receipt = dict(format='nazo-complete-record-prefix-recovery-v1', complete=False,
                   records=len(rows), recorded_ids=[row['id'] for row in rows],
                   raw_bytes=prefix.stat().st_size, raw_sha256=raw_sha,
                   archive_sha256=canonical_sha,
                   archive_semantics='derived single-member gzip of all complete original records; not the damaged source archive',
                   original_interrupted_archive_sha256=EXPECTED,
                   original_interrupted_archive_bytes=original.stat().st_size,
                   original_gzip_eof=False, plan_sha256=PACK.sha_file(plan_path),
                   attempted_record_unrecoverable=dict(job=missing, engine_status='unknown', rerun=False),
                   unattempted_suffix_ids=[job['id'] for job in plan['jobs'][165:]],
                   timing_scope=scope)
    save('prefix-receipt.json', receipt)
    shared = longest_common_prefix(original, canonical)
    with original.open('rb') as source:
        source.seek(shared)
        suffix = source.read()
    fragment_text = bytes(fragment).decode('utf-8')
    PACK.require(not fragment_text.startswith('{') and '"stdout":' not in fragment_text,
                 'a structured partial record or stdout field needs further review')
    log_path = ROOT.parent / 'campaign-progress.log'
    log = log_path.read_bytes()
    capsule = dict(format='nazo-damaged-gzip-prefix-suffix-v1',
                   original_archive_sha256=EXPECTED, original_archive_bytes=original.stat().st_size,
                   canonical_prefix_gzip_sha256=canonical_sha,
                   canonical_prefix_gzip_bytes=canonical.stat().st_size,
                   copy_prefix_bytes=shared, suffix_bytes=len(suffix),
                   suffix_sha256=hashlib.sha256(suffix).hexdigest(),
                   suffix_base64=base64.b64encode(suffix).decode(),
                   raw_fragment_bytes=len(fragment), raw_fragment_sha256=hashlib.sha256(fragment).hexdigest(),
                   raw_fragment_base64=base64.b64encode(fragment).decode(),
                   original_progress_log_sha256=hashlib.sha256(log).hexdigest(),
                   original_progress_log_base64=base64.b64encode(log).decode(),
                   decoded_bytes=decoded_bytes, complete_record_bytes=prefix.stat().st_size,
                   first_invalid_record_error=first_invalid_reason, gzip_eof=False,
                   complete_record_checks=rows,
                   missing_attempt=dict(job=missing, status='attempted; no recoverable complete stdout; engine status unknown',
                                        fragment_is_json_object=False, fragment_contains_stdout_field=False),
                   timing_scope=scope,
                   reconstruction='canonical_prefix_gzip[:copy_prefix_bytes] + base64decode(suffix_base64)',
                   environment=dict(python=sys.version, executable=sys.executable,
                                    gzip_module=gzip.__file__, zlib=zlib.ZLIB_RUNTIME_VERSION,
                                    pack_script_sha256=PACK.sha_file(PACK_SCRIPT),
                                    recovery_script_sha256=PACK.sha_file(Path(__file__))))
    cap_path = OUT / 'damaged-provenance.json.xz'
    with PACK.new_output(cap_path) as disk, lzma.LZMAFile(disk, 'w', preset=6) as output:
        output.write((json.dumps(capsule, separators=(',', ':')) + '\n').encode())
    emit('independent_prefix_confirmed', records=len(rows), raw_bytes=prefix.stat().st_size,
         raw_sha256=raw_sha, gzip_bytes=canonical.stat().st_size, gzip_sha256=canonical_sha,
         common_prefix_bytes=shared, damaged_suffix_bytes=len(suffix), fragment_bytes=len(fragment),
         fragment_sha256=capsule['raw_fragment_sha256'])
    packed = OUT / 'runs.hist.jsonl.xz'
    packed_result = PACK.pack(canonical, packed, OUT / 'prefix-receipt.json', preset=6)
    emit('prefix_packed', **packed_result)
    verified = OUT / 'restored-prefix.verification.jsonl.gz'
    PACK.restore(packed, verified, OUT / 'prefix-receipt.json')
    # Use the saved capsule and the actually restored packed prefix, not in-memory originals.
    saved = json.loads(lzma.decompress(cap_path.read_bytes()))
    saved_suffix = base64.b64decode(saved['suffix_base64'], validate=True)
    saved_fragment = base64.b64decode(saved['raw_fragment_base64'], validate=True)
    PACK.require(saved_fragment == provided_fragment, 'saved fragment restoration mismatch')
    reconstructed = hashlib.sha256()
    reconstructed_bytes = 0
    with verified.open('rb') as restored_prefix, original.open('rb') as expected_original:
        remaining = saved['copy_prefix_bytes']
        while remaining:
            part = restored_prefix.read(min(1 << 20, remaining))
            PACK.require(part and part == expected_original.read(len(part)), 'reconstructed prefix byte mismatch')
            reconstructed.update(part)
            reconstructed_bytes += len(part)
            remaining -= len(part)
        PACK.require(saved_suffix == expected_original.read(), 'reconstructed damaged suffix byte mismatch')
        reconstructed.update(saved_suffix)
        reconstructed_bytes += len(saved_suffix)
    PACK.require(reconstructed.hexdigest() == EXPECTED and reconstructed_bytes == original.stat().st_size,
                 'original damaged archive reconstruction mismatch')
    check = dict(format='nazo-recovery-independent-check-v1', all_complete_records_preserved=len(rows),
                 stdout_hashes_checked_during_original_decode_and_packed_restore=True,
                 prefix_raw_sha256=raw_sha, restored_prefix_gzip_sha256=PACK.sha_file(verified),
                 original_damaged_archive_reconstruction_byte_comparison=True,
                 reconstructed_bytes=reconstructed_bytes, reconstructed_sha256=reconstructed.hexdigest(),
                 preserved_fragment_bytes=len(fragment), preserved_fragment_sha256=capsule['raw_fragment_sha256'],
                 job_164_complete_stdout_recovered=False, job_164_engine_status='unknown',
                 compact_files={p.name:dict(bytes=p.stat().st_size, sha256=PACK.sha_file(p))
                                for p in [packed, cap_path, OUT / 'prefix-receipt.json']},
                 timing_scope=scope, archive_recovery_affinity=[0],
                 archive_recovery_command_protocol='flock /tmp/nazo-state-round5-timing.lock; taskset -c 0')
    save('RECONSTRUCTION_CHECK.json', check)
    verified.unlink()
    emit('exact_reconstruction_verified', **check)


if __name__ == '__main__':
    main()
