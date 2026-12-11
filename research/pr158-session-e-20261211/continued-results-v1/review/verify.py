#!/usr/bin/env python3
"""Verify all preserved bytes and independently recompute all seven studies.

Uses Python standard library only. No archived product, harness, command,
compiler, service, or workload is executed. No extraction is needed.
"""
import argparse
import contextlib
import hashlib
import io
import json
from pathlib import Path
import runpy
import sys

sys.dont_write_bytecode = True
assert not sys.flags.optimize, 'Do not disable evidence assertions'
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('--output', required=True, type=Path)
args = parser.parse_args()
package = Path(__file__).resolve().parent.parent
out = args.output.resolve()
assert not out.exists(), 'Use a new output directory; prior evidence is not overwritten'
out.mkdir(parents=True)
sys.path.insert(0, str(package / 'review'))
import archive_adapter

store = archive_adapter.EvidenceStore(package / 'manifest.json')
# One fully checked, read-only in-memory store is shared by the seven views.
# This avoids decompressing the CAS seven times or extracting source copies.
archive_adapter.open_artifact = lambda manifest, artifact_id: store.archive(artifact_id)
expected_rows = json.loads((package / 'review' / 'expected-summary.json').read_text())
expected = {(r['artifact_id'],r['stage'],r['case']):r for r in expected_rows}
assert len(expected)==len(expected_rows)
summaries=[]
reports=[]
total_runs=total_cases=0
for artifact in store.manifest['artifacts']:
    artifact_id=artifact['artifact_id']
    report_path=out / (str(artifact_id)+'-verified.json')
    saved_argv=sys.argv
    sys.argv=[str(package/'review'/'verify_zip.py'),str(artifact_id),
              '--member-manifest',str(package/'manifest.json'),'--output',str(report_path)]
    captured=io.StringIO()
    try:
        with contextlib.redirect_stdout(captured):
            runpy.run_path(str(package/'review'/'verify_zip.py'),run_name='__main__')
    finally:
        sys.argv=saved_argv
    raw=json.loads(report_path.read_text())
    assert raw['zip_sha256'] is None
    assert raw['original_container_receipt']==artifact['original_zip']
    assert raw['total_runs']==artifact['expected_runs']
    assert raw['summary_cases_checked']==artifact['expected_summary_cases']
    for stage,panel in raw['panels'].items():
        for case,data in panel['cases'].items():
            computed=dict(artifact_id=artifact_id,stage=stage,case=case,pairs=panel['pairs_per_case'],
                          median_ratios=data['median_ratios'],aa_gates=data['aa_gates'],
                          positive_throughput_pairs=data['throughput_improved_pairs'],
                          negative_throughput_pairs=sum(p['ratios']['ops_per_second']<1 for p in data['pairs']),
                          median_absolute=data['median_absolute'],operations_range=data['operations_range'],
                          all_runs_at_least_10000_operations=data['every_sample_at_least_10000_operations'])
            prior=expected[(artifact_id,stage,case)]
            # Both revisions compute from the exact raw bytes; there is no
            # re-rounding, edited summary, ratio substitution or AA subtraction.
            assert all(prior[k]==v for k,v in computed.items()), (artifact_id,stage,case)
            summaries.append(computed)
    total_runs+=raw['total_runs']
    total_cases+=raw['summary_cases_checked']
    reports.append(dict(artifact_id=artifact_id,name=artifact['github_name'],
                        status=raw['original_status'],runs=raw['stage_runs'],
                        total_runs=raw['total_runs'],summary_cases=raw['summary_cases_checked'],
                        report=report_path.name,sha256=hashlib.sha256(report_path.read_bytes()).hexdigest()))
assert total_runs==1580==store.manifest['totals']['runs']
assert total_cases==92==len(summaries)==len(expected)==store.manifest['totals']['summary_cases']
(out/'compact-summary.json').write_text(json.dumps(summaries,indent=2)+'\n')
review_sources={p.name:hashlib.sha256(p.read_bytes()).hexdigest()
                for p in sorted((package/'review').glob('*.py'))}
receipt=dict(scope='All preserved original member bytes plus independent raw recomputation; no product execution.',
             original_zip_limit='Original ZIP container bytes are not stored or reconstructed. Original SHA/size/IDs record the initial direct download verification; all uncompressed member bytes are reverified here.',
             cas=store.manifest['cas'],totals=store.manifest['totals'],
             manifest_sha256=hashlib.sha256((package/'manifest.json').read_bytes()).hexdigest(),
             reviewer_sources=review_sources,all_original_members_verified=True,
             all_prior_summary_values_equal=True,errors=0,reports=reports)
(out/'receipt.json').write_text(json.dumps(receipt,indent=2)+'\n')
print(json.dumps(dict(cas_bytes=receipt['cas']['bytes'],members=receipt['totals']['members'],
                     unique_objects=receipt['totals']['unique_objects'],runs=total_runs,
                     summary_cases=total_cases,errors=0,receipt=str(out/'receipt.json')),indent=2))
