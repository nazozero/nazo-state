#!/usr/bin/env python3
"""Recalculate the completed scalar AA panel from the compact non-ELF evidence.

The trusted independent reviewer is copied byte for byte into a temporary I/O
layout. No archived harness or product executable is run. Excluded ELF hashes
are linked to the original full-stream receipts, never reported as rehashed.
"""
import argparse
import ast
import contextlib
import hashlib
import io
import json
from pathlib import Path, PurePosixPath
import runpy
import shutil
import tempfile
import zipfile


def digest(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', type=Path)
    args = parser.parse_args()
    root = Path(__file__).resolve().parent
    manifest = json.loads((root / 'file-manifest.json').read_text())
    for name, receipt in manifest.items():
        path = root / name
        assert path.stat().st_size == receipt['bytes'], name
        assert digest(path) == receipt['sha256'], name

    derivation = json.loads((root / 'manifests/derivation.json').read_text())
    original = json.loads((root / 'manifests/cluster-original-artifact-members.json').read_text())
    assert original['artifact_id'] == derivation['cluster_original_artifact']['id'] == 16528686179
    assert original['archive_sha256'] == derivation['cluster_original_artifact']['sha256']
    assert original['archive_bytes'] == derivation['cluster_original_artifact']['bytes']
    omitted = {row['name']: row for row in derivation['omitted_elf_members']}
    expected_omitted = {
        'builds/baseline/drivers/service-driver', 'builds/baseline/server',
        'builds/cosine/drivers/service-driver', 'builds/cosine/server',
    }
    assert set(omitted) == expected_omitted
    for name, receipt in omitted.items():
        assert {key: value for key, value in receipt.items() if key != 'name'} == original['members'][name]

    derived = derivation['cluster_derived_archive']
    compact = root / derived['path']
    assert compact.stat().st_size == derived['bytes']
    assert digest(compact) == derived['sha256']
    with zipfile.ZipFile(compact) as archive:
        names = archive.namelist()
        assert len(names) == len(set(names)) == derived['kept_members'] == 532
        assert set(names) == set(original['members']) - expected_omitted
        for info in archive.infolist():
            name = PurePosixPath(info.filename)
            assert not name.is_absolute() and '..' not in name.parts
            receipt = original['members'][info.filename]
            assert info.file_size == receipt['bytes']
            with archive.open(info) as stream:
                assert hashlib.file_digest(stream, 'sha256').hexdigest() == receipt['sha256'], info.filename

    reviewer = root / 'reviews/verify_cluster_archive.py'
    source = reviewer.read_bytes()
    reviewer_sha = hashlib.sha256(source).hexdigest()
    assert reviewer_sha == 'd14c1c8bebd6853bca28c25663d0ad8d9968954256ec3c4f6938cfa4e8a60dfe'
    reviewer_ast = ast.dump(ast.parse(source), include_attributes=False)
    canonical = json.loads((root / 'reviews/cluster-independent-review.json').read_text())
    with tempfile.TemporaryDirectory(prefix='cosine-cluster-portable-') as tmp:
        temporary = Path(tmp)
        copied_reviewer = temporary / 'verify_cluster_archive.py'
        copied_reviewer.write_bytes(source)
        assert copied_reviewer.read_bytes() == source
        assert ast.dump(ast.parse(copied_reviewer.read_bytes()), include_attributes=False) == reviewer_ast
        # This is only the filename expected by the unchanged reviewer. The
        # bytes are the derived archive, not the original GitHub ZIP identity.
        shutil.copyfile(compact, temporary / 'cosine-cluster-perf-48795292195.zip')
        (temporary / 'cluster-artifact-inspection.json').write_text(
            json.dumps({'members': original['members']}) + '\n')
        captured = io.StringIO()
        with contextlib.redirect_stdout(captured):
            runpy.run_path(str(copied_reviewer), run_name='__main__')
        recomputed = json.loads((temporary / 'cluster-independent-review.json').read_text())
        assert recomputed == canonical

    receipt = {
        'passed': True,
        'mode': 'portable_nonelf_raw_metric_recalculation',
        'run': 48795292195,
        'job': 150020518536,
        'artifact': 16528686179,
        'derived_archive_sha256': derived['sha256'],
        'retained_nonelf_members_rehashed': 532,
        'excluded_elf_members_rehashed_offline': 0,
        'excluded_elf_prior_full_stream_receipts_bound': list(omitted.values()),
        'elf_scope': 'Four excluded ELF identities are linked to prior full-stream SHA-256 receipts; their bytes are absent and were not rehashed offline.',
        'reviewer_sha256': reviewer_sha,
        'reviewer_ast_sha256': hashlib.sha256(reviewer_ast.encode()).hexdigest(),
        'reviewer_source_and_all_numeric_ASTs_unchanged': True,
        'io_adapter': 'Temporary legacy filename aliases only the compact derived ZIP; original GitHub ZIP identity is not claimed for that alias.',
        'canonical_original_review_matches': True,
        'timed_windows_recalculated': recomputed['timed_windows'],
        'timed_operations_recalculated': recomputed['timed_operations'],
        'actual_timed_seconds': recomputed['actual_timed_seconds'],
        'fresh_clusters_verified': recomputed['fresh_clusters_verified'],
        'traced_complete_preflight_responses_verified': recomputed['traced_complete_preflight_responses_verified'],
        'cases': recomputed['cases'],
        'diagnosis': recomputed['diagnosis'],
        'AB_windows': recomputed['AB_windows'],
        'performance_conclusion': None,
        'product_execution': False,
        'archived_harness_execution': False,
    }
    if args.output:
        args.output.write_text(json.dumps(receipt, indent=2) + '\n')
    print(json.dumps(receipt, indent=2))


if __name__ == '__main__':
    main()
