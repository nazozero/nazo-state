"""Small local fixtures exercise only the independent evidence reader."""
import copy
import hashlib
import importlib.util
from pathlib import Path
import tempfile
import unittest
import zipfile


def module(name):
    spec = importlib.util.spec_from_file_location(name, Path(__file__).with_name(name + '.py'))
    result = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(result)
    return result


audit = module('on_demand')
fetch = module('fetch_artifact')


class EvidenceControls(unittest.TestCase):
    def test_named_pass_and_named_failure(self):
        name = audit.STOP
        passed = f'running 1 test\ntest {name} ... ok\ntest result: ok. 1 passed; 0 failed; 0 ignored; 42 filtered out; finished in 0.00s\n'
        failed = f'running 1 test\ntest {name} ... FAILED\ntest result: FAILED. 0 passed; 1 failed; 0 ignored; 42 filtered out; finished in 0.00s\n'
        self.assertTrue(audit.libtest(passed, name, True))
        self.assertTrue(audit.libtest(failed, name, False))
        for changed in [passed.replace(name, 'another'), passed.replace('running 1', 'running 0'),
                        passed + passed, passed.replace(' ... ok', ' ... ignored'), failed]:
            with self.subTest(changed=changed[:80]):
                self.assertFalse(audit.libtest(changed, name, True))

    def test_native_lto_forms_are_kept_distinct(self):
        flags, features = audit.codegen(['rustc', '-C', 'opt-level=3', '-Ccodegen-units=1',
            '-C', 'linker-plugin-lto', '-C', 'debuginfo=1', '--cfg', 'feature="lua"'])
        self.assertEqual(flags, {'opt-level': '3', 'codegen-units': '1', 'linker-plugin-lto': '', 'debuginfo': '1'})
        self.assertEqual(features, ['lua'])
        self.assertNotIn('lto', flags)

    def test_frozen_run_artifact_binding(self):
        case = fetch.CASES['on-demand']
        run = {'id': case['run_id'], 'head_sha': case['head_sha'], 'head_branch': case['head_branch'],
            'status': 'completed', 'conclusion': 'success', 'repository': {'full_name': fetch.REPOSITORY}}
        artifact = {'id': case['artifact_id'], 'name': case['artifact_name'], 'size_in_bytes': case['archive_bytes'],
            'expired': False, 'digest': 'sha256:' + case['archive_sha256'],
            'workflow_run': {'id': case['run_id'], 'head_sha': case['head_sha']}}
        fetch.validate_metadata(case, run, artifact)
        for key, value in [('head_sha', '0' * 40), ('conclusion', 'failure'), ('id', 1)]:
            changed = copy.deepcopy(run); changed[key] = value
            with self.subTest(run_key=key), self.assertRaises(ValueError):
                fetch.validate_metadata(case, changed, artifact)
        for key, value in [('id', 1), ('name', 'other'), ('size_in_bytes', 1), ('digest', 'sha256:' + '0' * 64), ('expired', True)]:
            changed = copy.deepcopy(artifact); changed[key] = value
            with self.subTest(artifact_key=key), self.assertRaises(ValueError):
                fetch.validate_metadata(case, run, changed)

    def test_original_bytes_are_hashed(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / 'fixture'; path.write_bytes(b'original bytes\x00')
            expected = {'archive_bytes': 15, 'archive_sha256': hashlib.sha256(path.read_bytes()).hexdigest()}
            self.assertEqual(fetch.archive_identity(path, expected), expected)
            path.write_bytes(b'original bytes\x01')
            with self.assertRaises(ValueError):
                fetch.archive_identity(path, expected)

    def test_regular_archive_preserves_bytes_and_rejects_escape(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / 'fixture.zip'
            with zipfile.ZipFile(path, 'w') as stream:
                stream.writestr('evidence/raw.bin', b'\x00\xffunchanged')
            info = fetch.extract_evidence(path, Path(tmp) / 'good')
            self.assertEqual(info['archive_members'], 1)
            self.assertEqual((Path(tmp) / 'good/evidence/raw.bin').read_bytes(), b'\x00\xffunchanged')
            with zipfile.ZipFile(path, 'w') as stream:
                stream.writestr('../escape', b'no')
            with self.assertRaises(ValueError):
                fetch.extract_evidence(path, Path(tmp) / 'bad')


if __name__ == '__main__':
    unittest.main()
