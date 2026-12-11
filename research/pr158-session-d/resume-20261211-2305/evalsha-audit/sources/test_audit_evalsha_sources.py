"""Small adversarial controls for the independent wire/codegen evidence parser."""
import unittest

from audit_evalsha_sources import parse_resp, rust_flags


class ResponseControls(unittest.TestCase):
    def test_binary_bulk_is_byte_exact(self):
        raw = b'\x00\xff\r\n\x7f\x80\x01\xfe'
        self.assertEqual(parse_resp(b'$8\r\n' + raw + b'\r\n'), raw)

    def test_nested_ack_keeps_integer_types(self):
        self.assertEqual(parse_resp(b'*3\r\n:391243\r\n:34\r\n$2\r\n\x00\xff\r\n'), [391243, 34, b'\x00\xff'])

    def test_resp3_info_verbatim_keeps_format(self):
        self.assertEqual(parse_resp(b'=7\r\ntxt:abc\r\n'), ('verbatim', b'txt', b'abc'))

    def test_resp3_hello_map_keeps_proto_integer(self):
        self.assertEqual(parse_resp(b'%1\r\n$5\r\nproto\r\n:3\r\n'), {b'proto': 3})

    def test_errors_are_not_success_values(self):
        self.assertEqual(parse_resp(b'-NOSCRIPT missing\r\n'), ('error', b'NOSCRIPT missing'))
        self.assertNotEqual(parse_resp(b'$16\r\nNOSCRIPT missing\r\n'), ('error', b'NOSCRIPT missing'))

    def test_rejects_trailing_second_reply(self):
        with self.assertRaises(AssertionError):
            parse_resp(b':1\r\n:2\r\n')

    def test_rejects_truncated_bulk(self):
        with self.assertRaises(AssertionError):
            parse_resp(b'$3\r\nab\r\n')

    def test_rejects_bad_crlf(self):
        with self.assertRaises(AssertionError):
            parse_resp(b'+OK\n')

    def test_rejects_negative_nonnull_bulk_length(self):
        with self.assertRaises(AssertionError):
            parse_resp(b'$-2\r\n')

    def test_rejects_duplicate_map_keys(self):
        with self.assertRaises(AssertionError):
            parse_resp(b'%2\r\n$1\r\nx\r\n:2\r\n$1\r\nx\r\n:3\r\n')

    def test_rejects_invalid_verbatim_prefix(self):
        with self.assertRaises(AssertionError):
            parse_resp(b'=7\r\ntxtXabc\r\n')

    def test_rejects_oversized_unread_body(self):
        with self.assertRaises(AssertionError):
            parse_resp(b'$16777217\r\n')

    def test_rejects_excessive_nesting(self):
        with self.assertRaises(AssertionError):
            parse_resp(b'*1\r\n' * 34 + b':1\r\n')


class CompilerControls(unittest.TestCase):
    def test_runtime_paths_flags_and_bare_sysroot_extern(self):
        flags = rust_flags(['rustc', '--crate-name', 'nazo_state_server', '-C', 'opt-level=3',
            '-Ccodegen-units=128', '-C', 'lto=off', '--cfg', 'feature="default"',
            '--extern', 'proc_macro', '--extern', 'nazo_state=/frozen/libnazo_state.rlib'])
        self.assertEqual(flags['crate_name'], 'nazo_state_server')
        self.assertEqual(flags['codegen'], {'opt-level': '3', 'codegen-units': '128', 'lto': 'off'})
        self.assertEqual(flags['features'], ['default'])
        self.assertIsNone(flags['externs']['proc_macro'])
        self.assertEqual(flags['externs']['nazo_state'], '/frozen/libnazo_state.rlib')

    def test_absent_flag_is_not_fabricated(self):
        self.assertEqual(rust_flags(['rustc', '--crate-name', 'x'])['codegen'], {})


if __name__ == '__main__':
    unittest.main()
