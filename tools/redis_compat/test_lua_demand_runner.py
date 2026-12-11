#!/usr/bin/env python3
"""Synthetic controls for native-profile identity, cold readiness and deadlines.

No Rust compilation, real server, private cache API or performance observation.
"""
import copy
import hashlib
import io
import json
from pathlib import Path
import tempfile
import time
import unittest
from unittest.mock import Mock, patch

import lua_demand_ci as ci
import lua_demand_panel as panel


def artifact(kind='bin'):
    return {'target': {'name': 'sample', 'kind': [kind]}}


def invocation(kind='bin', *extra):
    args = ['rustc', '--crate-name', 'sample', '-C', 'opt-level=3', '-C', 'codegen-units=1', '-C', 'debuginfo=1']
    args += ['--test'] if kind == 'test' else ['--crate-type', kind]
    if kind in ('bin', 'test'):
        args += ['-C', 'lto=thin']
    return {'argv': args + list(extra)}


class NativeProfileControls(unittest.TestCase):
    def test_final_native_profile(self):
        found = ci.verify_codegen(artifact(), [invocation()])
        self.assertEqual(found['resolved_codegen']['lto'], 'thin')

    def test_final_test_native_profile(self):
        found = ci.verify_codegen(artifact('test'), [invocation('test')])
        self.assertEqual(found['resolved_codegen']['codegen-units'], '1')

    def test_legacy_codegen_units_rejected(self):
        with self.assertRaises(ValueError):
            ci.verify_codegen(artifact(), [invocation('bin', '-C', 'codegen-units=128')])

    def test_legacy_debug_rejected(self):
        with self.assertRaises(ValueError):
            ci.verify_codegen(artifact(), [invocation('bin', '-C', 'debuginfo=0')])

    def test_lto_off_rejected(self):
        with self.assertRaises(ValueError):
            ci.verify_codegen(artifact(), [invocation('bin', '-C', 'lto=off')])

    def test_missing_lto_rejected_for_final_link(self):
        row = invocation()
        row['argv'] = row['argv'][:-2]
        with self.assertRaises(ValueError):
            ci.verify_codegen(artifact(), [row])

    def test_optimization_rejected(self):
        with self.assertRaises(ValueError):
            ci.verify_codegen(artifact(), [invocation('bin', '-C', 'opt-level=2')])

    def test_deferred_lto_bitcode_library(self):
        result = ci.verify_codegen(artifact('lib'), [invocation('lib', '-C', 'extra-filename=-abc')], Path('libsample-abc.rlib'))
        self.assertIn('library input', result['lto_scope'])

    def test_library_plugin_lto(self):
        result = ci.verify_codegen(artifact('lib'), [invocation('lib', '-C', 'linker-plugin-lto')])
        self.assertEqual(result['resolved_codegen']['linker-plugin-lto'], 'yes')

    def test_library_disabled_bitcode(self):
        with self.assertRaises(ValueError):
            ci.verify_codegen(artifact('lib'), [invocation('lib', '-C', 'embed-bitcode=no')])

    def test_wrong_library_suffix(self):
        with self.assertRaises(ValueError):
            ci.verify_codegen(artifact('lib'), [invocation('lib', '-C', 'extra-filename=-other')], Path('libsample-abc.rlib'))

    def test_ambiguous_actual_invocation(self):
        with self.assertRaises(ValueError):
            ci.verify_codegen(artifact(), [invocation(), invocation()])

    def test_no_matching_invocation(self):
        with self.assertRaises(ValueError):
            ci.verify_codegen(artifact(), [])


