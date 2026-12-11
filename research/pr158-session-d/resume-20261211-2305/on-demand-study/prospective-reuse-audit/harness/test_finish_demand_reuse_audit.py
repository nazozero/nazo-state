import contextlib
import copy
import hashlib
import io
import json
from pathlib import Path
import tempfile
from types import SimpleNamespace
import unittest
from unittest import mock

import fetch_demand_reuse_artifact as f
import finish_demand_reuse_audit as g
from test_fetch_demand_reuse_artifact import frozen_case, metadata


def write_json(path, value):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(value, sort_keys=True, indent=2) + '\n')


def fixture(root, complete=True):
    download = root / 'download'; evidence = download / 'unpacked/demand-reuse-evidence'
    evidence.mkdir(parents=True)
    controls = root / 'controls'; controls.mkdir()
    for name in g.CONTROL_NAMES:
        (controls / (name + '-controls.stderr')).write_text('test_contract ... ok\n\nRan 1 test in 0.001s\n\nOK\n')
        (controls / (name + '-controls.stdout')).write_text('')
    case = frozen_case(); write_json(download / 'source-case.json', case)
    case_path = root / 'frozen-source-case.json'; case_path.write_bytes((download / 'source-case.json').read_bytes())
    run, artifact = metadata(case)
    write_json(download / 'source-run.json', run); write_json(download / 'source-artifact.json', artifact)
    protocol = {'synthetic': True, 'family_samples': [24, 6, 24]}
    protocol_path = evidence / 'common/demand_protocol.json'; write_json(protocol_path, protocol)
    manifest = {'schema': 'pr158.lua-demand-ci.v1', 'status': 'complete' if complete else 'inconclusive', 'demand_ab_started': complete}
    write_json(evidence / 'manifest.json', manifest)
    if complete: (evidence / 'demand-ab').mkdir()
    rows = [{'path': str(path.relative_to(download / 'unpacked')), **f.file_identity(path)}
            for path in sorted(evidence.rglob('*')) if path.is_file()]
    (download / 'archive-members.jsonl').write_text(''.join(json.dumps(row) + '\n' for row in rows))
    expanded = sum(item['bytes'] for item in rows)
    provenance = {'schema': 'pr158.independent-evidence-download.v1', 'status': 'verified',
        **{key: case[key] for key in f.IDENTITY_FIELDS}, 'no_retry': True, 'archive_download_attempts': 1,
        'source_case': {'path': 'source-case.json', **f.file_identity(download / 'source-case.json')},
        'member_index': {'path': 'archive-members.jsonl', **f.file_identity(download / 'archive-members.jsonl')},
        'archive_members': len(rows), 'archive_regular_members': len(rows), 'archive_directory_members': 0,
        'expanded_bytes': expanded, 'member_index_complete': True, 'archive_whole_sha256_verified': True,
        'all_regular_members_sha256': True, 'extraction_limits': dict(f.LIMITS),
        'unpacked_path': str(download / 'unpacked'), 'extraction_disk': {'total_bytes': f.MAX_EXPANDED * 3,
            'used_bytes': 0, 'free_bytes': expanded + f.FREE_MARGIN}}
    for name in ('source-run.json', 'source-artifact.json'):
        provenance[name + '_sha256'] = f.file_identity(download / name)['sha256']
    provenance_path = download / 'provenance.json'; write_json(provenance_path, provenance)
    raw = f.file_identity(protocol_path)['sha256']
    canonical = hashlib.sha256(json.dumps(protocol, sort_keys=True, separators=(',', ':')).encode()).hexdigest()
    common = {'status': 'verified', 'checks': 1, 'findings': [],
        'manifest_sha256': f.file_identity(evidence / 'manifest.json')['sha256'],
        'protocol_raw_sha256': raw, 'protocol_canonical_sha256': canonical,
        'study_head': f.SOURCE_HEAD, 'run_id': f.SOURCE_RUN,
        'observed_outcome': 'complete-AA-AB' if complete else 'AA-quality-inconclusive'}
    source = {**common, 'schema': g.READER_SCHEMAS['source'], 'download': {'provenance': f.file_identity(provenance_path)}}
    metrics = {**common, 'schema': g.READER_SCHEMAS['metrics'], 'download_provenance_sha256': f.file_identity(provenance_path)['sha256']}
    source_path = root / 'source/receipt.json'; metrics_path = root / 'metrics/receipt.json'
    write_json(source_path, source); write_json(metrics_path, metrics)
    return SimpleNamespace(source_case=case_path, provenance=provenance_path, evidence=evidence, controls=controls,
        source_receipt=source_path, metrics_receipt=metrics_path, output=root / 'joint.json',
        outcomes={key: 'success' for key in g.STEP_NAMES}), raw, canonical


