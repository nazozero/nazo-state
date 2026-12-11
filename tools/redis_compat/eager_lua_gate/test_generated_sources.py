"""Small offline controls for the generated-source evidence boundary."""
import json
from pathlib import Path
import tempfile
import unittest

from run_gates import GENERATED_COMMAND_FILES, MIXED_EMBEDDED, retain_generated_sources, tests_for


class GeneratedSources(unittest.TestCase):
    def fixture(self, root, relative):
        root = Path(root)
        target, output = root / 'target', root / 'evidence'
        directory = target / relative
        directory.mkdir(parents=True)
        (output / 'metadata').mkdir(parents=True)
        (output / 'build').mkdir()
        package = 'path+file:///source/crates/nazo-state-server#0.1.0'
        (output / 'metadata/stdout').write_text(json.dumps({'packages': [{'id': package, 'name': 'nazo-state-server'}]}))
        (output / 'build/stdout').write_text(json.dumps({'reason': 'build-script-executed', 'package_id': package, 'out_dir': str(directory)}) + '\n')
        for name in GENERATED_COMMAND_FILES:
            (directory / name).write_text(name + '\n')
        return output, target, directory

    def test_modern_and_legacy_out_dirs_are_taken_from_actual_messages(self):
        for relative in ['debug/build/nazo-state-server/hash/out', 'debug/build/nazo-state-server-hash/out']:
            with self.subTest(relative=relative), tempfile.TemporaryDirectory() as temporary:
                output, target, directory = self.fixture(temporary, relative)
                result, out_dirs = retain_generated_sources(output, target, True)
                self.assertEqual(len(result), 3)
                self.assertEqual(out_dirs, [str(directory)])
                for name in result:
                    self.assertEqual((output / 'generated-source' / name).read_bytes(), (target / name).read_bytes())

    def test_missing_required_generated_file_rejects_a_successful_gate(self):
        with tempfile.TemporaryDirectory() as temporary:
            output, target, directory = self.fixture(temporary, 'debug/build/nazo-state-server/hash/out')
            (directory / 'command_metadata.rs').unlink()
            with self.assertRaisesRegex(RuntimeError, 'missing generated command sources'):
                retain_generated_sources(output, target, True)

    def test_missing_out_dir_rejects_a_successful_gate_but_keeps_original_failure(self):
        with tempfile.TemporaryDirectory() as temporary:
            output, target, _ = self.fixture(temporary, 'debug/build/nazo-state-server/hash/out')
            (output / 'build/stdout').write_text('')
            with self.assertRaisesRegex(RuntimeError, 'no actual server build-script OUT_DIR'):
                retain_generated_sources(output, target, True)
            self.assertEqual(retain_generated_sources(output, target, False), ({}, []))

    def test_out_dir_outside_isolated_target_is_rejected(self):
        with tempfile.TemporaryDirectory() as temporary:
            output, target, _ = self.fixture(temporary, 'debug/build/nazo-state-server/hash/out')
            item = json.loads((output / 'build/stdout').read_text())
            item['out_dir'] = str(output)
            (output / 'build/stdout').write_text(json.dumps(item))
            with self.assertRaises(ValueError):
                retain_generated_sources(output, target, True)

    def test_follow_up_only_selects_the_three_mixed_names(self):
        for lua in [False, True]:
            self.assertEqual(tests_for(lua, 'mixed-embedded'), {'nazo_state_server': MIXED_EMBEDDED})
        self.assertEqual(sum(map(len, tests_for(False).values())), 12)
        self.assertEqual(sum(map(len, tests_for(True).values())), 16)


if __name__ == '__main__':
    unittest.main()