class BudgetAndEvidenceControls(unittest.TestCase):
    def test_global_deadline_caps_requested_timeout(self):
        with patch.object(ci.time, 'monotonic_ns', return_value=1_000_000_000):
            self.assertEqual(ci.bounded_timeout(6_000_000_000, 180), 5)
            self.assertEqual(ci.bounded_timeout(6_000_000_000, 2), 2)

    def test_expired_budget_cannot_be_reset(self):
        with patch.object(ci.time, 'monotonic_ns', return_value=6_000_000_000):
            with self.assertRaises(ValueError):
                ci.bounded_timeout(6_000_000_000, cleanup_grace=20)

    def test_cleanup_grace_is_explicit_not_extra_measurement_time(self):
        with patch.object(ci.time, 'monotonic_ns', return_value=1_000_000_000):
            self.assertEqual(ci.bounded_timeout(6_000_000_000, cleanup_grace=20), 25)
            self.assertEqual(ci.bounded_timeout(6_000_000_000, 2, cleanup_grace=20), 2)

    def test_bounded_file_reference_hash(self):
        with tempfile.TemporaryDirectory() as name:
            root = Path(name); target = root / 'driver.stdout'
            target.write_bytes(b'{"status":"synthetic"}\n')
            result = panel.file_ref(target, root)
            self.assertEqual(result, {'path': 'driver.stdout', 'bytes': target.stat().st_size,
                'sha256': hashlib.sha256(target.read_bytes()).hexdigest()})

    def test_reference_cannot_escape_root(self):
        with tempfile.TemporaryDirectory() as name:
            root = Path(name); child = root / 'child'; child.mkdir()
            target = root / 'driver.stdout'; target.write_text('{}')
            with self.assertRaises(ValueError):
                panel.file_ref(target, child)

    def test_reference_symlink_cannot_escape_root(self):
        with tempfile.TemporaryDirectory() as name:
            root = Path(name); child = root / 'child'; child.mkdir()
            target = root / 'driver.stdout'; target.write_text('{}')
            (child / 'alias').symlink_to(target)
            with self.assertRaises(ValueError):
                panel.file_ref(child / 'alias', child)

    def test_private_gate_requires_frozen_original_receipt(self):
        with self.assertRaises(ValueError):
            ci.private_gate(Path('absent'), {'required_correctness_gate': {'receipt_sha256': 'UNFROZEN_GATE'}})

    def test_private_receipt_identity_and_hash(self):
        with tempfile.TemporaryDirectory() as name:
            path = Path(name) / 'synthetic.json'
            features = ['cluster','default','json','lua','probabilistic','replication','search','sentinel','timeseries','vector']
            receipt = {'schema':'pr158.on-demand-resource-correctness.v1','status':'complete',
                'source_sha':'a' * 40,'source_tree':'b' * 40,'exacts':[f'synthetic_{i}' for i in range(11)],
                'positive_results':[{'exact':f'synthetic_{i}','passed':True} for i in range(11)],
                'negative_result':{'expected_failure':True,'marker':'synthetic fence','panic':['synthetic_6','synthetic.rs','1','1']},
                'source_inputs_match_after_normal_build':True,'restored_inputs_match':True,
                'final_inputs_match':True,'shutdown_source_restored':True,
                'negative_source':{'path':'crates/nazo-state-server/src/shutdown.rs',
                    'normal':{'bytes':198,'sha256':'d'*64},'negative':{'bytes':100,'sha256':'e'*64}},
                'normal_binary':{'sha256':'f'*64,'runtime_libraries':{'synthetic':{}},
                    'actual_codegen':{'features':features,'flags':{'opt-level':'3','lto':'thin','codegen-units':'1','debuginfo':'1'}}},
                'negative_binary':{'sha256':'0'*64,'runtime_libraries':{'synthetic':{}}}}
            receipt['negative_binary']['actual_codegen']=copy.deepcopy(receipt['normal_binary']['actual_codegen'])
            path.write_text(json.dumps(receipt))
            p = {'parent_commit': '0' * 40, 'candidate_commit': 'a' * 40, 'candidate_tree': 'b' * 40,
                'build':{'expected_features':{'nazo-state-server':features}},
                'required_correctness_gate': {'positive_exact_count':11,'positive_exacts':receipt['exacts'],'receipt_sha256': ci.sha(path),
                    'negative_marker':'synthetic fence','negative_exact':'synthetic_6'}}
            self.assertEqual(ci.private_gate(path, p)['sha256'], ci.sha(path))
            wrong = copy.deepcopy(p); wrong['candidate_commit'] = 'c' * 40
            with self.assertRaises(ValueError):
                ci.private_gate(path, wrong)
            for mutate in (
                lambda r:r.update(status='failed'),
                lambda r:r['positive_results'][0].update(passed=False),
                lambda r:r['positive_results'].pop(),
                lambda r:r['negative_result'].update(expected_failure=False),
                lambda r:r.update(restored_inputs_match=False),
                lambda r:r['negative_source']['negative'].update(bytes=99),
                lambda r:r['normal_binary']['actual_codegen']['flags'].update(lto='off'),
            ):
                bad=copy.deepcopy(receipt);mutate(bad);path.write_text(json.dumps(bad))
                updated=copy.deepcopy(p);updated['required_correctness_gate']['receipt_sha256']=ci.sha(path)
                with self.assertRaises(ValueError):
                    ci.private_gate(path,updated)
            path.write_text(json.dumps(receipt)+'\n')
            with self.assertRaises(ValueError):
                ci.private_gate(path, p)