class JointControls(unittest.TestCase):
    def execute(self, mutate=None, complete=True):
        with tempfile.TemporaryDirectory() as folder:
            args, raw, canonical = fixture(Path(folder), complete)
            if mutate: mutate(args)
            with mock.patch.object(g, 'RAW_PROTOCOL', raw), mock.patch.object(g, 'CANONICAL_PROTOCOL', canonical), contextlib.redirect_stdout(io.StringIO()):
                code = g.join(args)
            return code, json.loads(args.output.read_text())

    def test_actual_complete_reader_agreement_is_accepted(self):
        code, receipt = self.execute()
        self.assertEqual(code, 0); self.assertEqual(receipt['observed_outcome'], 'complete-AA-AB')
        self.assertEqual(receipt['findings'], []); self.assertTrue(receipt['no_automatic_adoption'])

    def test_full_aa_quality_inconclusive_is_valid_evidence(self):
        code, receipt = self.execute(complete=False)
        self.assertEqual(code, 0); self.assertEqual(receipt['observed_outcome'], 'AA-quality-inconclusive')

    def test_failed_cancelled_or_skipped_step_cannot_be_hidden_by_verified_receipt(self):
        for step in g.STEP_NAMES:
            for outcome in ('failure', 'skipped', 'cancelled', ''):
                with self.subTest(step=step, outcome=outcome):
                    code, receipt = self.execute(lambda args: args.outcomes.update({step: outcome}))
                    self.assertEqual(code, 1); self.assertEqual(set(receipt['receipts']), {'source', 'metrics'})

    def test_controls_must_have_executed_nonzero_tests(self):
        for content in ['', 'Ran 0 tests in 0.000s\n\nOK\n', 'Ran 4 tests in 0.001s\n\nFAILED (failures=1)\n']:
            with self.subTest(content=content):
                code, _ = self.execute(lambda args: (args.controls / 'source-controls.stderr').write_text(content))
                self.assertEqual(code, 1)

    def test_wrong_receipt_schema_or_partial_status_is_rejected(self):
        for key, value in [('schema', 'producer-summary'), ('status', 'partial'), ('status', 'failed'),
                           ('checks', 0), ('checks', True), ('findings', [{'error': 'real failure'}])]:
            with self.subTest(key=key, value=value):
                def mutate(args):
                    data = g.read_json(args.source_receipt); data[key] = value; write_json(args.source_receipt, data)
                self.assertEqual(self.execute(mutate)[0], 1)

    def test_missing_or_malformed_receipt_is_rejected_and_original_retained(self):
        self.assertEqual(self.execute(lambda args: args.metrics_receipt.unlink())[0], 1)
        self.assertEqual(self.execute(lambda args: args.metrics_receipt.write_text('{broken'))[0], 1)

    def test_receipts_must_bind_same_actual_input(self):
        for key, value in [('manifest_sha256', '0'*64), ('protocol_raw_sha256', '0'*64),
                ('protocol_canonical_sha256', '0'*64), ('study_head', '0'*40), ('run_id', 7)]:
            with self.subTest(key=key):
                def mutate(args):
                    data = g.read_json(args.metrics_receipt); data[key] = value; write_json(args.metrics_receipt, data)
                self.assertEqual(self.execute(mutate)[0], 1)

    def test_different_download_provenance_is_rejected(self):
        for name in ('source', 'metrics'):
            with self.subTest(name=name):
                def mutate(args):
                    path = args.source_receipt if name == 'source' else args.metrics_receipt
                    data = g.read_json(path)
                    if name == 'source': data['download']['provenance']['sha256'] = '0'*64
                    else: data['download_provenance_sha256'] = '0'*64
                    write_json(path, data)
                self.assertEqual(self.execute(mutate)[0], 1)

    def test_partial_download_flags_are_rejected_even_when_status_says_verified(self):
        for field in ('archive_whole_sha256_verified', 'all_regular_members_sha256', 'member_index_complete'):
            with self.subTest(field=field):
                def mutate(args):
                    data = g.read_json(args.provenance); data[field] = False; write_json(args.provenance, data)
                self.assertEqual(self.execute(mutate)[0], 1)

    def test_partial_index_or_changed_raw_api_metadata_is_rejected(self):
        self.assertEqual(self.execute(lambda args: (args.provenance.parent / 'archive-members.jsonl').write_text(''))[0], 1)
        self.assertEqual(self.execute(lambda args: (args.provenance.parent / 'source-run.json').write_text('{}'))[0], 1)

    def test_download_totals_and_capacity_must_be_complete(self):
        for field, value in [('archive_regular_members', 0), ('expanded_bytes', 0), ('archive_members', 1), ('archive_download_attempts', 2)]:
            with self.subTest(field=field):
                def mutate(args):
                    data = g.read_json(args.provenance); data[field] = value; write_json(args.provenance, data)
                self.assertEqual(self.execute(mutate)[0], 1)

    def test_frozen_case_original_bytes_are_bound(self):
        def mutate(args):
            args.source_case.write_text(json.dumps(g.read_json(args.source_case), separators=(',', ':')))
        self.assertEqual(self.execute(mutate)[0], 1)

    def test_different_extracted_root_is_rejected(self):
        def mutate(args): args.evidence = args.evidence.parent / 'other'
        self.assertEqual(self.execute(mutate)[0], 1)

    def test_reader_disagreement_or_partial_cannot_be_renamed_inconclusive(self):
        for outcome in ('AA-quality-inconclusive', 'partial-prefix-only', None):
            with self.subTest(outcome=outcome):
                def mutate(args):
                    data = g.read_json(args.metrics_receipt); data['observed_outcome'] = outcome; write_json(args.metrics_receipt, data)
                self.assertEqual(self.execute(mutate)[0], 1)

    def test_inconclusive_cannot_have_any_ab_directory(self):
        self.assertEqual(self.execute(lambda args: (args.evidence / 'demand-ab').mkdir(), complete=False)[0], 1)

    def test_existing_receipt_cannot_be_overwritten(self):
        with tempfile.TemporaryDirectory() as folder:
            args, _, _ = fixture(Path(folder)); args.output.write_text('prior original failure')
            with self.assertRaises(ValueError): g.join(args)
            self.assertEqual(args.output.read_text(), 'prior original failure')


if __name__ == '__main__':
    unittest.main()
