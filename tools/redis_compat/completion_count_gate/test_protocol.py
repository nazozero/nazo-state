"""Offline controls for exact execution and preserved helper identity."""
from pathlib import Path
import shutil
import tempfile
import unittest

from run import check_common_provenance, exact_test_passed


class ExactExecution(unittest.TestCase):
    def setUp(self):
        self.name = 'normal_public_oracle'
        self.ok = {'exit_code': 0, 'timed_out': False}
        self.stdout = ('running 1 test\ntest normal_public_oracle ... ok\n'
                       'test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 9 filtered out; finished in 0.01s\n')

    def test_one_exact_named_execution_is_accepted(self):
        self.assertTrue(exact_test_passed(self.name, self.ok, self.stdout))

    def test_zero_match_wrong_name_ignored_duplicate_or_mixed_result_is_rejected(self):
        texts = [
            self.stdout.replace('normal_public_oracle', 'another_oracle'),
            self.stdout.replace('1 passed', '0 passed'),
            self.stdout.replace('... ok', '... ignored').replace('1 passed; 0 failed; 0 ignored', '0 passed; 0 failed; 1 ignored'),
            self.stdout + 'test normal_public_oracle ... ok\n',
            self.stdout + 'test another_oracle ... FAILED\n',
            self.stdout + 'test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 9 filtered out; finished in 0.01s\n',
            self.stdout + 'test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 9 filtered out; finished in 0.01s\n',
            self.stdout.replace('running 1 test', 'running 0 tests'),
        ]
        for text in texts:
            with self.subTest(text=text):
                self.assertFalse(exact_test_passed(self.name, self.ok, text))

    def test_failed_exit_or_deadline_cannot_be_hidden_by_success_text(self):
        self.assertFalse(exact_test_passed(self.name, {'exit_code': 101, 'timed_out': False}, self.stdout))
        self.assertFalse(exact_test_passed(self.name, {'exit_code': 0, 'timed_out': True}, self.stdout))


class CopiedHelpers(unittest.TestCase):
    def test_actual_helpers_match_the_recorded_audited_function_bytes(self):
        record = check_common_provenance(Path(__file__).resolve().parent)
        self.assertEqual(len(record['copied_functions']), 9)

    def test_a_changed_helper_body_is_rejected(self):
        source = Path(__file__).resolve().parent
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            for name in ('common.py', 'common-provenance.json'):
                shutil.copyfile(source / name, directory / name)
            path = directory / 'common.py'
            path.write_text(path.read_text().replace("CARGO_BUILD_JOBS='2'", "CARGO_BUILD_JOBS='4'"))
            with self.assertRaisesRegex(RuntimeError, 'audited common function changed: environment'):
                check_common_provenance(directory)


if __name__ == '__main__':
    unittest.main()
