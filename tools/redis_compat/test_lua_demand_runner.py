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
