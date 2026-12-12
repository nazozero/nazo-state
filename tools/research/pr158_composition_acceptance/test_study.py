"""Only small metadata/file controls. No compiler, network, or product execution."""
import copy
import hashlib
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
from types import SimpleNamespace

import common
import legacy
import study


def write(path, value):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(value))
    return {'path': path.name, 'sha256': common.sha(path)}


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

    def test_review_cannot_skip_unknown_legacy_layout(self):
        review = common.read(common.HERE / 'review-template.json')
        with self.assertRaisesRegex(ValueError, 'root review'):
            common.review_gate(review)
        review.update(decision='PASS_FOR_MEASUREMENT', reviewed_by='fixture', reviewed_at='fixture',
                      controller_inputs_sha256=common.canonical(common.inputs()),
                      all_actual_sources_profiles_and_elf_bytes_reviewed=True, old_main_recovery_48_reviewed=True)
        review['source_correctness'].update(passed=True, run_id=1, evidence='synthetic')
        for pin in [review['candidate'], *review['legacy'].values()]:
            pin.update(actual_inputs_reviewed=True, run_id=1, artifact_id=1, archive_sha256='a' * 64)
        review['candidate']['receipt_sha256'] = 'b' * 64
        with self.assertRaisesRegex(ValueError, 'legacy layout is still unknown'):
            common.review_gate(review)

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
        changed = copy.deepcopy(original)
        changed['source']['head'] = '7b' * 20
        with self.assertRaisesRegex(ValueError, 'source manifest differs'):
            legacy.original_profile(changed, original['source_contract'])
        changed = copy.deepcopy(original)
        changed['actual_rustc_commands'][0]['argv'] += ['-C', 'opt-level=0']
        with self.assertRaisesRegex(RuntimeError, 'duplicate rustc codegen'):
            legacy.original_profile(changed, original['source_contract'])

    def test_reused_inputs_are_still_exact_and_no_extra_wire_builder_exists(self):
        self.assertEqual(common.verify_reused()['base_helper_commit'], 'd497d587b68a35388b5d02838c7069befcfa99c5')
        self.assertEqual(common.r2.KINDS, common.KINDS)
        self.assertNotIn('wire-driver', common.KINDS)
        self.assertNotIn('demand-driver', common.KINDS)


if __name__ == '__main__':
    unittest.main()
