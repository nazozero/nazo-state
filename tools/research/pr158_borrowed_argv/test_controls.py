"""Small parser and failure-retention controls; no Rust or service execution."""
from contextlib import contextmanager
import copy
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
            with self.assertRaisesRegex(RuntimeError, 'synthetic protocol failure'):
                protocol.run_matrix(Path('/unused/service'), output, observations, running, recording)
            rows = json.loads(output.read_text())
            self.assertEqual(len(rows), 2)
            self.assertTrue(rows[0]['passed'] and rows[0]['complete'])
            self.assertFalse(rows[1]['passed'] or rows[1]['complete'])
            for row in rows:
                self.assertEqual(Path(row['server_log']).read_text(), 'original synthetic server log\n')
                self.assertEqual(row['raw'], [{'fixture': 'raw request and reply'}])
            self.assertIn('synthetic protocol failure', (Path(rows[1]['directory'])/'failure.txt').read_text())


if __name__ == '__main__':
    unittest.main()
