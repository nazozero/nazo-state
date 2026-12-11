import copy
import hashlib
import json
from pathlib import Path
import tempfile
import unittest

import demand_source as source


class NativeSourceControls(unittest.TestCase):
    def argv(self, extra=None):
        return ['rustc', '--crate-name', 'fixture', '-C', 'opt-level=3', '-C', 'debuginfo=1',
            '-C', 'codegen-units=1'] + (extra or [])

    def test_native_final_requires_actual_thin(self):
        source.native_codegen(self.argv(['-Clto=thin']), final_link=True)
        for tail in [[], ['-Clto=off'], ['-Clto=thin', '-Clto=off'], ['-Ccodegen-units=128']]:
            with self.subTest(tail=tail), self.assertRaises(source.InvalidEvidence):
                source.native_codegen(self.argv(tail), final_link=True)

    def test_deferred_library_lto_is_not_false_failure(self):
        for tail in [[], ['-Clinker-plugin-lto'], ['-Clto=thin']]:
            source.native_codegen(self.argv(tail), final_link=False)
        for tail in [['-Cembed-bitcode=no'], ['-Clto=off'], ['-Cembed-bitcode=false']]:
            with self.assertRaises(source.InvalidEvidence):
                source.native_codegen(self.argv(tail), final_link=False)

    def test_original_order_resolves_effective_codegen(self):
        opts, order = source.rustc_codegen(['rustc', '-Clto=off', '-C', 'lto=thin'])
        self.assertEqual(opts, {'lto': 'thin'})
        self.assertEqual(order, [['lto', 'off'], ['lto', 'thin']])
        with self.assertRaises(source.InvalidEvidence):
            source.rustc_codegen(['rustc', '-C'])

    def test_cargo_requires_unique_final_success(self):
        artifact = json.dumps({'reason': 'compiler-artifact', 'target': {'name': 'fixture'}}).encode() + b'\n'
        finish = b'{"reason":"build-finished","success":true}\n'
        good = b'[fixture v1.2.3] genuine build output\n  ' + artifact + finish
        parsed = source.cargo_messages(good)
        self.assertEqual(parsed['raw_json_messages'], 2)
        self.assertEqual(parsed['build_script_prefix_lines'], 1)
        for bad in [artifact, good + finish, good + artifact, good.replace(b'true', b'false'), good + b'unknown\n']:
            with self.assertRaises(source.InvalidEvidence):
                source.cargo_messages(bad)

    def test_nonobject_and_malformed_cargo_json_are_not_ignored(self):
        for raw in [b'{not json}\n', b'{"message":"missing reason"}\n', b'[]\n']:
            with self.assertRaises(ValueError):
                source.cargo_messages(raw)

    def test_runtime_library_matches_actual_extra_filename(self):
        row = {'target': {'name': 'fixture', 'kind': ['lib']}}
        a = {'argv': self.argv(['--crate-type', 'lib', '-Cextra-filename=-a']), 'cwd': '/native'}
        b = {'argv': self.argv(['--crate-type', 'lib', '-Cextra-filename=-b']), 'cwd': '/native'}
        result = source.match_invocation(row, [a, b], library_path='/target/libfixture-a.rlib')
        self.assertEqual(result['argv'], a['argv'])
        for inputs in [[b], [a, copy.deepcopy(a)]]:
            with self.assertRaises(source.InvalidEvidence):
                source.match_invocation(row, inputs, library_path='/target/libfixture-a.rlib')

    def test_test_and_nontest_rustc_are_distinguished(self):
        row = {'target': {'name': 'fixture', 'kind': ['test']}}
        ordinary = {'argv': self.argv(['--crate-type', 'lib'])}
        test = {'argv': self.argv(['--test', '-Clto=thin'])}
        self.assertEqual(source.match_invocation(row, [ordinary, test])['argv'], test['argv'])

    def test_measured_elf_and_rlib_bytes_are_rehashed(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp); evidence = source.Evidence(root)
            for name, data, kind in [('server', b'\x7fELFfixture', 'elf'), ('runtime.rlib', b'!<arch>\nfixture', 'rlib')]:
                (root / name).write_bytes(data)
                expected = {'bytes': len(data), 'sha256': hashlib.sha256(data).hexdigest()}
                self.assertTrue(source.retained_body(evidence, name, expected, kind=kind)['body_rehashed'])
                (root / name).write_bytes(data + b'changed')
                with self.assertRaises(source.InvalidEvidence):
                    source.retained_body(evidence, name, expected, kind=kind)

    def test_file_ref_rejects_changed_bytes_escaping_path_and_symlink(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp); evidence = source.Evidence(root)
            (root / 'body').write_bytes(b'raw')
            expected = {'path': 'body', **source.file_identity(root / 'body')}
            self.assertEqual(evidence.ref(expected)[0], root / 'body')
            for name in ['../body', '/body', 'a\\b', './body']:
                with self.assertRaises(source.InvalidEvidence):
                    evidence.ref({**expected, 'path': name})
            (root / 'link').symlink_to(root / 'body')
            with self.assertRaises(source.InvalidEvidence):
                evidence.ref({**expected, 'path': 'link'})
            (root / 'body').write_bytes(b'changed')
            with self.assertRaises(source.InvalidEvidence):
                evidence.ref(expected)


if __name__ == '__main__':
    unittest.main()
