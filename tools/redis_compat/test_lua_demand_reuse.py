#!/usr/bin/env python3
"""Control exact-input reuse and one-way stage admission without running Rust."""
import copy
import hashlib
import io
from pathlib import Path
import stat
import tempfile
import unittest
from unittest.mock import patch
import zipfile

import lua_demand_analyze as analysis
import lua_demand_fetch_origin as fetch
import lua_demand_reuse_ci as reuse


def stamp(raw):
    return {'bytes': len(raw), 'sha256': hashlib.sha256(raw).hexdigest()}


class ReuseControls(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.root = Path(self.temporary.name)
        self.p = analysis.load_protocol(Path(__file__).with_name('demand_protocol.json'))

    def tearDown(self):
        self.temporary.cleanup()

    def gate_fixture(self):
        origin = self.root / 'origin'; origin.mkdir()
        compiled = {}
        for role in reuse.BODY_ROLES:
            executables, runtime = {}, {}
            for kind in reuse.BODY_KINDS:
                executables[kind] = {'member': reuse.PREFIX + role + '/' + kind,
                    **stamp(b'\x7fELF' + (role + kind).encode()), 'kind': 'elf',
                    'magic_checked': True, 'body_rehashed': True}
            for name in ('nazo-state', 'nazo-state-server', 'nazo-lua-libraries', 'omnilua', 'lua-stdlib'):
                runtime[name] = {'member': reuse.PREFIX + role + '/runtime-libraries/' + name + '.rlib',
                    **stamp(b'!<arch>\n' + (role + name).encode()), 'kind': 'rlib',
                    'magic_checked': True, 'body_rehashed': True}
            compiled[role] = {'commit': self.p[role + '_commit'], 'tree': self.p[role + '_tree'],
                'executables': executables, 'runtime_bodies': runtime,
                'public_exacts': [{'target': name, 'passed': 1, 'failed': 0} for name in ('tcp', 'lua_runtime')]}
        reuse.write(origin / 'compiled-identities.json', compiled)
        tools = {name: stamp(name.encode()) for name in reuse.AUDIT_FILES}
        receipt = {'schema': 'pr158.independent-demand-compiled-input-gate.v1',
            'status': 'verified-compiled-inputs', 'findings': [],
            'source_run': fetch.ORIGIN['run_id'], 'source_head': fetch.ORIGIN['head_sha'],
            'source_artifact_id': fetch.ORIGIN['artifact_id'], 'source_conclusion': 'failure',
            'accepted_measurement_cells': 0, 'candidate_AB_executed': False,
            'product_executed_by_gate': False, 'actual_ELF_bodies_verified': 4,
            'actual_runtime_rlib_bodies_verified': 10, 'actual_public_exacts_verified': 4,
            'archive': {'bytes': fetch.ORIGIN['archive_bytes'], 'sha256': fetch.ORIGIN['archive_sha256'],
                'independently_rehashed_by_this_gate': True},
            'original_manifest': {key: analysis.REUSE_ORIGIN['manifest'][key] for key in ('bytes', 'sha256')},
            'protocol': {'sha256': analysis.REUSE_ORIGIN['protocol_raw_sha256'],
                'canonical_sha256': analysis.PROTOCOL_SHA256}, 'tool_sources': tools,
            'compiled_identities': reuse.identity(origin / 'compiled-identities.json')}
        reuse.write(origin / 'receipt.json', receipt)
        return origin, receipt, compiled, tools

    def archive_fixture(self, compiled, extra=None, corrupt=False):
        path = self.root / 'synthetic.zip'
        with zipfile.ZipFile(path, 'w') as archive:
            archive.writestr(reuse.PREFIX + 'manifest.json', b'{"status":"partial"}\n')
            archive.writestr(reuse.PREFIX + 'demand-aa/partial.json', b'{"accepted":0}\n')
            for role, value in compiled.items():
                for kind, item in value['executables'].items():
                    raw = b'\x7fELF' + (role + kind).encode()
                    archive.writestr(item['member'], raw if not corrupt else raw[:-1] + b'x')
                for name, item in value['runtime_bodies'].items():
                    archive.writestr(item['member'], b'!<arch>\n' + (role + name).encode())
            if extra:
                for name, raw in extra:
                    archive.writestr(name, raw)
        return path

    def old_builds(self, compiled):
        return {'builds': {role: {'role': role, 'commit': value['commit'], 'tree': value['tree'],
            'common_driver_sources': {'original.rs': 'f' * 64},
            'runtime_libraries': {'original-path': {'path': '/old/runtime', 'retained_path': '/old/target'}},
            'executables': {kind: {'path': '/old/' + role + '/' + kind,
                **{key: item[key] for key in ('bytes', 'sha256')}}
                for kind, item in value['executables'].items()}}
                for role, value in compiled.items()}}

    def test_frozen_failed_download_identity_is_accepted(self):
        case = fetch.ORIGIN
        run = {'id': case['run_id'], 'head_sha': case['head_sha'], 'head_branch': case['head_branch'],
            'status': 'completed', 'conclusion': 'failure', 'repository': {'full_name': fetch.REPOSITORY}}
        artifact = {'id': case['artifact_id'], 'name': case['artifact_name'], 'size_in_bytes': case['archive_bytes'],
            'expired': False, 'digest': 'sha256:' + case['archive_sha256'],
            'workflow_run': {'id': case['run_id'], 'head_sha': case['head_sha']}}
        fetch.validate_metadata(case, run, artifact)
        for target, key, value in [(run, 'conclusion', 'success'), (run, 'status', 'in_progress'),
                                  (run, 'head_sha', '0' * 40), (artifact, 'expired', True),
                                  (artifact, 'digest', 'sha256:' + '0' * 64)]:
            prior = target[key]; target[key] = value
            with self.subTest(field=key), self.assertRaises(ValueError):
                fetch.validate_metadata(case, run, artifact)
            target[key] = prior

    def test_download_byte_identity_rejects_wrong_length_or_hash(self):
        path = self.root / 'archive'; path.write_bytes(b'raw evidence')
        case = {'archive_bytes': path.stat().st_size, 'archive_sha256': reuse.sha(path)}
        self.assertEqual(fetch.archive_identity(path, case), case)
        for key, value in [('archive_bytes', 1), ('archive_sha256', '0' * 64)]:
            wrong = {**case, key: value}
            with self.subTest(field=key), self.assertRaises(ValueError):
                fetch.archive_identity(path, wrong)

    def test_exact_compiled_gate_accepts_no_new_execution_claim(self):
        origin, receipt, compiled, tools = self.gate_fixture()
        with patch.object(analysis, 'REUSE_GATE_SOURCES', tools):
            self.assertEqual(reuse.verify_gate(origin, self.p), (receipt, compiled))

    def test_compiled_gate_rejects_boundary_mutations(self):
        origin, receipt, _, tools = self.gate_fixture()
        mutations = {'status': 'complete', 'source_conclusion': 'success', 'accepted_measurement_cells': 1,
            'accepted_measurement_cells_bool': True, 'candidate_AB_executed': True,
            'product_executed_by_gate': True, 'actual_ELF_bodies_verified': 3,
            'actual_runtime_rlib_bodies_verified': 9, 'actual_public_exacts_verified': 3,
            'source_head': '0' * 40, 'findings': ['bad']}
        with patch.object(analysis, 'REUSE_GATE_SOURCES', tools):
            for name, value in mutations.items():
                changed = copy.deepcopy(receipt)
                changed['accepted_measurement_cells' if name.endswith('_bool') else name] = value
                reuse.write(origin / 'receipt.json', changed)
                with self.subTest(field=name), self.assertRaises(ValueError):
                    reuse.verify_gate(origin, self.p)

    def test_compiled_gate_rejects_wrong_archive_or_tool_proof(self):
        origin, receipt, _, tools = self.gate_fixture()
        for section, key, value in [('archive', 'independently_rehashed_by_this_gate', False),
            ('archive', 'sha256', '0' * 64), ('protocol', 'canonical_sha256', '0' * 64),
            ('original_manifest', 'bytes', 1), ('tool_sources', 'demand_source.py', stamp(b'other'))]:
            changed = copy.deepcopy(receipt); changed[section][key] = value
            reuse.write(origin / 'receipt.json', changed)
            with self.subTest(field=(section, key)), patch.object(analysis, 'REUSE_GATE_SOURCES', tools), self.assertRaises(ValueError):
                reuse.verify_gate(origin, self.p)

    def test_sidecar_hash_cannot_be_bypassed_by_valid_receipt(self):
        origin, _, compiled, tools = self.gate_fixture()
        compiled['parent']['commit'] = '0' * 40
        reuse.write(origin / 'compiled-identities.json', compiled)
        with patch.object(analysis, 'REUSE_GATE_SOURCES', tools), self.assertRaises(ValueError):
            reuse.verify_gate(origin, self.p)

    def test_sidecar_rejects_missing_body_validation(self):
        origin, receipt, compiled, tools = self.gate_fixture()
        for group, key in [('executables', 'driver'), ('runtime_bodies', 'omnilua')]:
            changed = copy.deepcopy(compiled)
            changed['candidate'][group][key]['body_rehashed'] = False
            reuse.write(origin / 'compiled-identities.json', changed)
            receipt['compiled_identities'] = reuse.identity(origin / 'compiled-identities.json')
            reuse.write(origin / 'receipt.json', receipt)
            with self.subTest(group=group), patch.object(analysis, 'REUSE_GATE_SOURCES', tools), self.assertRaises(ValueError):
                reuse.verify_gate(origin, self.p)

    def test_gate_source_freeze_is_mandatory(self):
        with patch.object(analysis, 'REUSE_GATE_SOURCES', None), self.assertRaises(ValueError):
            reuse.gate_sources(self.root)

    def test_gate_source_bytes_are_bound(self):
        folder = self.root / 'tools/redis_compat/independent_evidence_audit'; folder.mkdir(parents=True)
        expected = {}
        for name in reuse.AUDIT_FILES:
            (folder / name).write_bytes(name.encode()); expected[name] = reuse.identity(folder / name)
        with patch.object(analysis, 'REUSE_GATE_SOURCES', expected):
            self.assertEqual(set(reuse.gate_sources(self.root)), set(reuse.AUDIT_FILES))
            (folder / reuse.AUDIT_FILES[0]).write_text('changed')
            with self.assertRaises(ValueError):
                reuse.gate_sources(self.root)

    def test_raw_origin_excludes_all_fourteen_compiled_bodies(self):
        origin, _, compiled, _ = self.gate_fixture()
        copied = reuse.retain_origin(self.archive_fixture(compiled), origin, compiled)
        self.assertEqual(copied['small_files'], 2)
        self.assertEqual(copied['compiled_bodies_duplicated_in_origin'], 0)
        self.assertEqual((origin / 'manifest.json').read_bytes(), b'{"status":"partial"}\n')
        self.assertFalse((origin / 'parent').exists())
        self.assertFalse((origin / 'candidate').exists())

    def test_origin_cannot_overwrite_gate_output(self):
        origin, _, compiled, _ = self.gate_fixture()
        archive = self.archive_fixture(compiled, [(reuse.PREFIX + 'receipt.json', b'forged')])
        prior = (origin / 'receipt.json').read_bytes()
        with self.assertRaises(ValueError):
            reuse.retain_origin(archive, origin, compiled)
        self.assertEqual((origin / 'receipt.json').read_bytes(), prior)

    def test_original_job_preflight_is_retained_outside_original_performance_root(self):
        origin, _, compiled, _ = self.gate_fixture()
        raw = b'original preflight receipt\n'
        archive = self.archive_fixture(compiled, [('demand-preflight/source-manifest.log', raw)])
        copied = reuse.retain_origin(archive, origin, compiled)
        self.assertEqual(copied['small_files'], 3)
        self.assertEqual((origin / 'archive-extras/demand-preflight/source-manifest.log').read_bytes(), raw)

    def test_origin_rejects_traversal(self):
        origin, _, compiled, _ = self.gate_fixture()
        archive = self.archive_fixture(compiled, [(reuse.PREFIX + '../escape', b'no')])
        with self.assertRaises(ValueError):
            reuse.retain_origin(archive, origin, compiled)
        self.assertFalse((self.root / 'escape').exists())
        for name in ('/tmp/escape', '../escape', 'a/../b', 'a\\b', 'a//b', ''):
            with self.subTest(path=name), self.assertRaises((ValueError, TypeError)):
                reuse.safe_name(name)

    def test_origin_small_file_bound_is_enforced(self):
        origin, _, compiled, _ = self.gate_fixture()
        archive = self.archive_fixture(compiled)
        with patch.object(reuse, 'MAX_SMALL_FILE', 3), self.assertRaises(ValueError):
            reuse.retain_origin(archive, origin, compiled)

    def test_relocated_elf_changes_only_paths_and_keeps_origin_bytes(self):
        _, _, compiled, _ = self.gate_fixture()
        original = self.old_builds(compiled); before = copy.deepcopy(original)
        archive = self.archive_fixture(compiled); output = self.root / 'new'; output.mkdir()
        builds, mapping = reuse.relocate_executables(archive, output, original, compiled)
        self.assertEqual(original, before)
        for role in reuse.BODY_ROLES:
            normalized = copy.deepcopy(builds[role])
            for kind in reuse.BODY_KINDS:
                path = Path(builds[role]['executables'][kind]['path'])
                self.assertEqual(reuse.identity(path), {key: compiled[role]['executables'][kind][key]
                    for key in ('bytes', 'sha256')})
                self.assertEqual(stat.S_IMODE(path.stat().st_mode), 0o555)
                self.assertEqual(mapping[role][kind]['origin_path'], before['builds'][role]['executables'][kind]['path'])
                normalized['executables'][kind]['path'] = before['builds'][role]['executables'][kind]['path']
            self.assertEqual(normalized, before['builds'][role])

    def test_wrong_executable_body_rejected_before_chmod(self):
        _, _, compiled, _ = self.gate_fixture()
        archive = self.archive_fixture(compiled, corrupt=True); output = self.root / 'new'; output.mkdir()
        with self.assertRaises(ValueError):
            reuse.relocate_executables(archive, output, self.old_builds(compiled), compiled)
        partial = output / 'parent/driver'
        self.assertFalse(partial.stat().st_mode & stat.S_IXUSR)

    def test_recorded_elf_hash_cannot_replace_original_build_hash(self):
        _, _, compiled, _ = self.gate_fixture()
        original = self.old_builds(compiled); original['builds']['parent']['executables']['driver']['sha256'] = '0' * 64
        archive = self.archive_fixture(compiled); output = self.root / 'new'; output.mkdir()
        with self.assertRaises(ValueError):
            reuse.relocate_executables(archive, output, original, compiled)

    def test_copy_stream_rejects_non_elf_and_oversize(self):
        for index, (raw, expected) in enumerate([(b'notELF', stamp(b'notELF')), (b'1234', stamp(b'123'))]):
            with self.subTest(index=index), self.assertRaises(ValueError):
                reuse.copy_stream(io.BytesIO(raw), self.root / str(index), expected, executable=True)

    def test_seven_rust_inputs_come_from_original_native_git_object(self):
        common = self.root / 'common'; common.mkdir()
        sources = {'lua_path_bench.rs': b'root'}
        sources.update({'lua_path_bench/' + str(index) + '.rs': str(index).encode() for index in range(6)})
        hashes = {name: hashlib.sha256(raw).hexdigest() for name, raw in sources.items()}
        original = {'builds': {role: {'common_driver_sources': hashes} for role in reuse.BODY_ROLES}}
        calls = []
        def show(command, **kwargs):
            calls.append(command)
            prefix = fetch.ORIGIN['head_sha'] + ':crates/nazo-state-server/examples/'
            self.assertTrue(command[-1].startswith(prefix))
            kwargs['stdout'].write(sources[command[-1][len(prefix):]])
        with patch.object(reuse.subprocess, 'run', side_effect=show):
            reuse.retain_rust_inputs(self.root, common, original)
        self.assertEqual(len(calls), 7)
        self.assertEqual({name: (common / name).read_bytes() for name in sources}, sources)

    def stage_fixture(self, *, smoke=None, aa_allowed=True, failure=None):
        out, common, work = [self.root / name for name in ('out', 'common', 'work')]
        out.mkdir(); common.mkdir(); work.mkdir()
        manifest = {'server_cpus': '0,2', 'driver_cpus': '1,3', 'global_deadline_ns': 123456789,
            'commands': [], 'demand_ab_started': False}
        executed, checks = [], []
        def run(name, command, cwd, **kwargs):
            executed.append((name, list(map(str, command))))
            if name == failure:
                raise ValueError('synthetic explicit stage failure')
            if name.endswith('-analysis'):
                output = Path(command[command.index('--output') + 1])
                if name == 'demand-smoke-analysis':
                    result = smoke if smoke is not None else {'valid': True, 'comparison': 'SMOKE',
                        'scope': reuse.SMOKE_SCOPE, 'cells': 108, 'no_adoption': True}
                else:
                    result = {'valid': True, 'aa_gate': {'ab_allowed': aa_allowed}}
                reuse.write(output, result)
        def drive():
            return reuse.run_stages(run, self.p, common, out, work, manifest, lambda: None, lambda: checks.append(True))
        return drive, executed, manifest, checks

    def test_full_transition_is_smoke_then_fresh_aa_then_ab(self):
        drive, calls, state, checks = self.stage_fixture()
        panels = drive()
        self.assertEqual([name for name, _ in calls], ['demand-smoke-panel', 'demand-smoke-analysis',
            'demand-aa-panel', 'demand-aa-analysis', 'demand-ab-panel', 'demand-ab-analysis'])
        self.assertEqual([path.name for path in panels], ['demand-aa', 'demand-ab'])
        self.assertEqual(len(checks), 3)
        self.assertTrue(state['demand_ab_started'])
        for name, command in calls:
            if name.endswith('-panel'):
                self.assertEqual(command[command.index('--global-deadline-ns') + 1], str(state['global_deadline_ns']))
        final = calls[-1][1]
        self.assertEqual([Path(final[i + 1]).name for i, value in enumerate(final) if value == '--input'],
            ['demand-aa', 'demand-ab'])

    def test_smoke_panel_failure_prevents_aa_and_has_no_retry(self):
        drive, calls, state, _ = self.stage_fixture(failure='demand-smoke-panel')
        with self.assertRaises(ValueError):
            drive()
        self.assertEqual([name for name, _ in calls], ['demand-smoke-panel'])
        self.assertFalse(state['demand_ab_started'])

    def test_smoke_analysis_failure_prevents_aa(self):
        drive, calls, state, _ = self.stage_fixture(failure='demand-smoke-analysis')
        with self.assertRaises(ValueError):
            drive()
        self.assertEqual(len(calls), 2)
        self.assertNotIn('smoke_gate', state)

    def test_truncated_or_relabelled_smoke_cannot_admit_aa(self):
        valid = {'valid': True, 'comparison': 'SMOKE', 'scope': reuse.SMOKE_SCOPE, 'cells': 108, 'no_adoption': True}
        for key, value in [('cells', 107), ('cells', True), ('comparison', 'AA'), ('scope', 'performance'),
                           ('no_adoption', False), ('valid', False)]:
            with self.subTest(field=key):
                subroot = self.root / (key + str(value)); subroot.mkdir()
                prior = self.root; self.root = subroot
                try:
                    drive, calls, state, _ = self.stage_fixture(smoke={**valid, key: value})
                    with self.assertRaises(ValueError):
                        drive()
                    self.assertEqual(len(calls), 2)
                    self.assertFalse(state['demand_ab_started'])
                finally:
                    self.root = prior

    def test_failed_aa_gate_is_inconclusive_without_ab(self):
        drive, calls, state, _ = self.stage_fixture(aa_allowed=False)
        self.assertEqual([path.name for path in drive()], ['demand-aa'])
        self.assertEqual(len(calls), 4)
        self.assertFalse(state['demand_ab_started'])

    def test_aa_process_failure_does_not_continue_to_ab(self):
        drive, calls, state, _ = self.stage_fixture(failure='demand-aa-panel')
        with self.assertRaises(ValueError):
            drive()
        self.assertEqual([name for name, _ in calls][-1], 'demand-aa-panel')
        self.assertFalse(state['demand_ab_started'])

    def test_smoke_and_measurement_plans_cannot_be_interchanged(self):
        smoke = analysis.smoke_plan(self.p)
        self.assertEqual(len(smoke), 108)
        self.assertEqual({row['comparison'] for row in smoke}, {'SMOKE'})
        self.assertEqual({row['role'] for row in smoke}, {'parent', 'peer'})
        for comparison in ('AA', 'AB'):
            plan = analysis.plan(self.p, comparison)
            self.assertEqual(len(plan), 1728)
            self.assertNotEqual(smoke, plan)
            self.assertEqual({row['comparison'] for row in plan}, {comparison})
        with self.assertRaises(ValueError):
            analysis.plan(self.p, 'SMOKE')
        self.assertEqual(self.p['settings']['seconds'], 5)
        self.assertEqual(self.p['settings']['min_commands'], 10000)
        self.assertEqual(self.p['families']['activation']['commands_per_window'], 10000)


if __name__ == '__main__':
    unittest.main(verbosity=2)
