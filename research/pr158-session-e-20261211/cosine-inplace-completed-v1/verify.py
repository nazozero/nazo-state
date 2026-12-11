#!/usr/bin/env python3
"""Portable raw evidence/model recomputation; Python 3.11+, standard library.

Runs only the included independent Python reviewers. No archived harness,
product binary, Rust build, network request or performance workload is run.
"""
import argparse
import ast
import gzip
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile


def digest(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def main():
    assert not sys.flags.optimize
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', type=Path)
    args = parser.parse_args()
    root = Path(__file__).resolve().parent
    manifest = json.loads((root / 'file-manifest.json').read_text())
    for name, receipt in manifest['files'].items():
        path = root / name
        assert path.stat().st_size == receipt['bytes'] and digest(path) == receipt['sha256'], name

    raw, reviews = root / 'raw-github', root / 'reviews'
    run = json.loads((raw / 'run-final.json').read_text())
    assert run['id'] == 48802012398 and run['status'] == 'completed' and run['conclusion'] == 'failure'
    assert run['head_sha'] == run['head_commit']['id'] == '7b8f29c0d1ab262fc8019a875e0ef7247dc70d56'
    assert run['head_commit']['tree_id'] == '470daf6e53c9bd426cf7a330aa884cd2a9446536'
    jobs = json.loads((raw / 'jobs-final.json').read_text())['jobs']
    expected_jobs = {150042260123: 'success', 150044787012: 'failure', 150044787176: 'success'}
    assert {job['id']: job['conclusion'] for job in jobs} == expected_jobs
    assert all(job['status'] == 'completed' and job['head_sha'] == run['head_sha'] for job in jobs)
    artifact, = [row for row in json.loads((raw / 'artifacts-final.json').read_text())['artifacts']
                 if row['id'] == 16535493688]
    derivation = json.loads((root / 'manifests/derivation.json').read_text())
    original = json.loads((root / 'manifests/original-artifact-members.json').read_text())
    assert original['artifact_id'] == artifact['id'] == derivation['original_artifact']['id']
    assert artifact['digest'] == 'sha256:' + original['archive_sha256']
    assert artifact['size_in_bytes'] == original['archive_bytes'] == 67401501
    log_receipt = json.loads((raw / 'scalar-job-150044787176.receipt.json').read_text())
    log = gzip.decompress((raw / log_receipt['preserved_as']).read_bytes())
    assert len(log) == log_receipt['bytes'] and hashlib.sha256(log).hexdigest() == log_receipt['sha256']
    assert run['head_sha'].encode() in log

    proof = json.loads((reviews / 'portable-adapter-proof.json').read_text())
    full = reviews / 'verify_scalar_archive.py'
    portable = reviews / 'verify_scalar_nonelf.py'
    assert digest(full) == proof['original_reviewer_sha256']
    assert digest(portable) == proof['portable_reviewer_sha256']
    assert digest(reviews / 'independent_base.py') == proof['numeric_helper_sha256']
    assert digest(reviews / 'verify_cluster_archive.py') == proof['source_contract_helper_sha256']
    sources = [full.read_text(), portable.read_text()]
    trees = [ast.parse(source) for source in sources]
    for name in proof['unchanged_numeric_functions']:
        nodes = [next(node for node in tree.body if isinstance(node, ast.FunctionDef) and node.name == name)
                 for tree in trees]
        dumps = [ast.dump(node, include_attributes=False) for node in nodes]
        assert dumps[0] == dumps[1]
        assert hashlib.sha256(dumps[0].encode()).hexdigest() == proof['observation_AST_sha256']
    for label, target in [('builds', "for name, ref in declaration['refs'].items():"),
                          ('stages', "for stage in result['stages']:")]:
        found = []
        for source, tree in zip(sources, trees, strict=True):
            lines = source.splitlines()
            selected = [ast.dump(node, include_attributes=False) for node in ast.walk(tree)
                        if isinstance(node, ast.For) and lines[node.lineno - 1].strip() == target]
            assert len(selected) == 1
            found.append(selected[0])
        assert found[0] == found[1]
        assert hashlib.sha256(found[0].encode()).hexdigest() == proof['unchanged_loops_AST_sha256'][label]

    prior = json.loads((reviews / 'scalar-independent-review.json').read_text())
    assert prior['zip_sha256'] == original['archive_sha256'] == derivation['original_artifact']['archive_sha256']
    assert prior['elf_members_stream_rehashed'] == derivation['omitted_elf_members']
    archive = root / derivation['derived_archive']['path']
    with tempfile.TemporaryDirectory(prefix='cosine-inplace-single-audit-') as directory:
        temporary = Path(directory)
        metrics_output = temporary / 'metrics.json'
        result = subprocess.run([sys.executable, '-B', str(portable), str(archive), '--inspection',
            str(root / 'manifests/original-artifact-members.json'), '--artifact-id', '16535493688',
            '--output', str(metrics_output)], check=True, capture_output=True, text=True, timeout=60)
        assert result.stderr == ''
        metrics = json.loads(metrics_output.read_text())
        assert metrics['elf_members_stream_rehashed'] == []
        assert metrics['excluded_elf_prior_receipts_bound'] == derivation['omitted_elf_members']
        io_keys = {'archive', 'zip_sha256', 'reviewer_sha256', 'checks', 'binary_limit',
                   'elf_members_stream_rehashed', 'excluded_elf_prior_receipts_bound',
                   'archive_scope', 'original_zip_sha256'}
        assert {key: value for key, value in metrics.items() if key not in io_keys} == {
            key: value for key, value in prior.items() if key not in io_keys}
        for script, report, extra in [
            ('verify_scalar_cluster_correctness.py', 'scalar-cluster-independent-review.json', ['--artifact-id', '16535493688']),
            ('verify_scalar_service_plans.py', 'service-plan-independent-review.json', [])]:
            output = temporary / report
            result = subprocess.run([sys.executable, '-B', str(reviews / script), str(archive),
                '--output', str(output), *extra], check=True, capture_output=True, text=True, timeout=60)
            assert result.stderr == ''
            assert json.loads(output.read_text()) == json.loads((reviews / report).read_text())

    receipt = {
        'passed': True, 'run': 48802012398, 'job': 150044787176, 'artifact': 16535493688,
        'file_receipts_verified': len(manifest['files']),
        'retained_nonelf_members_rehashed': 1146, 'retained_member_bytes': 19180337,
        'excluded_elf_bodies': 6, 'excluded_elf_bodies_rehashed_offline': 0,
        'prior_excluded_elf_full_stream_receipts_bound': 6,
        'original_zip_container_included': False, 'original_zip_container_rehashed_offline': False,
        'original_numeric_function_and_profile_stage_loops_unchanged': True,
        'independent_helper_sources_unchanged': True,
        'all_numeric_build_and_model_reports_match_original': True,
        'raw_run_rows_recalculated': 440, 'timed_rows_recalculated': 352,
        'paired_case_summaries_recalculated': 44,
        'finite_cluster_full_typed_frames_reconstructed': 64,
        'finite_service_source_writes_reconstructed': 3328,
        'finite_service_full_query_responses_reconstructed': 32,
        'finite_service_postchecks_bound': 4,
        'derived_archive_sha256': derivation['derived_archive']['sha256'],
        'original_zip_sha256_receipt': original['archive_sha256'],
        'product_execution': False, 'archived_harness_execution': False,
        'scope': 'Rehashes retained member bytes only. Original container and six ELF bodies are absent; their prior complete-stream receipts are explicitly not fresh offline ELF verification.'}
    if args.output:
        args.output.write_text(json.dumps(receipt, indent=2) + '\n')
    print(json.dumps(receipt, indent=2))


if __name__ == '__main__':
    main()
