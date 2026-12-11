"""Small positive/negative fixtures for source-side evidence binding only."""
import copy
import hashlib
import importlib.util
import json
from pathlib import Path
import tempfile
import unittest

spec = importlib.util.spec_from_file_location('cache_source', Path(__file__).with_name('cache_source.py'))
audit = importlib.util.module_from_spec(spec)
spec.loader.exec_module(audit)


class CacheSourceControls(unittest.TestCase):
    def test_complete_and_inconclusive_are_both_real_outcomes(self):
        complete = {'status': 'complete', 'cache_aa_gate': {'ab_allowed': True},
            'cache_ab_started': True, 'panel_order': ['cache-aa', 'cache-ab']}
        inconclusive = {'status': 'inconclusive', 'cache_aa_gate': {'ab_allowed': False},
            'cache_ab_started': False, 'panel_order': ['cache-aa']}
        self.assertEqual(audit.panels_for(complete, True, True), ['AA', 'AB'])
        self.assertEqual(audit.panels_for(inconclusive, True, False), ['AA'])
        for manifest, aa, ab in [(complete, True, False), (inconclusive, True, True), (inconclusive, False, False)]:
            with self.subTest(manifest=manifest), self.assertRaises(ValueError):
                audit.panels_for(manifest, aa, ab)
        changed = copy.deepcopy(inconclusive); changed['cache_aa_gate']['ab_allowed'] = True
        with self.assertRaises(ValueError):
            audit.panels_for(changed, True, False)

    def test_cargo_needs_successful_last_json_and_no_unrecognized_lines(self):
        artifact = {'reason': 'compiler-artifact', 'target': {'name': 'fixture'}}
        terminal = {'reason': 'build-finished', 'success': True}
        raw = b'[fixture v1.2.3] build-script output\n' + json.dumps(artifact).encode() + b'\n' + json.dumps(terminal).encode() + b'\n'
        self.assertEqual(audit.cargo_rows(raw), [artifact])
        for invalid in [raw + json.dumps(artifact).encode(), raw.replace(b'true', b'false'), raw + b'unrecognized\n', raw + json.dumps(terminal).encode()]:
            with self.subTest(invalid=invalid[-80:]), self.assertRaises(ValueError):
                audit.cargo_rows(invalid)

    def test_profile_is_original_O3_off_128(self):
        self.assertTrue(audit.codegen_ok({'opt-level': '3', 'lto': 'off', 'codegen-units': '128'}))
        self.assertFalse(audit.codegen_ok({'opt-level': '3', 'lto': 'thin', 'codegen-units': '1', 'debuginfo': '1'}))
        self.assertTrue(audit.profile_ok({'opt_level': '3', 'debuginfo': 0, 'debug_assertions': False, 'overflow_checks': False}))

    def test_unique_command_options(self):
        self.assertEqual(audit.flag(['driver', '--mode', 'sync'], '--mode'), 'sync')
        for command in [['driver'], ['driver', '--mode', 'sync', '--mode', 'write']]:
            with self.assertRaises(ValueError):
                audit.flag(command, '--mode')

    def test_actual_stdout_must_equal_every_summarized_field(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp); folder = root / 'cell'; folder.mkdir()
            original = {'status': 'ok', 'phases': [{'name': 'measure', 'kinds': {'eval': {'histogram_ns': [[101, 3], [202, 4]]}}}], 'final_value': '7'}
            (folder / 'driver.stdout').write_text(json.dumps(original) + '\n')
            (folder / 'driver.stderr').write_bytes(b'progress\n')
            command = {'exit_code': 0, 'command': ['taskset', '-c', '3', '/parent/driver']}
            for name in ['driver.stdout', 'driver.stderr']:
                data = (folder / name).read_bytes(); command[name] = {'bytes': len(data), 'sha256': hashlib.sha256(data).hexdigest()}
            (folder / 'command.json').write_text(json.dumps(command))
            failures = []
            def check(ok, label):
                if not ok:
                    failures.append(label)
            with audit.EvidenceDirectory(root) as evidence:
                argv, proof = audit.bind_output(evidence, 'cell', original, '/parent/driver', check, 'positive')
                self.assertFalse(failures)
                self.assertEqual(argv, command['command'])
                self.assertEqual(proof['driver.stdout'], command['driver.stdout'])
                changed = copy.deepcopy(original); changed['phases'][0]['kinds']['eval']['histogram_ns'][0][1] = 4
                audit.bind_output(evidence, 'cell', changed, '/parent/driver', check, 'altered-row')
                self.assertTrue(any('differs from actual driver.stdout' in value for value in failures))
                failures.clear()
                audit.bind_output(evidence, 'cell', original, '/candidate/driver', check, 'wrong-binary')
                self.assertTrue(any('ELF path differs' in value for value in failures))
                failures.clear()
                (folder / 'driver.stderr').write_bytes(b'mutated progress\n')
                audit.bind_output(evidence, 'cell', original, '/parent/driver', check, 'mutated-raw')
                self.assertTrue(any('hash/bytes differ: driver.stderr' in value for value in failures))


if __name__ == '__main__':
    unittest.main()
