"""Small parser and failure-retention controls; no Rust or service execution."""
from contextlib import contextmanager
import copy
import json
from pathlib import Path
import tempfile
import unittest

import protocol
import run_gate


class Controls(unittest.TestCase):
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
