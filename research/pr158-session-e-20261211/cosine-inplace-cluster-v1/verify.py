#!/usr/bin/env python3
"""Verify preserved members and independently recalculate the closed A/A panel.

Python 3.11+, standard library only. No network, archived harness, Rust build,
product execution or excluded ELF body is used.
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
    index = json.loads((root / 'file-manifest.json').read_text())
    for name, receipt in index['files'].items():
        path = root / name
        assert path.stat().st_size == receipt['bytes'] and digest(path) == receipt['sha256'], name

    raw = root / 'raw-github'
    run = json.loads((raw / 'run-initial.json').read_text())
    assert run['id'] == 48802012398
    assert run['head_sha'] == run['head_commit']['id'] == '7b8f29c0d1ab262fc8019a875e0ef7247dc70d56'
    assert run['head_commit']['tree_id'] == '470daf6e53c9bd426cf7a330aa884cd2a9446536'
    job, = [job for job in json.loads((raw / 'jobs-after-cluster.json').read_text())['jobs']
            if job['id'] == 150044787012]
    assert job['head_sha'] == run['head_sha'] and job['status'] == 'completed' and job['conclusion'] == 'failure'
    artifact, = [row for row in json.loads((raw / 'artifacts-after-cluster.json').read_text())['artifacts']
                 if row['id'] == 16532276985]
    derivation = json.loads((root / 'manifests/derivation.json').read_text())
    original = derivation['original_artifact']
    assert artifact['digest'] == 'sha256:' + original['sha256']
    assert artifact['size_in_bytes'] == original['bytes']
    log_receipt = json.loads((raw / 'cluster-job-150044787012.receipt.json').read_text())
    log = gzip.decompress((raw / log_receipt['preserved_as']).read_bytes())
    assert len(log) == log_receipt['bytes'] and hashlib.sha256(log).hexdigest() == log_receipt['sha256']
    assert run['head_sha'].encode() in log

    proof = json.loads((root / 'reviews/portable-adapter-proof.json').read_text())
    original_source = (root / 'reviews/verify_cluster_archive.py').read_text()
    portable = root / 'reviews/verify_cluster_preserved.py'
    portable_source = portable.read_text()
    assert hashlib.sha256(original_source.encode()).hexdigest() == proof['original_auditor_sha256']
    assert digest(portable) == proof['portable_auditor_sha256']
    nodes = [{node.name: node for node in ast.parse(source).body if isinstance(node, ast.FunctionDef)}
             for source in (original_source, portable_source)]
    for name, expected_sha in proof['unchanged_function_AST_sha256'].items():
        dumps = [ast.dump(group[name], include_attributes=False) for group in nodes]
        assert dumps[0] == dumps[1]
        assert hashlib.sha256(dumps[0].encode()).hexdigest() == expected_sha

    canonical = json.loads((root / 'reviews/cluster-independent-review.json').read_text())
    with tempfile.TemporaryDirectory(prefix='cosine-inplace-cluster-audit-') as directory:
        output = Path(directory) / 'recomputed.json'
        completed = subprocess.run([sys.executable, str(portable),
            str(root / derivation['preserved_archive']['path']),
            '--inspection', str(root / 'manifests/cluster-original-artifact-members.json'),
            '--derivation', str(root / 'manifests/derivation.json'), '--output', str(output)],
            check=True, capture_output=True, text=True, timeout=60)
        assert completed.stderr == ''
        recomputed = json.loads(output.read_text())
    scope = recomputed.pop('evidence_scope')
    portable_sha = recomputed.pop('auditor_sha256')
    canonical_sha = canonical.pop('auditor_sha256')
    assert canonical_sha == proof['original_auditor_sha256']
    assert portable_sha == proof['portable_auditor_sha256']
    assert recomputed == canonical, 'Independent raw metric/oracle/source recomputation differs from original review'
    assert scope['preserved_nonelf_members_rehashed'] == 532
    assert scope['excluded_elf_bodies_rehashed_offline'] == 0
    assert scope['original_zip_container_rehashed_offline'] is False
    assert scope['excluded_elf_prior_receipts_bound'] == derivation['omitted_elf_members']
    assert scope['original_full_stream_auditor_sha256'] == canonical_sha

    receipt = {
        'passed': True, 'run': 48802012398, 'job': 150044787012, 'artifact': 16532276985,
        'mode': 'portable non-ELF member verification and independent numeric/oracle recomputation',
        'preserved_archive_sha256': derivation['preserved_archive']['sha256'],
        'original_artifact_sha256_receipt': original['sha256'],
        'retained_members_rehashed': 532, 'retained_member_bytes': 20616060,
        'excluded_ELF_bodies_rehashed_offline': 0, 'prior_ELF_receipts_bound': 4,
        'original_ZIP_container_rehashed_offline': False,
        'original_reviewer_sha256': canonical_sha, 'portable_reviewer_sha256': portable_sha,
        'canonical_numeric_source_and_oracle_review_matches': True,
        'timed_windows_recalculated': canonical['timed_windows'],
        'timed_operations_recalculated': canonical['timed_operations'],
        'actual_timed_seconds': canonical['actual_timed_seconds'],
        'fresh_clusters_verified': canonical['fresh_clusters_verified'],
        'traced_preflight_responses_verified': canonical['traced_preflight_responses_verified'],
        'AB_windows': canonical['AB_windows'], 'study_status': canonical['study_status'],
        'failure_message': canonical['failure']['message'],
        'product_execution': False, 'archived_harness_execution': False,
        'scope': 'Original ZIP and four ELF bodies are excluded. Their original full-stream receipts remain evidence, not new offline body verification.'}
    if args.output:
        args.output.write_text(json.dumps(receipt, indent=2) + '\n')
    print(json.dumps(receipt, indent=2))


if __name__ == '__main__':
    main()
