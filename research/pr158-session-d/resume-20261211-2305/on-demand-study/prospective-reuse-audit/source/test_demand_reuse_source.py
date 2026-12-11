#!/usr/bin/env python3
"""Prospective synthetic controls. No real new-run result or product is read/run."""
import copy
import hashlib
import io
import json
from pathlib import Path
import tempfile
import unittest

import demand_reuse_source as audit


class Fixture:
    def __init__(self, root):
        self.root = Path(root)
        self.files = audit.Files(root)

    def put(self, name, value):
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        if isinstance(value, bytes):
            path.write_bytes(value)
        else:
            path.write_text(json.dumps(value, sort_keys=True) + '\n')
        return {'path': name, **audit.file_identity(path)}

    def ref(self, name):
        return {'path': name, **self.files.identity(name)}


def protocol():
    return {'panel_schema': 'pr158.lua-demand-panel.v1', 'row_schema': 'pr158.lua-demand-row.v1',
        'settings': {'seconds': 5, 'min_commands': 10000, 'warmup': 32},
        'families': {'cold': {'workloads': ['demand_cold_ping', 'demand_cold_eval', 'demand_cold_function']},
            'steady': {'workloads': ['demand_hot_get_unused', 'demand_hot_get_active', 'demand_hot_eval', 'demand_hot_fcall']},
            'activation': {'workloads': ['demand_pulse_eval', 'demand_pulse_function']}}}


def build(role):
    commit, tree = audit.SOURCE_PAIR[role]
    return {'commit': commit, 'tree': tree, 'common_driver_sources': {},
        'executables': {kind: {'path': '/new/demand-reuse-evidence/' + role + '/' + kind,
            'bytes': 4, 'sha256': hashlib.sha256(b'\x7fELF').hexdigest()} for kind in ('server', 'driver')}}


def environment():
    manifest = {'status': 'complete', 'protocol': protocol(), 'builds': {role: build(role) for role in ('parent', 'candidate')},
        'server_cpus': '0', 'driver_cpus': '1', 'global_deadline_ns': 1000000}
    origin = {'new_output_root': '/new/demand-reuse-evidence', 'new_work_root': '/new/pr158-lua-demand-reuse',
        'new_python': '/usr/bin/python3', 'reuse_verified_ns': 5}
    return manifest, origin


def row_for(index=0, path='embedded', mode='memory', family='cold', workload='demand_cold_ping', role='parent'):
    return {'cell': index, 'comparison': 'SMOKE', 'family': family, 'path': path, 'mode': mode,
        'workload': workload, 'block': 0, 'rep': 0, 'pair_index': 0, 'order': index % 2, 'role': role}


def terminal(native=False):
    return {'counter': 42, 'counter_present': True, 'ordinary_present': False, 'function_present': False,
        'counter_reply_hex': '24320d0a34320d0a', 'ordinary_reply_hex': None,
        'function_reply_hex': None, 'native_verified': native}


def owner(row, artifacts, manifest, origin, start, reopen=False):
    command = ['taskset', '-c', manifest['server_cpus'], artifacts['server']['path'], '127.0.0.1:0', '32']
    if row['mode'] != 'memory':
        command += [origin['new_work_root'] + '/data-smoke' + f"/cell-{row['cell']:04d}", row['mode']]
    cold = row['family'] == 'cold' and not reopen
    return {'command': command, 'mode': row['mode'], 'status': 'closed', 'normal_shutdown': True,
        'readiness_public_commands': 0, 'readiness': 'stdout-listener-line', 'before_spawn_ns': start + 1,
        'after_spawn_ns': start + 2, 'ready_ns': start + 3, 'before_shutdown_ns': start + 40,
        'closed_ns': start + 45, 'spawn_to_stdout_ready_ns': 2, 'shutdown_ns': 5,
        'pid': 4000 + row['cell'] + (2000 if reopen else 0), 'port': 20000 + row['cell'],
        'exit_code': 0, 'exit_before_shutdown': None, 'shutdown_eof': True, 'shutdown_reply_hex': '',
        'shutdown_request_hex': b'*2\r\n$8\r\nSHUTDOWN\r\n$3\r\nNOW\r\n'.hex(),
        'smaps_after_ready': None if cold else 'synthetic', 'status_after_ready': None if cold else 'synthetic',
        'ready_memory_observation': 'deferred_until_business_ack' if cold else 'after_stdout_ready'}


