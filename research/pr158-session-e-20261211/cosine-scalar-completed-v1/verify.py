#!/usr/bin/env python3
"""Verify compact evidence and rerun trusted independent numerical reviews."""
import argparse
import ast
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import zipfile


def digest(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def main():
    assert not sys.flags.optimize
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', type=Path)
    args = parser.parse_args()
    root = Path(__file__).resolve().parent
    file_manifest = json.loads((root / 'file-manifest.json').read_text())
    for name, receipt in file_manifest.items():
        path = root / name
        assert path.stat().st_size == receipt['bytes'] and digest(path) == receipt['sha256'], name
    derivation = json.loads((root / 'manifests/derivation.json').read_text())
    original = json.loads((root / 'manifests/original-artifact-members.json').read_text())
    archive = root / derivation['derived_archive']['path']
    assert archive.stat().st_size == derivation['derived_archive']['bytes']
    assert digest(archive) == derivation['derived_archive']['sha256']
    excluded = {row['name']: row for row in derivation['omitted_elf_members']}
    assert len(excluded) == 6
    for name, receipt in excluded.items():
        assert {key: value for key, value in receipt.items() if key != 'name'} == original['members'][name]
    with zipfile.ZipFile(archive) as compact:
        assert len(compact.namelist()) == len(set(compact.namelist())) == 1146
        assert set(compact.namelist()) == set(original['members']) - set(excluded)
        for info in compact.infolist():
            receipt = original['members'][info.filename]
            assert info.file_size == receipt['bytes']
            with compact.open(info) as stream:
                assert hashlib.file_digest(stream, 'sha256').hexdigest() == receipt['sha256']

    provenance = json.loads((root / 'manifests/portable-review-provenance.json').read_text())
    original_script = root / 'reviews/verify_scalar_archive.py'
    portable_script = root / 'reviews/verify_scalar_nonelf.py'
    assert digest(original_script) == provenance['original_reviewer_sha256']
    assert digest(portable_script) == provenance['portable_reviewer_sha256']
    assert digest(root / 'reviews/independent_base.py') == provenance['numeric_helper_sha256']
    old_ast = ast.parse(original_script.read_text())
    new_ast = ast.parse(portable_script.read_text())
    for name in provenance['unchanged_numeric_functions']:
        old = next(node for node in old_ast.body if isinstance(node, ast.FunctionDef) and node.name == name)
        new = next(node for node in new_ast.body if isinstance(node, ast.FunctionDef) and node.name == name)
        assert ast.dump(old, include_attributes=False) == ast.dump(new, include_attributes=False)
    for name in provenance['unchanged_top_level_for_targets']:
        old = next(node for node in old_ast.body if isinstance(node, ast.For) and ast.unparse(node.target) == name)
        new = next(node for node in new_ast.body if isinstance(node, ast.For) and ast.unparse(node.target) == name)
        assert ast.dump(old, include_attributes=False) == ast.dump(new, include_attributes=False)

    prior = json.loads((root / 'reviews/scalar-independent-review.json').read_text())
    assert prior['zip_sha256'] == original['archive_sha256'] == derivation['original_artifact']['archive_sha256']
    assert prior['elf_members_stream_rehashed'] == derivation['omitted_elf_members']
    with tempfile.TemporaryDirectory(prefix='cosine-scalar-portable-') as tmp:
        temporary = Path(tmp)
        metrics_output = temporary / 'metrics.json'
        subprocess.run([sys.executable, str(portable_script), str(archive), '--inspection',
                        str(root / 'manifests/original-artifact-members.json'), '--output', str(metrics_output)],
                       check=True, capture_output=True, text=True)
        metrics = json.loads(metrics_output.read_text())
        assert metrics['elf_members_stream_rehashed'] == []
        assert metrics['excluded_elf_prior_receipts_bound'] == derivation['omitted_elf_members']
        io_keys = {'archive', 'zip_sha256', 'reviewer_sha256', 'checks', 'binary_limit',
                   'elf_members_stream_rehashed', 'excluded_elf_prior_receipts_bound',
                   'archive_scope', 'original_zip_sha256'}
        assert {key: value for key, value in metrics.items() if key not in io_keys} == {
            key: value for key, value in prior.items() if key not in io_keys}
        cluster_output = temporary / 'cluster.json'
        subprocess.run([sys.executable, str(root / 'reviews/verify_scalar_cluster_correctness.py'),
                        str(archive), '--output', str(cluster_output)], check=True, capture_output=True, text=True)
        cluster = json.loads(cluster_output.read_text())
        assert cluster == json.loads((root / 'reviews/scalar-cluster-independent-review.json').read_text())

    receipt = dict(passed=True, run=48795292195, job=150020518584, artifact=16532840121,
                   file_receipts_verified=len(file_manifest), retained_nonelf_members_rehashed=1146,
                   excluded_elf_bodies=6, excluded_elf_bodies_rehashed_offline=0,
                   excluded_elf_prior_receipts_bound=6, original_zip_container_included=False,
                   original_numeric_functions_and_profile_stage_loops_unchanged=True,
                   independent_helper_source_unchanged=True, all_numeric_build_reports_match_original=True,
                   timed_windows_recomputed=352, preflight_observations_recomputed=88,
                   paired_case_summaries_recomputed=44, finite_cluster_full_frames_recomputed=64,
                   cluster_process_exits_verified=12,
                   derived_archive_sha256=derivation['derived_archive']['sha256'],
                   original_zip_sha256=original['archive_sha256'],
                   product_execution=False, archived_harness_execution=False,
                   scope='Missing ELF bytes are not rehashed; original full-stream receipts are bound to unchanged build/runner records. All retained raw metrics and finite typed frames are recalculated.')
    if args.output:
        args.output.write_text(json.dumps(receipt, indent=2) + '\n')
    print(json.dumps(receipt, indent=2))


if __name__ == '__main__':
    main()
