"""No product execution: controls for the independent completion evidence reader."""
import copy
import hashlib
import importlib.util
import json
from pathlib import Path
import tempfile
import unittest

spec = importlib.util.spec_from_file_location('completion', Path(__file__).with_name('completion.py'))
audit = importlib.util.module_from_spec(spec)
spec.loader.exec_module(audit)


class CompletionControls(unittest.TestCase):
    def test_actual_process_selection(self):
        self.assertEqual(audit.executable(['taskset', '-c', '0,1,2', '/parent/server', 'address']), '/parent/server')
        self.assertEqual(audit.executable(['/parent/driver', '--path', 'embedded']), '/parent/driver')
        for invalid in [[], None, ['taskset', '-p', '3', '/other']]:
            with self.subTest(invalid=invalid), self.assertRaises(ValueError):
                audit.executable(invalid)

    def test_owned_close_requires_every_observed_boundary(self):
        row = {'command': ['taskset', '-c', '0,1,2', '/parent/server'], 'status': 'closed',
            'normal_shutdown': True, 'shutdown_eof': True, 'shutdown_reply_hex': '', 'exit_code': 0,
            'exit_before_shutdown': None, 'ping_reply_hex': b'+PONG\r\n'.hex(),
            'shutdown_request_hex': b'*2\r\n$8\r\nSHUTDOWN\r\n$3\r\nNOW\r\n'.hex()}
        self.assertTrue(audit.normal_server(row, '/parent/server'))
        for key, value in [('status', 'killed'), ('normal_shutdown', False), ('shutdown_eof', False),
                           ('exit_code', 1), ('exit_code', False), ('exit_before_shutdown', 0),
                           ('shutdown_reply_hex', '2b4f4b0d0a'), ('ping_reply_hex', '')]:
            changed = copy.deepcopy(row); changed[key] = value
            with self.subTest(key=key, value=value):
                self.assertFalse(audit.normal_server(changed, '/parent/server'))
        self.assertFalse(audit.normal_server(row, '/candidate/server'))

    def test_recovered_get_uses_exact_bulk_bytes(self):
        self.assertEqual(audit.bulk(b'5669'), b'$4\r\n5669\r\n')
        self.assertEqual(audit.bulk(b'\x00\xff'), b'$2\r\n\x00\xff\r\n')
        self.assertNotEqual(audit.bulk(b'5669'), b':5669\r\n')

    def test_streaming_rows_and_immutable_byte_hash(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            payload = b'{"cell":0,"command":["/parent/driver"]}\n{"cell":1,"command":["/parent/driver"]}\n'
            (root / 'rows.jsonl').write_bytes(payload)
            with audit.EvidenceDirectory(root) as evidence:
                rows = evidence.rows('rows.jsonl')
                self.assertEqual(next(rows)['cell'], 0)
                self.assertEqual(next(rows)['cell'], 1)
                with self.assertRaises(StopIteration):
                    next(rows)
                with self.assertRaises(ValueError):
                    evidence.path('../other')
            self.assertEqual(audit.file_sha(root / 'rows.jsonl'), hashlib.sha256(payload).hexdigest())
            (root / 'rows.jsonl').write_bytes(payload + b'not JSON\n')
            with audit.EvidenceDirectory(root) as evidence, self.assertRaises(json.JSONDecodeError):
                list(evidence.rows('rows.jsonl'))

    def test_original_completion_codegen_is_distinct_from_native_thin_lto(self):
        flags, features = audit.codegen(['rustc', '-C', 'opt-level=3', '-C', 'lto=off', '-Ccodegen-units=128',
            '--cfg', 'feature="default"', '--cfg', 'feature="timeseries"'])
        self.assertEqual(flags, {'opt-level': '3', 'lto': 'off', 'codegen-units': '128'})
        self.assertEqual(features, ['default', 'timeseries'])


if __name__ == '__main__':
    unittest.main()