def put_owner(fixture, folder, value):
    fixture.put(folder + '/server.json', value)
    fixture.put(folder + '/server.stdout', ('Listening on 127.0.0.1:' + str(value['port']) + '\n').encode())
    fixture.put(folder + '/server.stderr', b'')


def put_driver(fixture, folder, argv, row, bounds, server=None, recovery=False):
    life = {'start_ns': bounds[0] + 1, 'end_ns': bounds[1] - 1, 'wall_ns': bounds[1] - bounds[0] - 2}
    value = {'schema': 'pr158.lua-demand-reopen.v1' if recovery else 'pr158.lua-demand-bench.v1',
        'status': 'ok', 'all_replies_verified': True, 'protocol': 'RESP2', 'clock': 'CLOCK_MONOTONIC',
        'path': row['path'], 'mode': row['mode'], 'workload': row['workload'], 'family': row['family'],
        'pids': {'driver': 1000 + row['cell'], 'server': server['pid'] if server else None},
        'lifecycle': life, 'terminal': terminal(row['path'] == 'embedded'), 'reopen_terminal': None, 'phases': []}
    if row['path'] == 'embedded' and row['mode'] != 'memory':
        value['reopen_terminal'] = copy.deepcopy(value['terminal'])
        value['phases'] = [{'name': 'reopen'}, {'name': 'reopen_close'}]
    if recovery:
        value['verified'] = True
    ref = fixture.put(folder + '/driver.stdout', value)
    errors = fixture.put(folder + '/driver.stderr', b'')
    command = {'command': argv, 'started_ns': bounds[0], 'finished_ns': bounds[1], 'exit_code': 0,
        'driver.stdout': audit.identity_part(ref), 'driver.stderr': audit.identity_part(errors)}
    fixture.put(folder + '/command.json', command)
    return value, ref, command


def put_cell(fixture, manifest, origin, planned):
    row = {**planned, 'schema': manifest['protocol']['row_schema'], 'status': 'ok',
        'server': None, 'reopen': None, 'driver_report': None}
    start = 100 + row['cell'] * 120
    row['cell_lifecycle'] = {'start_ns': start, 'end_ns': start + 100, 'wall_ns': 100}
    folder = 'demand-smoke' + f"/cell-{row['cell']:04d}"
    role = 'parent' if row['role'] == 'parent' else 'candidate'
    artifacts = manifest['builds'][role]['executables']
    if row['path'] == 'tcp':
        row['server'] = owner(row, artifacts, manifest, origin, start)
        put_owner(fixture, folder + '/server', row['server'])
    argv = audit.actual_driver_command(row, artifacts, manifest, origin, row['server'])
    report, ref, _ = put_driver(fixture, folder, argv, row, (start + 10, start + 35), row['server'])
    row['driver_report'] = {**ref, 'path': ref['path'].removeprefix('demand-smoke/')}
    if row['path'] == 'tcp' and row['mode'] != 'memory':
        reopened = owner(row, artifacts, manifest, origin, start + 50, reopen=True)
        put_owner(fixture, folder + '/reopen-server', reopened)
        argv = audit.actual_driver_command(row, artifacts, manifest, origin, reopened, recovery=True, terminal=report['terminal'])
        _, ref, _ = put_driver(fixture, folder + '/reopen-driver', argv, row, (start + 60, start + 85), reopened, recovery=True)
        row['reopen'] = {'verified': True, 'server': reopened,
            'driver_report': {**ref, 'path': ref['path'].removeprefix('demand-smoke/')}}
    return row


