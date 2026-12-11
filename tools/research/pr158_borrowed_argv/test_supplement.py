"""Supplement controls execute only tiny Python fixtures, never project Rust."""
from contextlib import redirect_stdout
import io
import json
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

import run_gate as gate
import run_supplement as supplement


class SupplementControls(unittest.TestCase):
    def test_exact_process_failure_keeps_raw_logs_and_marks_execution(self):
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            data = dict(tests=[supplement.pending()])
            failures = []

            def runner(argv, source, env, output, label, timeout):
                self.assertEqual(argv[1:], [supplement.EXACT, '--exact', '--nocapture', '--test-threads=1'])
                self.assertEqual(label, 'exact-8')
                (output/(label+'.stdout')).write_text('raw failure\n')
                (output/(label+'.stderr')).write_text('original error\n')
                gate.checkpoint(output/(label+'.process.json'), dict(pid=123, exit=101))
                raise RuntimeError('fixture exact failure')

            supplement.exercise(data, 'parent', '/fixture/elf', directory, {}, directory,
                                lambda: gate.checkpoint(directory/'checkpoint.json', data), failures, runner)
            row = data['tests'][0]
            self.assertEqual(row['status'], 'failed')
            self.assertEqual(row['process_exit'], 101)
            self.assertTrue(row['executed'] and row['execution_finished'])
            self.assertFalse(row['passed'] or row['complete'] or row['rust_passed'])
            self.assertEqual(len(failures), 1)
            self.assertEqual((directory/'exact-8.stderr').read_text(), 'original error\n')

    def test_failed_first_arm_does_not_hide_second_and_final_gate_is_nonzero(self):
        built, executed = [], []
        with tempfile.TemporaryDirectory() as temporary:
            output = Path(temporary)/'output'

            def runner(argv, source, env, directory, label, timeout=1500):
                text = ''
                if label == 'toolchain':
                    text = 'release: 1.100.0\n'
                elif label == 'checkout':
                    Path(argv[-2]).mkdir()
                elif label == 'roster':
                    text = '\n'.join(name+': test' for name in gate.selected_tests('minimal', 'candidate'))
                path = directory/(label+'.stdout')
                path.write_text(text)
                return path

            def build(source, target, directory, env, flags, features, profile, unit_test):
                arm = 'parent' if source.name.endswith('-parent-source') else 'candidate'
                built.append(arm)
                if arm == 'parent':
                    raise RuntimeError('fixture first-arm build failure')
                return dict(artifact=dict(features=[]), binary=dict(path='/fixture/elf')), []

            def exercise(data, arm, executable, source, env, directory, save, failures):
                self.assertEqual([r['name'] for r in data['tests']], [supplement.EXACT])
                executed.append((arm, supplement.EXACT))
                data['tests'][0].update(status='passed', complete=True, passed=True,
                                        executed=True, execution_finished=True, rust_passed=True)
                save()

            with patch.object(sys, 'argv', ['supplement', '--features', 'minimal', '--profile', 'debug', '--output', str(output)]), \
                 patch.object(supplement, 'verify_inheritance'), \
                 patch.object(gate, 'git', return_value='fixture-tool'), \
                 patch.object(gate, 'run', side_effect=runner), \
                 patch.object(gate, 'build_identity', side_effect=build), \
                 patch.object(supplement, 'exercise', side_effect=exercise), \
                 patch.object(supplement.subprocess, 'check_output', return_value=b''), \
                 redirect_stdout(io.StringIO()):
                with self.assertRaisesRegex(RuntimeError, 'independent supplement failure'):
                    supplement.main()
            result = json.loads((output/'result.json').read_text())
            self.assertEqual(built, ['parent', 'candidate'])
            self.assertEqual(executed, [('candidate', supplement.EXACT)])
            self.assertFalse(result['complete'])
            self.assertTrue(result['collection_finished'])
            self.assertFalse(result['arms']['parent']['tests'][0]['executed'])
            self.assertEqual(result['arms']['parent']['tests'][0]['status'], 'blocked')
            self.assertTrue(result['arms']['candidate']['complete'])
            self.assertEqual(result['new_protocol_cases'], 0)
            self.assertEqual(result['new_layout_observations'], 0)
            self.assertEqual(result['original_run_status'], 'failed')

    def test_inheritance_rejects_production_change(self):
        plan = json.loads((gate.HERE/'supplement-pair.json').read_text())
        evidence = json.loads((gate.HERE/'inherited-evidence.json').read_text())
        with patch.object(gate, 'verify_source_pair'), patch.object(gate, 'git', return_value='src/changed.rs'):
            with self.assertRaisesRegex(ValueError, 'changed non-oracle source'):
                supplement.verify_inheritance(plan, evidence)


if __name__ == '__main__':
    unittest.main()