class IndependentAuditControls(unittest.TestCase):
    def fixtures(self):
        normal={'sha256':'c'*64,'bytes':1234,'actual_codegen':{'flags':{'lto':'thin'}}}
        negative={'sha256':'d'*64,'bytes':1250,'actual_codegen':{'flags':{'lto':'thin'}}}
        producer={'sha256':'e'*64,'receipt':{'normal_binary':normal,'negative_binary':negative}}
        exacts=[f'synthetic_{i}' for i in range(11)]
        audit={'schema':'pr158.independent-on-demand-resource-audit.v1','status':'verified','findings':[],
            'producer_receipt_sha256':producer['sha256'],
            'metrics':{'candidate':'a'*40,'tree':'b'*40,'passed_exacts':list(exacts),
                'builds':{name:{'sha256':item['sha256'],'bytes':item['bytes'],
                    'actual_codegen':copy.deepcopy(item['actual_codegen']['flags'])}
                    for name,item in [('normal',normal),('without-stopped-check',negative)]}}}
        p={'candidate_commit':'a'*40,'candidate_tree':'b'*40,
            'required_correctness_gate':{'positive_exact_count':11,'positive_exacts':exacts,'receipt_sha256':producer['sha256']}}
        return p,producer,audit

    def check(self, mutate=None, accepted=False):
        p,producer,audit=self.fixtures()
        if mutate:mutate(audit)
        with tempfile.TemporaryDirectory() as name:
            path=Path(name)/'independent-synthetic.json';path.write_text(json.dumps(audit))
            p['required_correctness_gate']['audit_receipt_sha256']=ci.sha(path)
            if accepted:
                self.assertEqual(ci.private_audit(path,p,producer)['sha256'],ci.sha(path))
            else:
                with self.assertRaises((ValueError,KeyError)):
                    ci.private_audit(path,p,producer)

    def test_original_independent_receipt_binds_source_producer_and_both_elfs(self):
        self.check(accepted=True)

    def test_independent_failure_rejected(self):
        self.check(lambda a:a.update(status='failed'))

    def test_nonempty_findings_rejected(self):
        self.check(lambda a:a.update(findings=['synthetic missing input']))

    def test_another_source_rejected(self):
        self.check(lambda a:a['metrics'].update(candidate='f'*40))

    def test_another_producer_rejected(self):
        self.check(lambda a:a.update(producer_receipt_sha256='f'*64))

    def test_missing_exact_rejected(self):
        self.check(lambda a:a['metrics']['passed_exacts'].pop())

    def test_changed_negative_elf_rejected(self):
        self.check(lambda a:a['metrics']['builds']['without-stopped-check'].update(sha256='f'*64))

    def test_changed_codegen_rejected(self):
        self.check(lambda a:a['metrics']['builds']['normal']['actual_codegen'].update(lto='off'))

    def test_unfrozen_independent_receipt_rejected(self):
        p,producer,_=self.fixtures()
        p['required_correctness_gate']['audit_receipt_sha256']='UNFROZEN_AUDIT'
        with self.assertRaises(ValueError):
            ci.private_audit(Path('absent'),p,producer)