def smoke_fixture(root):
    fixture = Fixture(root); manifest, origin = environment()
    plan = []
    for family, spec in manifest['protocol']['families'].items():
        for path in ('embedded', 'tcp'):
            for mode in ('memory', 'write', 'sync'):
                for workload in spec['workloads']:
                    for role in ('parent', 'peer'):
                        plan.append(row_for(len(plan), path, mode, family, workload, role))
    fixture.put('demand-smoke/plan.json', plan)
    fixture.put('demand-smoke/metadata.json', {'schema': manifest['protocol']['panel_schema'],
        'protocol': manifest['protocol'], 'comparison': 'SMOKE', 'started_ns': 20,
        'global_deadline_ns': manifest['global_deadline_ns'], 'scope': 'contract-only-no-adoption',
        'identities': {'parent': manifest['builds']['parent'], 'peer': manifest['builds']['candidate']}})
    rows = [put_cell(fixture, manifest, origin, cell) for cell in plan]
    fixture.put('demand-smoke/runs.jsonl', ''.join(json.dumps(row) + '\n' for row in rows).encode())
    fixture.put('demand-smoke/complete.json', {'status': 'complete', 'cells': 108, 'finished_ns': 14000,
        'no_retry': True, 'scope': 'contract-only-no-adoption', 'no_adoption': True})
    command = {'command': audit.panel_invocation('demand-smoke-panel', manifest, origin),
        'started_ns': 10, 'finished_ns': 15000, 'exit_code': 0}
    return fixture, manifest, origin, {'demand-smoke-panel': command}, rows


def download_fixture(root):
    fixture = Fixture(root)
    fixture.put('unpacked/demand-reuse-evidence/manifest.json', {'status': 'synthetic'})
    fixture.put('unpacked/demand-reuse-preflight/controls.log', b'synthetic passed\n')
    rows = [{'path': name.removeprefix('unpacked/'), **fixture.files.identity(name)}
        for name in sorted(fixture.files.names()) if name.startswith('unpacked/')]
    index = fixture.put('archive-members.jsonl', ''.join(json.dumps(x) + '\n' for x in rows).encode())
    case = {'schema': 'pr158.demand-reuse-audit-source-case.v1', 'frozen': True, 'download_limits': audit.DOWNLOAD_LIMITS, 'repository': audit.REPOSITORY,
        'run_id': audit.NEW_RUN, 'head_sha': audit.NEW_HEAD, 'head_branch': audit.NEW_BRANCH,
        'artifact_name': audit.ARTIFACT_NAME, 'artifact_id': 123, 'archive_bytes': 100,
        'archive_sha256': 'a' * 64, 'source_conclusion': 'failure', 'run_attempt': 1}
    ref = fixture.put('source-case.json', case)
    run = {'id': audit.NEW_RUN, 'head_sha': audit.NEW_HEAD, 'head_branch': audit.NEW_BRANCH,
        'status': 'completed', 'conclusion': 'failure', 'run_attempt': 1,
        'repository': {'full_name': audit.REPOSITORY}}
    artifact = {'id': 123, 'name': audit.ARTIFACT_NAME, 'size_in_bytes': 100, 'digest': 'sha256:' + 'a' * 64,
        'expired': False, 'workflow_run': {'id': audit.NEW_RUN, 'head_sha': audit.NEW_HEAD}}
    rr = fixture.put('source-run.json', run); ar = fixture.put('source-artifact.json', artifact)
    provenance = {**case, 'schema': 'pr158.independent-evidence-download.v1', 'status': 'verified',
        'source_case': ref, 'member_index': index, 'source-run.json_sha256': rr['sha256'],
        'source-artifact.json_sha256': ar['sha256'], 'expanded_bytes': sum(x['bytes'] for x in rows),
        'archive_directory_members': 0, 'archive_members': len(rows), 'fetcher_sha256': 'b' * 64,
        'archive_regular_members': len(rows), 'member_index_complete': True,
        'archive_whole_sha256_verified': True, 'all_regular_members_sha256': True,
        'extraction_limits': audit.DOWNLOAD_LIMITS}
    fixture.put('provenance.json', provenance)
    return fixture, provenance


