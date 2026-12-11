"""Independent controls for reused-origin clocks and contract-only admission.

Synthetic source anchors are patched only inside tests. No Rust, product or
large artifact is executed/read. The real launch has no anchor override option.
"""
from collections import Counter
import copy
import hashlib
import json
from pathlib import Path
import shutil
import tempfile
import unittest
from unittest.mock import patch

import lua_demand_analyze as audit
import test_lua_demand_study as fixtures

P = fixtures.P


def write(path, value):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(value, sort_keys=True))


def ref(root, path):
    return {'path': str(path.relative_to(root)), 'bytes': path.stat().st_size,
            'sha256': hashlib.sha256(path.read_bytes()).hexdigest()}


class ReuseEnvelopeControls(unittest.TestCase):
    def setUp(self):
        old = fixtures.EnvelopeControls(); old.setUp(); self.addCleanup(old.doCleanups)
        old.manifest.update(schema='pr158.lua-demand-ci.v1', status='partial', demand_ab_started=False)
        offset = 10**15
        old.manifest['started_ns'] += offset; old.manifest['global_deadline_ns'] += offset
        old.meta.update(schema=P['panel_schema'], protocol=old.p)
        old.meta['started_ns'] += offset; old.meta['global_deadline_ns'] += offset
        for item in old.manifest['commands']:
            item['started_ns'] += offset; item['finished_ns'] += offset
        old.check(); write(old.folder / 'metadata.json', old.meta)
        temp = tempfile.TemporaryDirectory(); self.addCleanup(temp.cleanup); self.root = Path(temp.name)
        shutil.copytree(old.root, self.root / 'origin')
        shutil.copytree(old.root / 'common', self.root / 'common')
        for name in ('private-correctness-receipt.json', 'private-independent-audit.json', 'cpu-topology.json'):
            shutil.copyfile(old.root / name, self.root / name)
        self.p, self.old = copy.deepcopy(old.p), copy.deepcopy(old.manifest)
        self.manifest = copy.deepcopy(self.old)
        self.manifest.update(schema='pr158.lua-demand-reuse-ci.v1', status='running', commands=[],
                             started_ns=1, global_deadline_ns=1 + 16200 * audit.NS)
        self.sources = {}
        for name in ('demand_compiled_gate.py', 'demand_source.py'):
            path = self.root / 'common' / name; path.write_text('# synthetic auditor: ' + name + '\n')
            self.sources[name] = {key: ref(self.root, path)[key] for key in ('bytes', 'sha256')}
            self.manifest['common_files'][name] = self.sources[name]['sha256']
        self.anchor = copy.deepcopy(audit.REUSE_ORIGIN)
        self.anchor['manifest'] = ref(self.root, self.root / 'origin/manifest.json')
        self.anchor['metadata'] = ref(self.root, self.root / 'origin/demand-aa/metadata.json')
        self.reuse = {'schema': 'pr158.lua-demand-artifact-reuse.v1', 'verified_ns': 150,
                      'origin': {key: copy.deepcopy(self.anchor[key]) for key in (
                          'study_commit', 'run_id', 'artifact_id', 'archive_sha256', 'manifest', 'metadata')},
                      'executables': {}}
        for role, identity in self.manifest['builds'].items():
            self.reuse['executables'][role] = {}
            for kind, item in identity['executables'].items():
                prior = item['path']; item['path'] = str(self.root / role / kind)
                self.reuse['executables'][role][kind] = {
                    'origin_path': prior, 'new_path': item['path'], 'bytes': item['bytes'], 'sha256': item['sha256']}
        self.compiled = {}
        for role, identity in self.old['builds'].items():
            value = {'commit': identity['commit'], 'tree': identity['tree'], 'executables': {},
                     'runtime_bodies': {}, 'public_exacts': []}
            for field, source, kind, directory in (
                    ('executables', identity['executables'], 'elf', ''),
                    ('runtime_bodies', identity['runtime_libraries'], 'rlib', 'runtime-libraries/')):
                for name, item in source.items():
                    value[field][name] = {'member': 'demand-performance-evidence/' + role + '/' + directory
                                          + name + ('.rlib' if kind == 'rlib' else ''),
                                         'bytes': item['bytes'], 'sha256': item['sha256'], 'kind': kind,
                                         'magic_checked': True, 'body_rehashed': True}
            for item in identity['public_oracles']['executed']:
                value['public_exacts'].append({'target': item['target'], 'exact': item['name'],
                    'passed': 1, 'failed': 0, 'stdout_sha256': item['stdout_sha256'],
                    'listing_sha256': '9' * 64, 'test_ELF_body_available': False})
            self.compiled[role] = value
        self.gate = {'schema': 'pr158.independent-demand-compiled-input-gate.v1', 'status': 'verified-compiled-inputs',
                     'findings': [], 'source_run': self.anchor['run_id'], 'source_head': self.anchor['study_commit'],
                     'source_artifact_id': self.anchor['artifact_id'], 'source_conclusion': 'failure',
                     'accepted_measurement_cells': 0, 'candidate_AB_executed': False,
                     'product_executed_by_gate': False, 'private_tests_reexecuted': False, 'public_tests_reexecuted': False,
                     'archive': {'bytes': self.anchor['archive_bytes'], 'sha256': self.anchor['archive_sha256'],
                                 'independently_rehashed_by_this_gate': True},
                     'original_manifest': {key: self.anchor['manifest'][key] for key in ('bytes', 'sha256')},
                     'protocol': {'bytes': self.anchor['protocol_bytes'], 'sha256': self.anchor['protocol_raw_sha256'],
                                  'canonical_sha256': audit.PROTOCOL_SHA256},
                     'tool_sources': copy.deepcopy(self.sources), 'actual_ELF_bodies_verified': 4,
                     'actual_runtime_rlib_bodies_verified': 10, 'actual_public_exacts_verified': 4}
        command = {'name': 'origin-compiled-gate', 'started_ns': 50, 'finished_ns': 100, 'exit_code': 0,
                   'command': ['python', str(self.root / 'common/demand_compiled_gate.py'),
                               '--archive', '/work/source.zip', '--repository', '/work/repo',
                               '--output', str(self.root / 'origin')]}
        for stream in ('stdout', 'stderr'):
            path = self.root / ('origin-compiled-gate.' + stream); path.write_text('synthetic command stream\n')
            command[stream] = {key: ref(self.root, path)[key] for key in ('bytes', 'sha256')}
        self.manifest['commands'] = [command]; self.manifest['artifact_reuse'] = self.reuse
        self.meta = {'schema': P['panel_schema'], 'protocol': self.p, 'comparison': 'SMOKE',
                     'scope': 'contract-only-no-adoption', 'started_ns': 200,
                     'global_deadline_ns': self.manifest['global_deadline_ns'],
                     'identities': {'parent': copy.deepcopy(self.manifest['builds']['parent']),
                                    'peer': copy.deepcopy(self.manifest['builds']['candidate'])}}
        self.folder = self.root / 'demand-smoke'; self.folder.mkdir()
        for name, value in (('REUSE_ORIGIN', self.anchor), ('REUSE_GATE_SOURCES', self.sources)):
            context = patch.object(audit, name, value); context.start(); self.addCleanup(context.stop)

    def check(self):
        path = self.root / 'origin/compiled-identities.json'; write(path, self.compiled)
        self.reuse['origin']['compiled_identities'] = ref(self.root, path)
        self.gate['compiled_identities'] = {key: self.reuse['origin']['compiled_identities'][key] for key in ('bytes', 'sha256')}
        path = self.root / 'origin/source-audit.json'; write(path, self.gate)
        self.reuse['origin']['source_audit'] = ref(self.root, path)
        write(self.root / 'manifest.json', self.manifest); write(self.folder / 'metadata.json', self.meta)
        return audit.execution_envelope(self.folder, self.meta, self.p)

    def changed_origin(self, value):
        path = self.root / 'origin/manifest.json'; write(path, value)
        self.anchor['manifest'] = ref(self.root, path)
        self.reuse['origin']['manifest'] = copy.deepcopy(self.anchor['manifest'])
        self.gate['original_manifest'] = {key: self.anchor['manifest'][key] for key in ('bytes', 'sha256')}

    def test_old_host_clock_can_exceed_new_clock_without_rewriting_it(self):
        self.assertGreater(self.old['started_ns'], self.meta['started_ns'])
        self.assertEqual(self.check()['started_ns'], 1)

    def test_unfrozen_auditor_sources_are_rejected(self):
        with patch.object(audit, 'REUSE_GATE_SOURCES', None), self.assertRaisesRegex(ValueError, 'not frozen'):
            self.check()

    def test_origin_fingerprint_cannot_be_relabelled(self):
        self.reuse['origin']['manifest']['sha256'] = '0' * 64
        with self.assertRaisesRegex(ValueError, 'anchors differ'): self.check()

    def test_verification_must_precede_new_smoke(self):
        self.reuse['verified_ns'] = 201
        with self.assertRaisesRegex(ValueError, 'followed observation start'): self.check()

    def test_gate_must_finish_before_verification(self):
        self.manifest['commands'][0]['finished_ns'] = 151
        with self.assertRaisesRegex(ValueError, 'followed reuse verification'): self.check()

    def test_actual_archive_rehash_is_mandatory(self):
        self.gate['archive']['independently_rehashed_by_this_gate'] = False
        with self.assertRaisesRegex(ValueError, 'actually rehashed'): self.check()

    def test_missing_runtime_body_cannot_pass(self):
        del self.compiled['candidate']['runtime_bodies']['nazo-state-server']
        with self.assertRaisesRegex(ValueError, 'body inventory'): self.check()

    def test_wrong_runtime_body_cannot_pass(self):
        self.compiled['candidate']['runtime_bodies']['nazo-state-server']['sha256'] = '0' * 64
        with self.assertRaisesRegex(ValueError, 'body identity'): self.check()

    def test_public_failures_or_missing_elf_overclaims_are_rejected(self):
        public = self.compiled['candidate']['public_exacts'][0]
        for key, value in (('failed', 1), ('test_ELF_body_available', True)):
            old = public[key]; public[key] = value
            with self.subTest(key=key), self.assertRaisesRegex(ValueError, 'public exact result/body scope'): self.check()
            public[key] = old

    def test_historical_partial_is_not_promoted(self):
        self.gate['accepted_measurement_cells'] = 1
        with self.assertRaisesRegex(ValueError, 'old partial measurements'): self.check()

    def test_success_flag_cannot_replace_exact_auditor_source(self):
        self.gate['tool_sources']['demand_compiled_gate.py']['sha256'] = '0' * 64
        with self.assertRaisesRegex(ValueError, 'auditor sources differ'): self.check()

    def test_retained_auditor_source_body_is_checked(self):
        (self.root / 'common/demand_compiled_gate.py').write_text('different source')
        with self.assertRaisesRegex(ValueError, 'auditor bytes differ'): self.check()

    def test_old_runtime_link_inputs_are_not_rewritten(self):
        self.manifest['builds']['candidate']['runtime_libraries']['nazo-state']['path'] = '/other/runtime'
        with self.assertRaisesRegex(ValueError, 'beyond executable paths'): self.check()

    def test_executable_relocation_mapping_is_exact(self):
        self.reuse['executables']['parent']['driver']['new_path'] = '/other/driver'
        with self.assertRaisesRegex(ValueError, 'identity/path mapping'): self.check()

    def test_linted_tool_source_cannot_become_original_elf_source(self):
        (self.root / 'common/lua_path_bench/demand.rs').write_text('changed lint source')
        with self.assertRaisesRegex(ValueError, 'not the original ELF input'): self.check()

    def test_reuse_cannot_claim_new_cargo_execution(self):
        self.manifest['commands'].append({'name': 'parent/cargo-build', 'exit_code': 0})
        with self.assertRaisesRegex(ValueError, 'falsely claims new product builds'): self.check()

    def test_actual_gate_command_and_log_are_bound(self):
        self.manifest['commands'][0]['command'][2] = '--evidence'
        with self.assertRaisesRegex(ValueError, 'omitted the full archive'): self.check()
        self.manifest['commands'][0]['command'][2] = '--archive'
        (self.root / 'origin-compiled-gate.stdout').write_text('changed log')
        with self.assertRaisesRegex(ValueError, 'gate command log differs'): self.check()

    def test_recursive_reuse_is_rejected(self):
        value = copy.deepcopy(self.old); value['artifact_reuse'] = {}; self.changed_origin(value)
        with self.assertRaisesRegex(ValueError, 'recursive artifact reuse'): self.check()

    def test_old_builds_still_must_precede_their_original_panel(self):
        value = copy.deepcopy(self.old)
        next(item for item in value['commands'] if item['name'] == 'candidate/public-tcp')['finished_ns'] = 10**15 + 201
        self.changed_origin(value)
        with self.assertRaisesRegex(ValueError, 'overlapped or followed measurements'): self.check()


