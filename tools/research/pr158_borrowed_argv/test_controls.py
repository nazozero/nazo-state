"""Small parser and failure-retention controls; no Rust or service execution."""
from contextlib import contextmanager, redirect_stdout
import copy
import io
import json
from pathlib import Path
import tempfile
import unittest
import os
import sys
from unittest.mock import patch

import protocol
import run_gate


class Controls(unittest.TestCase):
    def test_failed_exact_process_does_not_hide_the_next_layout_observation(self):
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            pending = run_gate.pending_tests('minimal', 'parent')
            data = dict(tests=[pending[0], pending[3]], layouts=[])
            failures = []
            fixture = dict(kind='spans', pointer_bits=64, args_bytes=32, args_align=8,
                           option_bytes=32, iterator_bytes=32, iterator_align=8)

            def runner(argv, source, env, output, label, timeout):
                failed = argv[1] == run_gate.COMMON[0]
                (output/(label+'.stdout')).write_text(
                    'test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n'
                    if failed else 'ARGV_LAYOUT '+json.dumps(fixture)+'\n'
                    'test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n')
                (output/(label+'.stderr')).write_text('synthetic failure\n' if failed else '')
                run_gate.checkpoint(output/(label+'.process.json'), dict(pid=123, exit=101 if failed else 0))
                if failed:
                    raise RuntimeError('synthetic independent test failure')
                return output/(label+'.stdout')

            run_gate.exercise_tests(data, 'parent', '/synthetic/elf', directory, {}, directory,
                                    lambda: run_gate.checkpoint(directory/'checkpoint.json', data), failures, runner)
            self.assertEqual([row['status'] for row in data['tests']], ['failed', 'passed'])
            self.assertEqual([row['process_exit'] for row in data['tests']], [101, 0])
            self.assertEqual(data['layouts'], [fixture])
            self.assertEqual(len(failures), 1)
            self.assertEqual(json.loads((directory/'checkpoint.json').read_text())['tests'][0]['status'], 'failed')

    def test_first_arm_build_failure_does_not_skip_other_arm_and_final_exit_fails(self):
        built = []
        plan = json.loads((run_gate.HERE/'pair.json').read_text())
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            output = root/'output'

            def runner(argv, directory, env, destination, label, timeout=1500):
                path = destination/(label+'.stdout')
                text = ''
                if label == 'toolchain':
                    text = 'release: 1.100.0\n'
                elif label == 'checkout':
                    Path(argv[-2]).mkdir()
                elif label == 'roster':
                    text = '\n'.join(name+': test' for name in run_gate.selected_tests('minimal', 'candidate'))
                path.write_text(text)
                return path

            def build(source, target, directory, env, flags, features, profile, unit_test):
                arm = 'parent' if source.name.endswith('-parent-source') else 'candidate'
                built.append(arm)
                if arm == 'parent':
                    raise RuntimeError('synthetic first-arm build failure')
                return dict(artifact=dict(features=[]), binary=dict(path='/synthetic/elf')), []

            def exercises(data, arm, executable, source, env, directory, save, failures):
                for row in data['tests']:
                    row.update(status='passed', complete=True, passed=True, executed=True, execution_finished=True, rust_passed=True)
                data['layouts'] = [dict(kind=kind, pointer_bits=64, args_bytes=32, args_align=8,
                                        option_bytes=32, iterator_bytes=32, iterator_align=8)
                                   for kind in ('spans', 'borrowed')]
                save()

            with patch.object(sys, 'argv', ['run_gate.py', '--features', 'minimal', '--profile', 'debug', '--output', str(output)]), \
                 patch.object(run_gate, 'verify_source_pair'), \
                 patch.object(run_gate, 'git', return_value='synthetic-tool-identity'), \
                 patch.object(run_gate, 'run', side_effect=runner), \
                 patch.object(run_gate, 'build_identity', side_effect=build), \
                 patch.object(run_gate, 'exercise_tests', side_effect=exercises), \
                 patch.object(run_gate.subprocess, 'check_output', return_value=b''), \
                 redirect_stdout(io.StringIO()):
                with self.assertRaisesRegex(RuntimeError, 'independent gate failures'):
                    run_gate.main()
            result = json.loads((output/'result.json').read_text())
            self.assertEqual(built, ['parent', 'candidate'])
            self.assertFalse(result['complete'])
            self.assertTrue(result['collection_finished'])
            self.assertTrue(result['arms']['candidate']['complete'])
            self.assertEqual(result['arms']['parent']['failure_phase'], 'compile-unit-tests')
            self.assertTrue(all(row['status'] == 'blocked' and not row['executed']
                                for row in result['arms']['parent']['tests']))
            self.assertEqual(result['arms']['candidate']['sha'], plan['candidate'])
            self.assertEqual(len(result['arms']['candidate']['layouts']), 2)

    def test_exact_execution_rejects_zero_tests_ignored_and_duplicate_results(self):
        valid = 'test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 500 filtered out; finished in 0.01s\n'
        run_gate.exact_pass(valid)
        for invalid in [valid.replace('1 passed', '0 passed'), valid.replace('0 ignored', '1 ignored'),
                        valid.replace('0 failed', '1 failed'), valid+valid, '']:
            with self.assertRaises(ValueError):
                run_gate.exact_pass(invalid)

    def test_rosters_keep_common_and_new_constructor_oracles_distinct(self):
        self.assertEqual(len(run_gate.selected_tests('full', 'parent')), 10)
        self.assertEqual(len(run_gate.selected_tests('full', 'candidate')), 12)
        self.assertEqual(len(run_gate.selected_tests('minimal', 'parent')), 9)
        self.assertEqual(len(run_gate.selected_tests('minimal', 'candidate')), 10)
        self.assertNotIn(run_gate.BORROWED, run_gate.selected_tests('full', 'parent'))
        self.assertNotIn(run_gate.LUA, run_gate.selected_tests('minimal', 'candidate'))
        self.assertNotIn(run_gate.SEARCH, run_gate.selected_tests('minimal', 'candidate'))

    def test_layout_records_accept_actual_values_without_assuming_equality(self):
        fixture = dict(kind='spans', pointer_bits=64, args_bytes=32, args_align=8,
                       option_bytes=32, iterator_bytes=32, iterator_align=8)
        self.assertEqual(run_gate.layout_records('prefix ARGV_LAYOUT '+json.dumps(fixture)+'\n'), [fixture])
        larger = dict(fixture, args_bytes=40, option_bytes=48, iterator_bytes=40)
        self.assertEqual(run_gate.layout_records('ARGV_LAYOUT '+json.dumps(larger)+'\n'), [larger])
        for invalid in [dict(fixture, iterator_align=3), dict(fixture, args_bytes=False),
                        dict(fixture, option_bytes=16), dict(fixture, kind='fabricated')]:
            with self.assertRaises(ValueError):
                run_gate.layout_records('ARGV_LAYOUT '+json.dumps(invalid)+'\n')

    def test_case_parser_requires_every_real_mode_protocol_input_and_reopen(self):
        rows = ['ARGV_CASE queued '+mode+' RESP'+str(version)+' '+invocation+' '+
                ('runtime-recreated' if mode == 'Memory' else 'reopened')
                for mode in ('Memory', 'Write', 'Sync') for version in (2, 3)
                for invocation in ('Command', 'Request')]
        self.assertEqual(len(run_gate.case_records('\n'.join(rows), 'queued')), 12)
        for invalid in [rows[:-1], rows[:-1]+rows[:1], [row.replace('reopened', 'runtime-recreated') for row in rows]]:
            with self.assertRaises(ValueError):
                run_gate.case_records('\n'.join(invalid), 'queued')

    def test_environment_drops_inherited_profile_and_wrapper_overrides(self):
        with patch.dict(os.environ, {'CARGO_PROFILE_TEST_OPT_LEVEL':'3', 'CARGO_BUILD_TARGET':'unexpected',
                                     'RUSTFLAGS':'-C target-cpu=native', 'RUSTC_WRAPPER':'wrapper',
                                     'NAZO_EXPERIMENT':'altered'}, clear=False):
            actual = run_gate.environment(Path('/target'))
        for key in ('CARGO_PROFILE_TEST_OPT_LEVEL', 'CARGO_BUILD_TARGET', 'RUSTFLAGS', 'RUSTC_WRAPPER', 'NAZO_EXPERIMENT'):
            self.assertNotIn(key, actual)
        self.assertEqual(actual['CARGO_TARGET_DIR'], '/target')

    def test_failed_process_preserves_original_logs_and_exit_receipt(self):
        with tempfile.TemporaryDirectory() as temporary:
            output = Path(temporary)
            code = "import sys; print('original stdout', flush=True); print('original stderr', file=sys.stderr, flush=True); sys.exit(7)"
            with self.assertRaises(RuntimeError):
                run_gate.run([sys.executable, '-c', code], output, os.environ.copy(), output, 'failed', 10)
            self.assertEqual((output/'failed.stdout').read_text(), 'original stdout\n')
            self.assertEqual((output/'failed.stderr').read_text(), 'original stderr\n')
            receipt = json.loads((output/'failed.process.json').read_text())
            self.assertEqual(receipt['exit'], 7)
            self.assertFalse(receipt['complete'])
            self.assertIn('failed', receipt['error'])
            self.assertEqual(receipt['files']['failed.stdout']['sha256'], run_gate.sha(output/'failed.stdout'))

    def test_multiline_dependency_environment_precedes_actual_target(self):
        dependency = "Running `CARGO_PKG_DESCRIPTION='first line\nsecond line' /toolchain/rustc --crate-name dependency src/lib.rs`\n"
        target = 'Running `/toolchain/rustc --crate-name nazo_state_server --test -C embed-bitcode=no src/lib.rs`'
        self.assertEqual(len(run_gate.verify_compiler_profile(dependency+target, 'debug', unit_test=True)), 1)
        with self.assertRaises(ValueError):
            run_gate.verify_compiler_profile(dependency, 'debug', unit_test=True)
        with self.assertRaises(ValueError):
            run_gate.verify_compiler_profile(target.replace('src/lib.rs', "'unterminated"), 'debug', unit_test=True)

    def test_actual_optimized_compiler_flags_reject_drift(self):
        line = "Running `/toolchain/rustc --crate-name nazo_state_server --test -C opt-level=3 -C codegen-units=128 -C debug-assertions=off -C embed-bitcode=no src/lib.rs`"
        self.assertEqual(len(run_gate.verify_compiler_profile(line, 'optimized', unit_test=True)), 1)
        for changed in [line.replace('units=128', 'units=1'),
                        line.replace('opt-level=3', 'opt-level=0'),
                        line.replace('embed-bitcode=no', 'lto=thin'),
                        line.replace('embed-bitcode=no', 'debuginfo=1'),
                        line.replace('assertions=off', 'assertions=on'),
                        line.replace('--test ', '')]:
            with self.assertRaises(ValueError):
                run_gate.verify_compiler_profile(changed, 'optimized', unit_test=True)

    def test_debug_and_service_targets_are_distinguished(self):
        line = 'Running `/toolchain/rustc --crate-name nazo_state_server --test -C embed-bitcode=no src/lib.rs`'
        run_gate.verify_compiler_profile(line, 'debug', unit_test=True)
        with self.assertRaises(ValueError):
            run_gate.verify_compiler_profile(line, 'debug', unit_test=False)
        run_gate.verify_compiler_profile(line.replace('--test ', ''), 'debug', unit_test=False)

    def test_actual_cargo_artifact_profile_is_checked(self):
        artifact = {'profile': dict(opt_level='3', debuginfo=0, debug_assertions=False,
                                    overflow_checks=False, test=True)}
        run_gate.verify_artifact_profile(artifact, 'optimized', unit_test=True)
        for key, value in [('opt_level', '0'), ('debuginfo', 1), ('debug_assertions', True),
                           ('overflow_checks', True), ('test', False)]:
            changed = copy.deepcopy(artifact)
            changed['profile'][key] = value
            with self.assertRaises(ValueError):
                run_gate.verify_artifact_profile(changed, 'optimized', unit_test=True)

    def test_completed_rows_and_failed_server_log_survive_protocol_failure(self):
        @contextmanager
        def running(command, directory):
            (directory/'server.log').write_text('original synthetic server log\n')
            yield 12345

        @contextmanager
        def recording():
            yield [{'fixture': 'raw request and reply'}]

        def observations(port, version):
            if version == 3:
                raise RuntimeError('synthetic protocol failure')
            return {'fixture_passed': True}

        with tempfile.TemporaryDirectory() as temporary:
            output = Path(temporary)/'protocol.json'
            with redirect_stdout(io.StringIO()), self.assertRaisesRegex(RuntimeError, 'cases failed or were blocked'):
                protocol.run_matrix(Path('/unused/service'), output, observations, running, recording)
            rows = json.loads(output.read_text())
            self.assertEqual(len(rows), 6)
            self.assertTrue(rows[0]['passed'] and rows[0]['complete'])
            self.assertFalse(rows[1]['passed'] or rows[1]['complete'])
            self.assertEqual([row['status'] for row in rows], ['passed', 'failed']*3)
            self.assertTrue(all(row['remaining_observations'] == 'blocked_after_exception' for row in rows if row['status'] == 'failed'))
            for row in rows:
                self.assertEqual(Path(row['server_log']).read_text(), 'original synthetic server log\n')
                self.assertEqual(row['raw'], [{'fixture': 'raw request and reply'}])
            self.assertIn('synthetic protocol failure', (Path(rows[1]['directory'])/'failure.txt').read_text())

    def test_protocol_start_failure_blocks_that_stateful_case_only(self):
        observed = []

        @contextmanager
        def running(command, directory):
            (directory/'server.log').write_text('original synthetic startup log\n')
            if directory.name == 'memory-resp2':
                raise OSError('synthetic precondition failure')
            yield 12345

        @contextmanager
        def recording():
            yield []

        def observations(port, version):
            observed.append((port, version))
            return dict(fixture=True)

        with tempfile.TemporaryDirectory() as temporary:
            output = Path(temporary)/'protocol.json'
            with redirect_stdout(io.StringIO()), self.assertRaises(RuntimeError):
                protocol.run_matrix(Path('/unused/service'), output, observations, running, recording)
            rows = json.loads(output.read_text())
            self.assertEqual(len(rows), 6)
            self.assertEqual(rows[0]['status'], 'blocked')
            self.assertFalse(rows[0]['observations_started'])
            self.assertEqual(rows[0]['failure_phase'], 'server-start')
            self.assertEqual(len(observed), 5)
            self.assertTrue(all(row['status'] == 'passed' for row in rows[1:]))


if __name__ == '__main__':
    unittest.main()