class PrimitiveControls(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory(); self.addCleanup(self.temp.cleanup)
        self.fixture = Fixture(self.temp.name)

    def test_duplicate_json_key_rejected(self):
        with self.assertRaises(audit.InvalidEvidence):
            audit.strict_json(b'{"status":"ok","status":"partial"}')

    def test_nonfinite_json_rejected(self):
        with self.assertRaises(audit.InvalidEvidence):
            audit.strict_json(b'{"wall":NaN}')

    def test_path_escape_rejected(self):
        for path in ('../a', '/tmp/a', 'a/../b', 'a\\b', './x'):
            with self.subTest(path=path), self.assertRaises(audit.InvalidEvidence):
                audit.safe_relative(path)

    def test_symlink_parent_rejected(self):
        self.fixture.put('real/file', b'x')
        (self.fixture.root / 'link').symlink_to(self.fixture.root / 'real', target_is_directory=True)
        with self.assertRaises(audit.InvalidEvidence):
            self.fixture.files.identity('link/file')

    def test_raw_hash_detects_changed_bytes(self):
        reference = self.fixture.put('report', b'old')
        self.fixture.put('report', b'new')
        with self.assertRaises(audit.InvalidEvidence):
            self.fixture.files.ref(reference)

    def test_integer_clock_rejects_boolean(self):
        with self.assertRaises(audit.InvalidEvidence):
            audit.interval({'start_ns': True, 'end_ns': 5})

    def test_clock_wrong_parent_rejected(self):
        with self.assertRaises(audit.InvalidEvidence):
            audit.interval({'start_ns': 2, 'end_ns': 6}, outer=(3, 7))

    def test_duplicate_cli_flag_rejected(self):
        with self.assertRaises(audit.InvalidEvidence):
            audit.flags(['--pid', '1', '--pid', '2'])

    def test_complete_inventory_binds_all_files(self):
        ref = self.fixture.put('one', b'a')
        self.fixture.put('evidence-sha256.jsonl', (json.dumps(ref) + '\n').encode())
        self.assertTrue(audit.inventory_proof(self.fixture.files, True)['covers_all_retained_files'])
        self.fixture.put('two', b'b')
        with self.assertRaises(audit.InvalidEvidence):
            audit.inventory_proof(self.fixture.files, True)

    def test_partial_inventory_is_explicit_prefix(self):
        self.fixture.put('one', b'a')
        result = audit.inventory_proof(self.fixture.files, False)
        self.assertFalse(result['available'])


class DownloadControls(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory(); self.addCleanup(self.temp.cleanup)
        self.fixture, self.provenance = download_fixture(self.temp.name)

    def run_proof(self):
        return audit.download_proof(audit.Files(self.fixture.root / 'unpacked/demand-reuse-evidence'),
            self.fixture.root / 'provenance.json')

    def test_complete_synthetic_download_members_bind(self):
        value = self.run_proof()
        self.assertEqual(value['regular_members_rehashed'], 2)
        self.assertTrue(value['whole_ZIP_rehashed_by_download_tool'])
        self.assertFalse(value['whole_ZIP_rehashed_again_by_this_reader'])

    def test_member_mutation_rejected(self):
        self.fixture.put('unpacked/demand-reuse-evidence/manifest.json', {'status': 'changed'})
        with self.assertRaises(audit.InvalidEvidence):
            self.run_proof()

    def test_unindexed_file_rejected(self):
        self.fixture.put('unpacked/demand-reuse-evidence/extra', b'x')
        with self.assertRaises(audit.InvalidEvidence):
            self.run_proof()

    def test_raw_api_metadata_mutation_rejected(self):
        value = self.fixture.files.obj('source-run.json'); value['head_sha'] = 'f' * 40
        self.fixture.put('source-run.json', value)
        with self.assertRaises(audit.InvalidEvidence):
            self.run_proof()

    def test_unfrozen_case_rejected_even_with_updated_ref(self):
        case = self.fixture.files.obj('source-case.json'); case['frozen'] = False
        self.provenance['source_case'] = self.fixture.put('source-case.json', case)
        self.fixture.put('provenance.json', self.provenance)
        with self.assertRaises(audit.InvalidEvidence):
            self.run_proof()

    def test_case_artifact_mismatch_rejected(self):
        case = self.fixture.files.obj('source-case.json'); case['artifact_id'] += 1
        self.provenance['source_case'] = self.fixture.put('source-case.json', case)
        self.fixture.put('provenance.json', self.provenance)
        with self.assertRaises(audit.InvalidEvidence):
            self.run_proof()

    def test_duplicate_member_rejected(self):
        raw = self.fixture.files.raw('archive-members.jsonl')
        self.provenance['member_index'] = self.fixture.put('archive-members.jsonl', raw + raw.splitlines()[0] + b'\n')
        self.fixture.put('provenance.json', self.provenance)
        with self.assertRaises(audit.InvalidEvidence):
            self.run_proof()

    def test_partial_member_index_flag_rejected(self):
        self.provenance['member_index_complete'] = False
        self.fixture.put('provenance.json', self.provenance)
        with self.assertRaises(audit.InvalidEvidence):
            self.run_proof()

    def test_unverified_whole_zip_flag_rejected(self):
        self.provenance['archive_whole_sha256_verified'] = False
        self.fixture.put('provenance.json', self.provenance)
        with self.assertRaises(audit.InvalidEvidence):
            self.run_proof()

    def test_unbounded_extraction_contract_rejected(self):
        self.provenance['extraction_limits'] = {**audit.DOWNLOAD_LIMITS, 'maximum_members': 100001}
        self.fixture.put('provenance.json', self.provenance)
        with self.assertRaises(audit.InvalidEvidence):
            self.run_proof()

    def test_whole_archive_count_mismatch_rejected(self):
        self.provenance['archive_members'] += 1
        self.fixture.put('provenance.json', self.provenance)
        with self.assertRaises(audit.InvalidEvidence):
            self.run_proof()


class CommandControls(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory(); self.addCleanup(self.temp.cleanup)
        self.fixture = Fixture(self.temp.name)
        self.manifest, self.origin = environment()
        self.row = row_for()
        self.artifacts = self.manifest['builds']['parent']['executables']
        self.argv = audit.actual_driver_command(self.row, self.artifacts, self.manifest, self.origin)
        self.report, self.ref, self.call = put_driver(self.fixture, 'cell', self.argv, self.row, (20, 40))

    def prove(self, complete=True):
        return audit.report_proof(self.fixture.files, 'cell', self.ref, self.argv,
            self.row, (10, 50), None, complete)

    def test_actual_driver_body_command_and_clock_bind(self):
        report, proof = self.prove()
        self.assertEqual(report, self.report)
        self.assertTrue(proof['completed_command'])

    def test_replaced_actual_elf_path_rejected(self):
        self.call['command'] = self.call['command'].copy()
        self.call['command'][3] = '/wrong/server'
        self.fixture.put('cell/command.json', self.call)
        with self.assertRaises(audit.InvalidEvidence):
            self.prove()

    def test_changed_raw_stdout_rejected_without_ref_rewrite(self):
        self.report['workload'] = 'demand_cold_eval'
        self.fixture.put('cell/driver.stdout', self.report)
        with self.assertRaises(audit.InvalidEvidence):
            self.prove()

    def test_rehashed_wrong_case_body_still_rejected(self):
        self.report['workload'] = 'demand_cold_eval'
        self.ref = self.fixture.put('cell/driver.stdout', self.report)
        self.call['driver.stdout'] = audit.identity_part(self.ref)
        self.fixture.put('cell/command.json', self.call)
        with self.assertRaises(audit.InvalidEvidence):
            self.prove()

    def test_child_lifecycle_outside_actual_command_rejected(self):
        self.report['lifecycle'] = {'start_ns': 1, 'end_ns': 3, 'wall_ns': 2}
        self.ref = self.fixture.put('cell/driver.stdout', self.report)
        self.call['driver.stdout'] = audit.identity_part(self.ref)
        self.fixture.put('cell/command.json', self.call)
        with self.assertRaises(audit.InvalidEvidence):
            self.prove()

    def test_partial_non_json_stdout_preserved_only_as_partial(self):
        self.ref = self.fixture.put('cell/driver.stdout', b'progress before killed process\n')
        self.call.update(exit_code=-9, error='synthetic timeout', timed_out=True)
        self.call['driver.stdout'] = audit.identity_part(self.ref)
        self.fixture.put('cell/command.json', self.call)
        report, proof = self.prove(False)
        self.assertIsNone(report)
        self.assertIn('partial raw stdout', proof['scope'])
        with self.assertRaises(audit.InvalidEvidence):
            self.prove(True)

    def test_duplicate_new_stage_rejected(self):
        entry = {'name': 'origin-download', 'command': ['python', 'download.py'],
            'started_ns': 2, 'finished_ns': 3, 'exit_code': 0}
        for stream in ('stdout', 'stderr'):
            ref = self.fixture.put('origin-download.' + stream, b'')
            entry[stream] = {**ref, 'path': '/new/' + ref['path']}
        manifest = {'started_ns': 1, 'finished_ns': 10, 'no_retry': True, 'commands': [entry, entry]}
        with self.assertRaises(audit.InvalidEvidence):
            audit.top_commands(self.fixture.files, manifest, False)

    def test_old_and_new_domains_are_not_numerically_compared(self):
        # Both independently valid intervals may use unrelated monotonic origins.
        old = audit.original_command_order([{'name': 'build', 'started_ns': 100000, 'finished_ns': 100010}], 99999, 100011)
        new = audit.interval({'started_ns': 1, 'finished_ns': 2}, 'started_ns', 'finished_ns')
        self.assertEqual(old['commands'], 1)
        self.assertEqual(new, (1, 2))


class LifecycleControls(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory(); self.addCleanup(self.temp.cleanup)
        self.fixture = Fixture(self.temp.name)
        self.manifest, self.origin = environment()
        self.row = row_for(path='tcp', mode='write')
        self.artifacts = self.manifest['builds']['parent']['executables']
        self.owner = owner(self.row, self.artifacts, self.manifest, self.origin, 10)
        put_owner(self.fixture, 'server', self.owner)

    def prove(self):
        return audit.server_proof(self.fixture.files, 'server', self.owner, self.row, self.artifacts,
            self.manifest, self.origin, (10, 100), True)

    def mutate(self, key, value):
        self.owner[key] = value; self.fixture.put('server/server.json', self.owner)

    def test_normal_owner_receipt_and_raw_listener_pass(self):
        self.assertTrue(self.prove()['normal_shutdown'])

    def test_forced_shutdown_rejected(self):
        self.mutate('forced_kill', True)
        with self.assertRaises(audit.InvalidEvidence):
            self.prove()

    def test_readiness_ping_rejected(self):
        self.mutate('readiness_public_commands', 1)
        with self.assertRaises(audit.InvalidEvidence):
            self.prove()

    def test_wrong_data_root_rejected(self):
        self.owner['command'][-2] = '/wrong/data-aa/cell-0000'
        self.fixture.put('server/server.json', self.owner)
        with self.assertRaises(audit.InvalidEvidence):
            self.prove()

    def test_server_row_journal_divergence_rejected(self):
        altered = copy.deepcopy(self.owner); altered['pid'] += 1
        self.fixture.put('server/server.json', altered)
        with self.assertRaises(audit.InvalidEvidence):
            self.prove()

    def test_cold_ready_memory_sample_rejected(self):
        self.mutate('smaps_after_ready', 'unaccounted')
        with self.assertRaises(audit.InvalidEvidence):
            self.prove()

    def test_listener_port_mismatch_rejected(self):
        self.fixture.put('server/server.stdout', b'Listening on 127.0.0.1:99\n')
        with self.assertRaises(audit.InvalidEvidence):
            self.prove()


class PanelAndOutcomeControls(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.temp = tempfile.TemporaryDirectory()
        cls.fixture, cls.manifest, cls.origin, cls.commands, cls.rows = smoke_fixture(cls.temp.name)

    @classmethod
    def tearDownClass(cls):
        cls.temp.cleanup()

    def test_complete_108_smoke_source_lifecycles(self):
        value = audit.panel_proof(self.fixture.files, 'SMOKE', self.manifest, self.commands, self.origin, io.StringIO())
        self.assertEqual(value['rows'], 108)
        self.assertEqual(value['embedded_durable_reopens'], 36)
        self.assertEqual(value['tcp_durable_reopens'], 36)
        self.assertEqual(value['status'], 'complete')

    def test_unindexed_extra_smoke_cell_rejected(self):
        self.fixture.put('demand-smoke/cell-0108/driver.stdout', b'{}')
        try:
            with self.assertRaisesRegex(audit.InvalidEvidence, 'raw directory inventory'):
                audit.panel_proof(self.fixture.files, 'SMOKE', self.manifest, self.commands, self.origin, io.StringIO())
        finally:
            path = self.fixture.root / 'demand-smoke/cell-0108/driver.stdout'
            path.unlink(); path.parent.rmdir()

    def test_smoke_cell_cannot_be_relabeled_aa(self):
        original = self.fixture.files.raw('demand-smoke/runs.jsonl')
        wrong = copy.deepcopy(self.rows); wrong[0]['comparison'] = 'AA'
        self.fixture.put('demand-smoke/runs.jsonl', ''.join(json.dumps(x) + '\n' for x in wrong).encode())
        try:
            with self.assertRaises(audit.InvalidEvidence):
                audit.panel_proof(self.fixture.files, 'SMOKE', self.manifest, self.commands, self.origin, io.StringIO())
        finally:
            self.fixture.put('demand-smoke/runs.jsonl', original)

    def final_fixture(self, root, complete=True):
        fixture = Fixture(root)
        aa = {'valid': True, 'comparison': 'AA', 'aa_gate': {'ab_allowed': complete, 'failed_cases': [] if complete else ['synthetic-aa-failed']}}
        fixture.put('demand-aa-analysis.json', aa)
        smoke = {'valid': True, 'comparison': 'SMOKE', 'scope': 'contract-only-no-adoption', 'cells': 108, 'no_adoption': True}
        ref = fixture.put('demand-smoke-analysis.json', smoke)
        fixture.put('demand-comparison.json', {'valid': True, 'panels': [aa, {'valid': True, 'comparison': 'AB'}]})
        manifest = {'status': 'complete' if complete else 'inconclusive', 'frozen_binaries_unchanged': True,
            'startup_quantile_claim': False, 'smoke_gate': {'status': 'passed', 'scope': 'contract-only-no-adoption',
                'cells': 108, 'no_adoption': True, 'analysis': ref}, 'aa_gate': aa['aa_gate'],
            'demand_ab_started': complete, 'panel_order': ['demand-aa', 'demand-ab'] if complete else ['demand-aa']}
        panels = {'SMOKE': {'status': 'complete', 'rows': 108}, 'AA': {'status': 'complete', 'rows': 1728}}
        if complete:
            panels['AB'] = {'status': 'complete', 'rows': 1728}
        commands = {name: {'started_ns': index * 10, 'finished_ns': index * 10 + 5}
            for index, name in enumerate(audit.STAGES if complete else audit.STAGES[:6])}
        return fixture, manifest, commands, panels

    def test_complete_aa_ab_nested_analysis_shape_passes(self):
        with tempfile.TemporaryDirectory() as root:
            fixture, manifest, commands, panels = self.final_fixture(root)
            self.assertEqual(audit.final_state(fixture.files, manifest, commands, panels), 'complete-AA-AB')

    def test_full_aa_quality_failure_is_inconclusive_without_ab(self):
        with tempfile.TemporaryDirectory() as root:
            fixture, manifest, commands, panels = self.final_fixture(root, False)
            self.assertEqual(audit.final_state(fixture.files, manifest, commands, panels), 'AA-quality-inconclusive')

    def test_inconclusive_with_ab_raw_file_is_rejected(self):
        with tempfile.TemporaryDirectory() as root:
            fixture, manifest, commands, panels = self.final_fixture(root, False)
            fixture.put('demand-ab/metadata.json', {})
            with self.assertRaises(audit.InvalidEvidence):
                audit.final_state(fixture.files, manifest, commands, panels)

    def test_smoke_cannot_substitute_for_complete_aa(self):
        with tempfile.TemporaryDirectory() as root:
            fixture, manifest, commands, panels = self.final_fixture(root)
            panels['AA']['rows'] = 108
            with self.assertRaises(audit.InvalidEvidence):
                audit.final_state(fixture.files, manifest, commands, panels)

    def test_partial_prefix_is_never_full_aa_gate_failure(self):
        with tempfile.TemporaryDirectory() as root:
            value = audit.final_state(audit.Files(root), {'status': 'partial', 'error': 'real prefix failure'}, {}, {})
            self.assertEqual(value, 'partial-prefix-only')

    def test_ab_cannot_start_before_actual_aa_analysis(self):
        with tempfile.TemporaryDirectory() as root:
            fixture, manifest, commands, panels = self.final_fixture(root)
            commands['demand-ab-panel']['started_ns'] = commands['demand-aa-analysis']['started_ns']
            with self.assertRaises(audit.InvalidEvidence):
                audit.final_state(fixture.files, manifest, commands, panels)


class OriginScopeControls(unittest.TestCase):
    def setUp(self):
        self.gate = {'schema': 'pr158.independent-demand-compiled-input-gate.v1',
            'status': 'verified-compiled-inputs', 'findings': [], 'source_run': audit.SOURCE_RUN,
            'source_head': audit.STUDY_HEAD, 'source_artifact_id': audit.ARTIFACT_ID,
            'source_conclusion': 'failure', 'accepted_measurement_cells': 0,
            'candidate_AB_executed': False, 'product_executed_by_gate': False,
            'private_tests_reexecuted': False, 'public_tests_reexecuted': False,
            'actual_ELF_bodies_verified': 4, 'actual_runtime_rlib_bodies_verified': 10,
            'actual_public_exacts_verified': 4,
            'archive': {'bytes': audit.ARCHIVE_BYTES, 'sha256': audit.ARCHIVE_SHA256,
                'independently_rehashed_by_this_gate': True}, 'tool_sources': copy.deepcopy(audit.GATE_SOURCES)}

    def test_actual_old_failure_compiled_input_scope_is_valid(self):
        audit.compiled_scope(self.gate)

    def test_old_failure_cannot_be_rewritten_success(self):
        self.gate['source_conclusion'] = 'success'
        with self.assertRaises(audit.InvalidEvidence):
            audit.compiled_scope(self.gate)

    def test_original_prefix_cannot_count_as_new_accepted_measurement(self):
        self.gate['accepted_measurement_cells'] = 1
        with self.assertRaises(audit.InvalidEvidence):
            audit.compiled_scope(self.gate)

    def test_missing_runtime_body_proof_rejected(self):
        self.gate['actual_runtime_rlib_bodies_verified'] = 9
        with self.assertRaises(audit.InvalidEvidence):
            audit.compiled_scope(self.gate)

    def test_different_same_job_gate_source_rejected(self):
        self.gate['tool_sources']['demand_compiled_gate.py']['sha256'] = '0' * 64
        with self.assertRaises(audit.InvalidEvidence):
            audit.compiled_scope(self.gate)

    def test_gate_may_not_claim_executed_product(self):
        self.gate['product_executed_by_gate'] = True
        with self.assertRaises(audit.InvalidEvidence):
            audit.compiled_scope(self.gate)

    def test_bool_does_not_satisfy_integer_body_count(self):
        self.gate['actual_ELF_bodies_verified'] = True
        with self.assertRaises(audit.InvalidEvidence):
            audit.compiled_scope(self.gate)

    def test_only_executable_paths_may_be_relocated(self):
        original = {'features': ['lua'], 'profile': {'lto': 'thin'},
            'actual_codegen': {'server': {'argv': ['rustc', '-Clto=thin']}}, 'executables': {'server': '/old'}}
        current = copy.deepcopy(original); current['executables']['server'] = '/new'
        audit.unchanged_build(original, current)
        current['profile']['lto'] = 'off'
        with self.assertRaises(audit.InvalidEvidence):
            audit.unchanged_build(original, current)

    def test_changed_old_raw_compile_argv_rejected(self):
        original = {'actual_codegen': {'server': {'argv': ['rustc', '-Clto=thin']}}}
        current = copy.deepcopy(original); current['actual_codegen']['server']['argv'][-1] = '-Clto=off'
        with self.assertRaises(audit.InvalidEvidence):
            audit.unchanged_build(original, current)

    def aa_role_counterexample(self, changed_kind):
        with tempfile.TemporaryDirectory() as root:
            fixture = Fixture(root); manifest, origin = environment()
            expected = copy.deepcopy(manifest['builds']['parent'])
            expected['executables'][changed_kind] = manifest['builds']['candidate']['executables'][changed_kind]
            fixture.put('demand-aa/metadata.json', {'schema': manifest['protocol']['panel_schema'],
                'comparison': 'AA', 'protocol': manifest['protocol'], 'started_ns': 20,
                'global_deadline_ns': manifest['global_deadline_ns'],
                'identities': {'parent': manifest['builds']['parent'], 'peer': expected}})
            commands = {'demand-aa-panel': {'command': audit.panel_invocation('demand-aa-panel', manifest, origin),
                'started_ns': 10, 'finished_ns': 100, 'exit_code': 0}}
            with self.assertRaisesRegex(audit.InvalidEvidence, 'including both AA arms'):
                audit.panel_proof(fixture.files, 'AA', manifest, commands, origin, io.StringIO())

    def test_aa_peer_server_must_be_original_parent_body(self):
        self.aa_role_counterexample('server')

    def test_aa_peer_driver_must_be_original_parent_body(self):
        self.aa_role_counterexample('driver')


if __name__ == '__main__':
    unittest.main(verbosity=2)
