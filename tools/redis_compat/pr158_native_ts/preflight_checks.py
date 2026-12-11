"""Small controller checks without compiling or starting a product service."""
import ast
import copy
import importlib.util
import io
import json
import math
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.dont_write_bytecode = True
HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location('native_ts_controller_checks', HERE / 'run.py')
controller = importlib.util.module_from_spec(spec)
spec.loader.exec_module(controller)


def observations():
    rows = []
    for name in ('ordinary', 'compression'):
        for block in range(4):
            for label in ('baseline_a', 'baseline_b'):
                rows.append(dict(phase='AA', block=block, role='baseline', label=label,
                                 workload=name, requests=1000, minimum_samples_met=True,
                                 time_target_met=True, requests_per_second=1000.0, p99_us=100.0,
                                 service_cpu_ns_per_op=1000.0, client_cpu_ns_per_op=500.0,
                                 service_rss_kib=1000, service_pss_kib=900,
                                 response_bytes_per_op=200))
    return rows


class ControllerChecks(unittest.TestCase):
    def test_service_connection_limit_is_independent_of_cpu_affinity(self):
        for cores in ([0], [1, 3]):
            with self.subTest(cores=cores), tempfile.TemporaryDirectory() as temporary:
                directory = Path(temporary)
                with patch.object(controller.subprocess, 'Popen') as launch, \
                        patch.object(controller.selectors, 'DefaultSelector') as selector, \
                        patch.object(controller.socket, 'create_connection') as connect, \
                        patch.object(controller.os, 'sched_setaffinity') as affinity:
                    child = launch.return_value
                    child.stdout = io.StringIO('127.0.0.1:12345\n')
                    child.pid = 123
                    child.poll.return_value = None
                    selector.return_value.__enter__.return_value.select.return_value = [object()]
                    with controller.server(Path('/frozen/server'), cores, directory) as observed:
                        self.assertEqual(observed, (12345, 123, 'memory'))
                        command = ['/frozen/server', '127.0.0.1:0', '32']
                        self.assertEqual(launch.call_args.args[0], command)
                        launch.call_args.kwargs['preexec_fn']()
                        affinity.assert_called_once_with(0, cores)
                        connect.assert_called_once_with(('127.0.0.1', 12345), timeout=5)
                        receipt = json.loads((directory / 'server-command.json').read_text())
                        self.assertEqual(receipt['argv'], command)
                        self.assertEqual(receipt['connection_limit'], 32)
                        self.assertEqual(receipt['affinity_cpus'], cores)
                    child.kill.assert_called_once_with()
                    child.wait.assert_called_once_with()
                    self.assertTrue(child.stdout.closed)

    def gate(self, rows):
        with tempfile.TemporaryDirectory() as temporary:
            path = Path(temporary)
            (path / 'runs.jsonl').write_text(''.join(json.dumps(row) + '\n' for row in rows))
            gates = controller.aa_gates(path, ['ordinary', 'compression'])
            controller.summarize(path)
            summaries = json.loads((path / 'paired-summary.json').read_text())
            return gates['workloads'], summaries

    def test_four_valid_pairs_pass_without_adjusting_metrics(self):
        rows = observations()
        before = copy.deepcopy(rows)
        gates, summaries = self.gate(rows)
        self.assertTrue(all(value['passed'] for value in gates.values()))
        self.assertEqual(rows, before)
        self.assertEqual(len(summaries), 8)

    def test_zero_negative_and_nonfinite_cpu_are_not_divided_or_dropped(self):
        for metric in ('service_cpu_ns_per_op', 'client_cpu_ns_per_op'):
            for value in (0.0, -1.0, math.nan, math.inf):
                rows = observations()
                rows[0][metric] = value
                gates, summaries = self.gate(rows)
                self.assertFalse(gates['ordinary']['passed'])
                self.assertTrue(gates['compression']['passed'])
                self.assertEqual(gates['ordinary']['invalid_pair_blocks'], [0])
                self.assertIn(metric, gates['ordinary']['failed_metrics'])
                pair = next(row for row in summaries if row['workload'] == 'ordinary' and row['block'] == 0)
                self.assertIsNone(pair['ratios'][metric])

    def test_inadequate_duration_or_p99_samples_invalidates_only_its_cell(self):
        for field, value in (('time_target_met', False), ('minimum_samples_met', False), ('requests', 999)):
            rows = observations()
            rows[1][field] = value
            gates, _ = self.gate(rows)
            self.assertFalse(gates['ordinary']['passed'])
            self.assertTrue(gates['compression']['passed'])

    def test_missing_or_duplicated_arm_cannot_form_a_valid_pair(self):
        for rows in (observations()[1:], observations() + [observations()[0]]):
            gates, _ = self.gate(rows)
            self.assertFalse(gates['ordinary']['passed'])
            self.assertTrue(gates['compression']['passed'])

    def test_predeclared_median_bounds_preserve_all_four_pairs(self):
        rows = observations()
        for row in rows:
            if row['workload'] == 'ordinary' and row['label'] == 'baseline_b':
                row['requests_per_second'] = 1060.0
        gates, _ = self.gate(rows)
        self.assertFalse(gates['ordinary']['passed'])
        self.assertEqual(gates['ordinary']['failed_metrics'], ['requests_per_second'])
        self.assertEqual(len(gates['ordinary']['pairs']), 4)
        self.assertTrue(gates['compression']['passed'])

    def test_exact_full_service_core_union_is_required(self):
        core = 'fixed-clock json key-watch persistence probabilistic search timeseries vector'.split()
        server = 'default probabilistic sentinel timeseries vector'.split()
        manifest = {'artifacts': [{'target': {'name': 'nazo_state'}, 'features': core},
                                 {'target': {'name': 'nazo-state-server'}, 'features': server}]}
        controller.features(manifest)
        for wrong in (core[:-1], core + ['sharded-bytes']):
            altered = copy.deepcopy(manifest)
            altered['artifacts'][0]['features'] = wrong
            with self.assertRaises(AssertionError):
                controller.features(altered)

    def test_public_seed_uses_encoding_keyword_and_exact_madd_timestamps(self):
        class Recorder:
            def request(self, *words):
                if words[0] == 'TS.CREATE':
                    for option in ('COMPRESSED', 'UNCOMPRESSED'):
                        if option in words:
                            assert words[words.index(option) - 1] == 'ENCODING'
                if words[0] == 'TS.MADD':
                    assert (len(words) - 1) % 3 == 0
                    return ['*', [[':', str(value)] for value in words[2::3]]]
                if words[0] == 'TS.ADD':
                    return [':', str(words[2])]
                assert words[0] in ('TS.CREATE', 'TS.CREATERULE')
                return ['+', 'OK']
        controller.seed(Recorder(), range(2), 3)
        self.assertLess(controller.LARGE_T + 65535 * 1_000_000, 2**63)

    def test_python_sources_parse(self):
        for name in ('run.py', 'build_driver.py', 'preflight_checks.py', 'compatibility.py', 'cloud.py'):
            ast.parse((HERE / name).read_text(), filename=name)


if __name__ == '__main__':
    unittest.main(verbosity=2)