class GuestTopologyControls(unittest.TestCase):
    def fixture(self, root, layout=None):
        layout = layout or {0: (0, 0, '0,2\n'), 1: (0, 1, '1,3\n'),
            2: (0, 0, '0,2\n'), 3: (0, 1, '1,3\n')}
        for cpu, (package, core, siblings) in layout.items():
            folder = root / f'cpu{cpu}' / 'topology'; folder.mkdir(parents=True)
            for name, text in {'physical_package_id': f'{package}\n',
                'core_id': f'{core}\n', 'thread_siblings_list': siblings}.items():
                (folder / name).write_text(text)

    def test_interleaved_two_cores_keep_both_driver_siblings(self):
        with tempfile.TemporaryDirectory() as name:
            root = Path(name); self.fixture(root)
            receipt = ci.guest_cpu_topology([3, 0, 2, 1], root)
            self.assertEqual(ci.require_guest_partition(receipt), ('0,2', '1,3'))
            self.assertEqual(receipt['allowed_cpus'], [0, 1, 2, 3])
            self.assertEqual(receipt['groups'], [
                {'package_id': 0, 'core_id': 0, 'cpus': [0, 2]},
                {'package_id': 0, 'core_id': 1, 'cpus': [1, 3]}])
            item = receipt['cpus']['0']['files']['thread_siblings_list']
            self.assertEqual(item, {'path': str(root / 'cpu0/topology/thread_siblings_list'),
                'text': '0,2\n', 'bytes': 4, 'sha256': hashlib.sha256(b'0,2\n').hexdigest()})
            self.assertEqual(receipt['cpus']['0']['thread_siblings_list'], [0, 2])

    def test_contiguous_cpu_numbers_do_not_assume_interleaving(self):
        with tempfile.TemporaryDirectory() as name:
            root = Path(name); self.fixture(root, {0: (0, 0, '0-1\n'), 1: (0, 0, '0-1\n'),
                2: (0, 1, '2-3\n'), 3: (0, 1, '2-3\n')})
            receipt = ci.guest_cpu_topology([0, 1, 2, 3], root)
            self.assertEqual(ci.require_guest_partition(receipt), ('0,1', '2,3'))

    def test_partial_affinity_does_not_add_unavailable_siblings(self):
        with tempfile.TemporaryDirectory() as name:
            root = Path(name); self.fixture(root)
            receipt = ci.guest_cpu_topology([1, 2, 3], root)
            self.assertEqual(ci.require_guest_partition(receipt), ('2', '1,3'))
            self.assertNotIn('0', receipt['cpus'])
            self.assertEqual(receipt['cpus']['2']['thread_siblings_list'], [0, 2])

    def test_one_core_observation_is_retained_but_cannot_start_measurement(self):
        with tempfile.TemporaryDirectory() as name:
            root = Path(name); self.fixture(root)
            receipt = ci.guest_cpu_topology([0, 2], root)
            self.assertEqual(len(receipt['groups']), 1)
            self.assertEqual(receipt['server_cpus'], [])
            self.assertEqual(len(receipt['cpus']), 2)
            with self.assertRaisesRegex(ValueError, 'at least two observed guest'):
                ci.require_guest_partition(receipt)

    def test_package_and_core_pair_is_the_group_identity(self):
        with tempfile.TemporaryDirectory() as name:
            root = Path(name); self.fixture(root, {4: (1, 0, '4\n'), 7: (0, 0, '7\n')})
            receipt = ci.guest_cpu_topology([4, 7], root)
            self.assertEqual(ci.require_guest_partition(receipt), ('7', '4'))

    def test_sibling_map_disagreement_rejected(self):
        with tempfile.TemporaryDirectory() as name:
            root = Path(name); self.fixture(root)
            (root / 'cpu0/topology/thread_siblings_list').write_text('0-3\n')
            with self.assertRaisesRegex(ValueError, 'siblings disagree'):
                ci.guest_cpu_topology([0, 1, 2, 3], root)

    def test_unknown_guest_core_id_rejected(self):
        with tempfile.TemporaryDirectory() as name:
            root = Path(name); self.fixture(root)
            (root / 'cpu0/topology/core_id').write_text('-1\n')
            with self.assertRaisesRegex(ValueError, 'invalid guest topology identifier'):
                ci.guest_cpu_topology([0, 1, 2, 3], root)

    def test_invalid_affinity_is_not_silently_normalized(self):
        for allowed in ([], [0, 0], [-1, 2], [True, 2]):
            with self.subTest(allowed=allowed), self.assertRaises(ValueError):
                ci.guest_cpu_topology(allowed, Path('/nonexistent-synthetic-sysfs'))

    def test_malformed_or_duplicate_sibling_lists_rejected(self):
        for text in ('', '0,,1', '1-0', '0,0', '0-2,2', '-1', '1048576', '0;1'):
            with self.subTest(text=text), self.assertRaises(ValueError):
                ci.cpu_list(text)

    def test_missing_topology_file_cannot_fall_back_to_logical_split(self):
        with tempfile.TemporaryDirectory() as name:
            root = Path(name); self.fixture(root)
            (root / 'cpu0/topology/core_id').unlink()
            with self.assertRaises(FileNotFoundError):
                ci.guest_cpu_topology([0, 1, 2, 3], root)


