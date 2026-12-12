"""Only small metadata/file controls. No compiler, network, or product execution."""
import copy
import hashlib
import json
from pathlib import Path
import tempfile
import unittest
import zipfile
from unittest.mock import patch
from types import SimpleNamespace

import common
import consume
import legacy
import study


def write(path, value):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(value))
    return {'path': path.name, 'sha256': common.sha(path)}


def reviewed_reader():
    value = common.read(common.HERE / 'review-template.json')
    value.update(decision='PASS_FOR_MEASUREMENT', reviewed_by='fixture', reviewed_at='fixture',
                 controller_inputs_sha256=common.canonical(common.inputs()), current_reader_reviewed=True,
                 legacy_reader_reviewed=True, old_main_recovery_reader_reviewed=True)
    value['source_correctness'].update(passed=True, run_id=48983936068, evidence='fixture')
    value['candidate'].update(reader_reviewed=True, run_id=1, artifact_id=1, archive_sha256='a' * 64)
    for pin in value['legacy'].values():
        pin['reader_reviewed'] = True
    return value


class Controls(unittest.TestCase):
    def test_source_hold_precedes_build_and_lock_creation(self):
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw)
            argv = ['study.py', 'build', '--output', str(root / 'out'), '--work', str(root / 'work'),
                    '--lock-path', str(root / 'lock')]
            held = {**common.config(), 'source_build_enabled': False}
            with patch('sys.argv', argv), patch.object(study, 'config', return_value=held), \
                    patch.object(study, 'Build') as build:
                with self.assertRaisesRegex(ValueError, 'exact composition source CI'):
                    study.main()
                build.assert_not_called()
            self.assertEqual(list(root.iterdir()), [])

    def test_first_observation_requires_fixed_archives_and_reviewed_readers(self):
        review = common.read(common.HERE / 'review-template.json')
        with self.assertRaisesRegex(ValueError, 'root review'):
            common.review_gate(review)
        review = reviewed_reader()
        common.review_gate(review)
        self.assertIsNone(review['candidate']['receipt_sha256'])
        self.assertIsNone(review['legacy']['api']['manifest']['sha256'])
        for label, key, value in [('main', 'archive_sha256', 'b' * 64),
                                  ('api', 'reader_reviewed', False), ('api', 'qualification', 'unchecked')]:
            changed = copy.deepcopy(review)
            changed['legacy'][label][key] = value
            with self.assertRaises(ValueError):
                common.review_gate(changed)
        changed = copy.deepcopy(review)
        changed['legacy']['main']['manifest']['sha256'] = None
        with self.assertRaisesRegex(ValueError, 'previously observed main'):
            common.review_gate(changed)

    def test_original_matrix_keeps_all_five_panels_and_four_pairs(self):
        counts = []
        for _, comparison, segment, expected, _ in common.PANELS:
            cells = common.contracts.panel(comparison, segment)
            counts.append(len(cells))
            self.assertEqual(len(cells), expected)
            schedule = common.contracts.balanced_schedule(cells)
            self.assertEqual(len(schedule), expected * 16)
            for cell in cells:
                for phase in ('aa', 'ab'):
                    selected = [row for row in schedule if row['phase'] == phase and row['cell_id'] == cell['id']]
                    self.assertEqual(len(selected), 8)
                    self.assertEqual({row['block'] for row in selected}, {0, 1, 2, 3})
        self.assertEqual(counts, [22, 19, 19, 4, 6])

    def test_four_or_duplicated_aa_panels_never_release_ab(self):
        base = {'panel': 'main-memory'}
        for names in ([row[0] for row in common.PANELS[:-1]], ['main-memory'] * 5):
            with self.assertRaisesRegex(ValueError, 'five distinct AA'):
                study.aa_barrier_eligibility({**base, 'aa_barrier': [{'panel': name} for name in names]})

    def test_aa_barrier_requires_the_same_payload_environment_and_panel_inputs(self):
        with tempfile.TemporaryDirectory() as raw:
            shared = {key: {'fixture': key} for key in ('owner', 'lock', 'controller_inputs', 'topology')}
            shared.update(review_sha256='review', payload_snapshots=[], driver_environment={'PATH': '/fixture'})
            plan = dict(shared, panel='main-memory', manifests={'baseline': 'main', 'candidate': 'composition'}, aa_barrier=[])
            for panel, comparison, segment, _, _ in common.PANELS:
                directory = Path(raw) / panel
                aa = dict(shared, phase='aa', panel=panel, manifests=plan['manifests'])
                write(directory / 'plan.json', aa)
                write(directory / 'summary.json', [dict(cell=cell, valid=False)
                      for cell in common.contracts.panel(comparison, segment)])
                write(directory / 'owned-execution.json', dict(complete=True, outer_group_absent=True,
                      plan_sha256=common.sha(directory / 'plan.json')))
                plan['aa_barrier'].append(dict(panel=panel, summary=str(directory / 'summary.json'),
                    summary_sha256=common.sha(directory / 'summary.json'), owned=str(directory / 'owned-execution.json'),
                    owned_sha256=common.sha(directory / 'owned-execution.json')))
            self.assertEqual(study.aa_barrier_eligibility(plan), set())  # Original AA rejection is retained.
            for field, value in [('payload_snapshots', [{'different': True}]),
                                 ('driver_environment', {'PATH': '/other'}), ('manifests', {'other': True})]:
                with self.assertRaises(ValueError):
                    study.aa_barrier_eligibility({**plan, field: value})

    def test_transport_identity_rejects_another_artifact_or_digest(self):
        with tempfile.TemporaryDirectory() as raw:
            path = Path(raw) / 'api.json'
            pin = {'artifact_id': 7, 'run_id': 11, 'archive_sha256': 'a' * 64}
            value = {'id': 7, 'workflow_run': {'id': 11}, 'expired': False, 'digest': 'sha256:' + 'a' * 64}
            write(path, value)
            common.artifact_metadata(path, pin)
            for key, bad in [('id', 8), ('digest', 'sha256:' + 'b' * 64), ('expired', True)]:
                changed = {**value, key: bad}
                write(path, changed)
                with self.assertRaises(ValueError):
                    common.artifact_metadata(path, pin)

    def test_current_host_shards_are_equal_without_editing_historical_values(self):
        manifests = {role: {'native_shards': 256, 'binaries': {kind: {'path': role}}}
                     for role, kind in [('main', 'native-driver'), ('api', 'commands-driver'),
                                        ('candidate', 'native-driver')]}
        before = copy.deepcopy(manifests)
        calls = []
        def command(label, argv, **options):
            calls.append(options)
            return SimpleNamespace(read_text=lambda: '16\n')
        owner = SimpleNamespace(command=command, env={'PATH': '/fixture'})
        result = study.qualify_host(owner, manifests, {'server_cpus': [2, 3]})
        self.assertEqual(result['current'], dict.fromkeys(manifests, 16))
        self.assertEqual(result['historical'], dict.fromkeys(manifests, 256))
        self.assertEqual(manifests, before)
        self.assertEqual(calls, [{'cpus': [2, 3], 'timeout': 30}] * 3)
        owner.command = lambda label, argv, **options: SimpleNamespace(
            read_text=lambda: '32' if label.endswith('candidate') else '16')
        with self.assertRaisesRegex(ValueError, 'different native shards'):
            study.qualify_host(owner, manifests, {'server_cpus': [2, 3]})

    def test_binary_mapping_never_edits_original_receipt_or_copies_bytes(self):
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw)
            binary = root / 'builds/baseline/bin/server'
            binary.parent.mkdir(parents=True)
            body = bytearray(64)
            body[:6] = b'\x7fELF\x02\x01'
            body[18:20] = (62).to_bytes(2, 'little')
            binary.write_bytes(body)
            original = {'path': '/original/producer/builds/baseline/bin/server',
                        'retained_path': 'builds/baseline/bin/server', 'bytes': len(body),
                        'sha256': common.sha(binary)}
            before = copy.deepcopy(original)
            inode = binary.stat().st_ino
            mapped, receipt = common.mapped_binary(root, original)
            self.assertEqual(original, before)
            self.assertEqual(binary.stat().st_ino, inode)
            self.assertEqual(mapped['path'], str(binary))
            self.assertEqual(receipt['original_path'], before['path'])
            with self.assertRaisesRegex(ValueError, 'escaped'):
                common.mapped_binary(root, {**original, 'retained_path': '../server'})
            binary.write_bytes(bytes(body) + b'changed')
            with self.assertRaisesRegex(ValueError, 'bytes differ'):
                common.mapped_binary(root, original)

    def test_actual_main_metadata_passes_without_old_paths_or_elf(self):
        path = Path('/workspace/scratch/c381dc448f24/global-legacy-identities/main/builds/baseline/manifest.json')
        if not path.is_file():
            self.skipTest('external immutable main manifest is not included in the helper')
        self.assertEqual(common.sha(path), '3058eb349e3ca2dec285b01c1ebadc114f50fe1ffea87d6e57ea5a1a8341436a')
        original = common.read(path)
        legacy.original_profile(original, original['source_contract'])
        legacy.ordinary_driver_contract(original, ('native-driver', 'wire-driver'))
        changed = copy.deepcopy(original)
        changed['source']['head'] = '7b' * 20
        with self.assertRaisesRegex(ValueError, 'source manifest differs'):
            legacy.original_profile(changed, original['source_contract'])
        changed = copy.deepcopy(original)
        changed['actual_rustc_commands'][0]['argv'] += ['-C', 'opt-level=0']
        with self.assertRaisesRegex(RuntimeError, 'duplicate rustc codegen'):
            legacy.original_profile(changed, original['source_contract'])
        changed = copy.deepcopy(original)
        changed['binaries']['native-driver']['actual_command'].append('--cfg=wire_only')
        with self.assertRaisesRegex(ValueError, 'flags/cfg/runtime inputs'):
            legacy.ordinary_driver_contract(changed, ('native-driver',))

    def test_first_producer_map_is_independent_of_the_consumer(self):
        producer = common.first_producer()
        self.assertEqual(producer['inputs_sha256'], common.FIRST_PRODUCER['inputs_sha256'])
        self.assertNotEqual(producer['inputs'], common.inputs())
        changed = copy.deepcopy(producer)
        changed['inputs'].pop(next(iter(changed['inputs'])))
        with patch.object(common, 'read', return_value=changed), self.assertRaisesRegex(ValueError, 'first producer identity'):
            common.first_producer()

    def test_full_compiler_contract_rejects_same_prefix_different_build(self):
        base = dict(profile=common.contracts.PROFILE, driver_source_sha256='a' * 64,
                    rustc='rustc 1.100.0\nLLVM version: 23.1.5\n', cargo='cargo 1.100.0\n', cargo_config=[],
                    compiler_elf={'sha256': 'b' * 64, 'bytes': 10}, native_shards=256)
        arms = {'main': copy.deepcopy(base), 'api': copy.deepcopy(base), 'candidate': copy.deepcopy(base)}
        arms['candidate']['native_shards'] = 16
        legacy.compatible_builds(arms)
        arms['candidate']['rustc'] += 'different build\n'
        with self.assertRaisesRegex(ValueError, 'rustc'):
            legacy.compatible_builds(arms)

    def test_metadata_failure_is_recorded_before_any_product(self):
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw)
            write(root / 'review.json', {})
            args = SimpleNamespace(output=root / 'out', work=root / 'work', review=root / 'review.json', owner_signals=None)
            with patch.object(study, 'qualify', side_effect=ValueError('bad artifact metadata')), \
                    patch.object(study, 'command_owner') as owner:
                with self.assertRaisesRegex(ValueError, 'bad artifact metadata'):
                    study.measure(args)
                owner.assert_not_called()
            state = common.read(root / 'out/status.json')
            self.assertEqual(state['status'], 'HOLD_INPUT_FAILURE')
            self.assertEqual(state['stage'], 'metadata-and-retained-inputs')

    def test_archive_digest_precedes_extraction_and_preserves_unknown_record_semantics(self):
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw)
            archive = root / 'archive.stdout'
            with zipfile.ZipFile(archive, 'w') as output:
                output.writestr('receipt.json', '{}')
            real = dict(sha256=common.sha(archive), bytes=archive.stat().st_size)
            pin = dict(artifact_id=7, run_id=11, archive_sha256='f' * 64)
            api = root / 'api.json'
            write(api, dict(id=7, workflow_run={'id': 11}, expired=False,
                            digest='sha256:' + pin['archive_sha256'], size_in_bytes=real['bytes']))
            calls = []
            owner = SimpleNamespace(work=root, command=lambda *a, **k: (calls.append(a), archive)[1])
            meta = dict(stdout=real, quiescent=True)
            with patch.object(consume, 'completed_command', return_value=meta):
                with self.assertRaisesRegex(ValueError, 'actual complete ZIP'):
                    consume.consume_one(owner, 'candidate', pin, root / 'bad', api, {}, None, None)
                self.assertFalse((root / 'bad/receipt.json').exists())
                self.assertTrue(archive.exists())
                pin['archive_sha256'] = real['sha256']
                write(api, dict(id=7, workflow_run={'id': 11}, expired=False,
                                digest='sha256:' + real['sha256'], size_in_bytes=real['bytes']))
                result = consume.consume_one(owner, 'candidate', pin, root / 'good', api, {}, None, None)
            self.assertEqual(len(calls), 2)  # Two independent synthetic attempts, no network.
            self.assertTrue(result['transport']['complete'])
            self.assertFalse(archive.exists())
            value, reference = legacy.observed_record(root / 'good', {'path': 'receipt.json', 'sha256': None})
            self.assertEqual(reference['observation'], 'first-use-observed')
            self.assertEqual(value, {})

    def test_archive_paths_are_bounded_and_old_candidate_is_not_selected(self):
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw)
            path = root / 'small.zip'
            with zipfile.ZipFile(path, 'w') as output:
                output.writestr('builds/baseline/bin/server', 'baseline')
                output.writestr('builds/candidate/bin/server', 'old candidate')
            target = root / 'payload'
            target.mkdir()
            with zipfile.ZipFile(path) as archive:
                consume.extract(archive, consume.inventory(archive), ['builds/baseline/bin/server'], target, 1024)
            self.assertFalse((target / 'builds/candidate').exists())
            with zipfile.ZipFile(path, 'w') as output:
                output.writestr('../escape', 'x')
            with zipfile.ZipFile(path) as archive, self.assertRaisesRegex(ValueError, 'escaped'):
                consume.inventory(archive)

    def test_first_reader_failure_keeps_zip_and_bounded_actual_headers(self):
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw)
            archive = root / 'archive.stdout'
            with zipfile.ZipFile(archive, 'w') as output:
                output.writestr('plan.json', json.dumps({'schema': 'unexpected-fixture', 'infra_head': 'actual-head'}))
                output.writestr('builds/baseline/manifest.json', json.dumps({'profile': 'actual-profile', 'source': {'head': 'actual-source'}}))
            actual = dict(sha256=common.sha(archive), bytes=archive.stat().st_size)
            pin = dict(artifact_id=7, run_id=11, archive_sha256=actual['sha256'])
            api = root / 'api.json'
            write(api, dict(id=7, workflow_run={'id': 11}, expired=False,
                            digest='sha256:' + actual['sha256'], size_in_bytes=actual['bytes']))
            review = {'legacy': {'api': {'manifest': {'path': 'builds/baseline/manifest.json', 'sha256': None},
                                         'plan': {'path': 'plan.json', 'sha256': None}}}}
            owner = SimpleNamespace(work=root, command=lambda *a, **k: archive)
            observed = []
            with patch.object(consume, 'completed_command', return_value=dict(stdout=actual, quiescent=True)), \
                    patch.object(consume, 'legacy_records', side_effect=ValueError('fixture source mismatch')):
                with self.assertRaisesRegex(ValueError, 'fixture source mismatch'):
                    consume.consume_one(owner, 'api', pin, root / 'payload', api, review, None, None,
                                        checkpoint=lambda value: observed.append(copy.deepcopy(value)))
            self.assertTrue(archive.exists())
            self.assertEqual(observed[-1]['transport']['archive_sha256'], actual['sha256'])
            self.assertEqual(observed[-1]['observed_headers']['plan']['infra_head'], 'actual-head')
            self.assertEqual(observed[-1]['observed_headers']['manifest']['profile'], 'actual-profile')
            self.assertEqual(observed[-1]['observed_records']['plan']['sha256'], common.sha(root / 'payload/plan.json'))
            self.assertFalse(observed[-1]['transport']['complete'])

    def test_reused_inputs_are_still_exact_and_no_extra_wire_builder_exists(self):
        self.assertEqual(common.verify_reused()['base_helper_commit'], 'd497d587b68a35388b5d02838c7069befcfa99c5')
        self.assertEqual(common.r2.KINDS, common.KINDS)
        self.assertNotIn('wire-driver', common.KINDS)
        self.assertNotIn('demand-driver', common.KINDS)


if __name__ == '__main__':
    unittest.main()