class SmokePlanControls(unittest.TestCase):
    def test_each_of_54_cases_executes_both_arms_exactly_once(self):
        rows = audit.smoke_plan(P)
        self.assertEqual(len(rows), 108)
        self.assertEqual(Counter(row['family'] for row in rows), {'cold': 36, 'steady': 48, 'activation': 24})
        self.assertEqual(len({tuple(row[key] for key in (*audit.CASE_FIELDS, 'role')) for row in rows}), 108)
        for index, row in enumerate(rows):
            self.assertEqual(row['cell'], index)
            self.assertEqual((row['block'], row['rep'], row['pair_index'], row['comparison']), (0, 0, 0, 'SMOKE'))
            first = 'parent' if index // 2 % 2 == 0 else 'peer'
            self.assertEqual(row['role'], first if index % 2 == 0 else ('peer' if first == 'parent' else 'parent'))

    def test_smoke_is_not_aa_or_ab(self):
        with self.assertRaisesRegex(ValueError, 'standalone AB'):
            audit.comparison([{'comparison': 'SMOKE', 'valid': True}])


class SmokeFlowControls(unittest.TestCase):
    """Test stream admission while generating large synthetic reports on demand.

Only reference/command-log I/O is mocked; all 108 complete result validators
execute, including each 30,000-row arrival trace. Original byte/log controls
remain separate. This is not evidence that real product smoke has run.
"""
    def setUp(self):
        temp = tempfile.TemporaryDirectory(); self.addCleanup(temp.cleanup); self.root = Path(temp.name)
        self.folder = self.root / 'demand-smoke'; self.folder.mkdir()
        self.schedule = audit.smoke_plan(P)
        self.meta = {'schema': P['panel_schema'], 'protocol': P, 'comparison': 'SMOKE',
                     'scope': 'contract-only-no-adoption', 'started_ns': 1,
                     'identities': {'parent': fixtures.synthetic_identity(),
                                    'peer': fixtures.synthetic_identity('candidate')}}
        self.envelope = {'started_ns': 0, 'deadline_ns': 10**15, 'private_gate_sha256': '1' * 64,
                         'private_audit_sha256': '2' * 64, 'cpu_topology_sha256': '3' * 64,
                         'server_cpus': '0,1,2', 'driver_cpus': '3', 'reuse_origin_manifest_sha256': '4' * 64}
        self.meta['global_deadline_ns'] = self.envelope['deadline_ns']
        write(self.root / 'manifest.json', {'artifact_reuse': {}})
        write(self.folder / 'metadata.json', self.meta); write(self.folder / 'plan.json', self.schedule)
        self.mutate = None; self.rows = []
        with (self.folder / 'runs.jsonl').open('w') as stream:
            for index in range(108):
                row, _, _ = self.cell(index); self.rows.append(row); stream.write(json.dumps(row) + '\n')
        write(self.folder / 'complete.json', {'status': 'complete', 'cells': 108, 'no_retry': True,
              'scope': 'contract-only-no-adoption', 'finished_ns': self.rows[-1]['cell_lifecycle']['end_ns'] + 1})

    def cell(self, index):
        planned = self.schedule[index]
        values = fixtures.fixture(**{key: planned[key] for key in audit.CASE_FIELDS})
        stamps = {'start_ns', 'end_ns', 'send_ns', 'ack_ns', 'planned_ns', 'epoch_ns', 'start_ready_ns',
                  'drained_ns', 'constructor_start_ns', 'observed_ns', 'before_spawn_ns', 'after_spawn_ns',
                  'ready_ns', 'before_shutdown_ns', 'closed_ns'}
        delta = index * 10**10

        def shift(value):
            if isinstance(value, dict):
                for name, item in value.items():
                    if name in stamps:
                        value[name] += delta
                    elif name == 'ordinary' and isinstance(item, list):
                        value[name] = [[i, due + delta, sent + delta, acked + delta] for i, due, sent, acked in item]
                    else:
                        shift(item)
            elif isinstance(value, list):
                for item in value: shift(item)
        for value in values: shift(value)
        row, result, recovery = values
        row.update(planned); row['driver_report'] = {'fixture_cell': index}
        row['cell_lifecycle'].update(children_cpu_before={'user_seconds': index * .1, 'system_seconds': index * .1},
            children_cpu_after={'user_seconds': (index + 1) * .1, 'system_seconds': (index + 1) * .1},
            parent_cpu_before_ns=index * 10000, parent_cpu_after_ns=index * 10000 + 1000)
        for server in (row['server'], row['reopen']['server'] if row['reopen'] else None):
            if server is not None:
                server['command'] = ['taskset', '-c', '0,1,2', '/binary/server', '127.0.0.1:0', '32']
                if row['mode'] != 'memory': server['command'] += [f'/data-smoke/cell-{index:04d}', row['mode']]
        if row['reopen']: row['reopen']['driver_report'] = {'fixture_cell': index, 'recovery': True}
        return row, result, recovery

    def check(self):
        def report(folder, reference, expected_path):
            _, result, recovery = self.cell(reference['fixture_cell'])
            value = recovery if reference.get('recovery') else result
            if self.mutate: self.mutate(reference['fixture_cell'], value)
            return value, Path(folder) / expected_path
        original_read_text = Path.read_text

        def guarded(path, *args, **kwargs):
            if path.name == 'runs.jsonl': raise AssertionError('smoke index must be streamed')
            return original_read_text(path, *args, **kwargs)
        with patch.object(audit, 'execution_envelope', return_value=self.envelope), \
             patch.object(audit, 'referenced_report', side_effect=report), \
             patch.object(audit, 'command_receipt'), patch.object(Path, 'read_text', guarded):
            return audit.audit_smoke(self.folder, P)

    def test_full_contract_flow_exports_no_performance_summary(self):
        value = self.check()
        self.assertTrue(value['valid'], value['errors']); self.assertEqual(value['cells'], 108)
        self.assertTrue(value['no_adoption'])
        self.assertTrue(all(set(item) == {'cell', 'valid'} for item in value['observations']))
        self.assertNotIn('aa_gate', value); self.assertNotIn('cases', value)

    def test_complete_marker_does_not_erase_partial_evidence(self):
        write(self.folder / 'partial.json', {'status': 'partial', 'failed_cell': 0})
        value = self.check(); self.assertFalse(value['valid'])
        self.assertIn('partial contract smoke', ' '.join(value['errors']))

    def test_real_result_validator_still_requires_10000_steady_samples(self):
        target = next(row['cell'] for row in self.schedule if row['family'] == 'steady')
        def mutate(index, report):
            if index == target: fixtures.phase(report, 'measure')['commands'] = 9999
        self.mutate = mutate
        value = self.check(); self.assertFalse(value['valid'])
        self.assertTrue(any('cell ' + str(target) in message for message in value['errors']))


if __name__ == '__main__':
    unittest.main()