class ColdReadinessControls(unittest.TestCase):
    def test_readiness_issues_zero_public_commands_then_normal_shutdown(self):
        with tempfile.TemporaryDirectory() as name:
            root = Path(name)
            process = Mock(pid=123456789, stdout=io.BytesIO())
            process.poll.return_value = None
            process.wait.return_value = 0
            stream = Mock()
            stream.recv.return_value = b''
            socket_context = Mock()
            socket_context.__enter__ = Mock(return_value=stream)
            socket_context.__exit__ = Mock(return_value=False)
            native_read = Path.read_text
            def proc_read(path, *args, **kwargs):
                return 'synthetic /proc observation' if str(path).startswith('/proc/') else native_read(path, *args, **kwargs)
            record = {}
            with patch.object(panel.subprocess, 'Popen', return_value=process), \
                 patch.object(panel, 'read_ready_line', return_value=b'listening 127.0.0.1:12345\n'), \
                 patch.object(panel.socket, 'create_connection', return_value=socket_context) as connect, \
                 patch.object(Path, 'read_text', proc_read):
                with panel.owned_server('/synthetic/server', root / 'data', root / 'run', 'memory', '0', time.monotonic() + 60, record):
                    connect.assert_not_called()
                    self.assertEqual(record['readiness_public_commands'], 0)
                    self.assertEqual(record['readiness'], 'stdout-listener-line')
                self.assertEqual(connect.call_count, 1)
            stream.sendall.assert_called_once_with(panel.encode([b'SHUTDOWN', b'NOW']))
            self.assertTrue(record['normal_shutdown'])
            self.assertEqual(record['status'], 'closed')
            process.kill.assert_not_called()

    def test_cold_readiness_defers_proc_observation_until_after_business_ack(self):
        with tempfile.TemporaryDirectory() as name:
            root = Path(name)
            process = Mock(pid=123456789, stdout=io.BytesIO())
            process.poll.return_value = None
            process.wait.return_value = 0
            stream = Mock(); stream.recv.return_value = b''
            socket_context = Mock()
            socket_context.__enter__ = Mock(return_value=stream)
            socket_context.__exit__ = Mock(return_value=False)
            record = {}; reads = []
            native_read = Path.read_text
            def proc_read(path, *args, **kwargs):
                if str(path).startswith('/proc/'):
                    reads.append(str(path))
                    return 'synthetic after-business-ACK observation'
                return native_read(path, *args, **kwargs)
            with patch.object(panel.subprocess, 'Popen', return_value=process), \
                 patch.object(panel, 'read_ready_line', return_value=b'listening 127.0.0.1:12345\n'), \
                 patch.object(panel.socket, 'create_connection', return_value=socket_context), \
                 patch.object(Path, 'read_text', proc_read):
                with panel.owned_server('/synthetic/server', root / 'data', root / 'run', 'memory', '0',
                    time.monotonic() + 60, record, cold=True):
                    self.assertEqual(reads, [])
                    self.assertIsNone(record['smaps_after_ready'])
                    self.assertIsNone(record['status_after_ready'])
                    self.assertEqual(record['ready_memory_observation'], 'deferred_until_business_ack')
                self.assertEqual(len(reads), 2)
            self.assertTrue(record['normal_shutdown'])

    def test_readiness_failure_retains_partial_and_kills_owned_process(self):
        with tempfile.TemporaryDirectory() as name:
            root = Path(name)
            process = Mock(pid=123456789, stdout=io.BytesIO())
            process.poll.return_value = None
            process.wait.return_value = -9
            record = {}
            with patch.object(panel.subprocess, 'Popen', return_value=process), \
                 patch.object(panel, 'read_ready_line', side_effect=ValueError('synthetic failed readiness')):
                with self.assertRaises(ValueError):
                    with panel.owned_server('/synthetic/server', root / 'data', root / 'run', 'memory', '0', time.monotonic() + 60, record):
                        self.fail('failure entered measurement body')
            self.assertFalse(record['normal_shutdown'])
            self.assertTrue(record['forced_kill'])
            self.assertTrue((root / 'run/server.json').is_file())


if __name__ == '__main__':
    unittest.main()
