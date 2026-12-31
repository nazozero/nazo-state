"""Offline checks for compatibility reports and command-line contracts."""
from contextlib import redirect_stderr
import io
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

from capability_support import capability_report
from compat_support import module_parser, record_group
from wire import frame


class CompatibilitySupportTests(unittest.TestCase):
    def test_frame_preserves_binary_payloads_and_their_observations(self):
        observed = []
        args = ("SET", "名", b"\0\r\n\xff", 12)
        expected = b"*4\r\n$3\r\nSET\r\n$3\r\n\xe5\x90\x8d\r\n$4\r\n\0\r\n\xff\r\n$2\r\n12\r\n"
        self.assertEqual(frame(args, observed), expected)
        self.assertEqual(frame(args), expected)
        self.assertEqual(observed, ["534554", "e5908d", "000d0aff", "3132"])

    def test_group_comparison_counts_rows_and_rejects_truncated_inputs(self):
        output = io.StringIO()
        summary = dict(checks=0, differences=0)
        record_group(summary, output, 'write', 3, 'source', [1, 2], [1, 3])
        self.assertEqual(summary, dict(checks=2, differences=1))
        self.assertEqual(json.loads(output.getvalue()), dict(
            implementation='write', protocol=3, group='source', observations=[1, 3],
            differences=[dict(reference=2, candidate=3)]))
        for expected, observed in (([1], []), ([], [1])):
            with self.assertRaises(ValueError):
                record_group(summary, output, 'sync', 2, 'target', expected, observed)
        self.assertEqual(summary, dict(checks=2, differences=1))
        self.assertEqual(len(output.getvalue().splitlines()), 1)

    def test_reference_only_and_required_candidate_arguments_remain_distinct(self):
        args = ['--redis-server', 'reference', '--modules', 'mods', '--output', 'rows']
        optional = module_parser(server_type=str).parse_args(args)
        self.assertEqual(optional.redis_server, 'reference')
        self.assertIsNone(optional.nazo_server)
        required = module_parser(require_nazo=True)
        with redirect_stderr(io.StringIO()), self.assertRaises(SystemExit) as error:
            required.parse_args(args)
        self.assertEqual(error.exception.code, 2)
        parsed = required.parse_args(args + ['--nazo-server', 'candidate'])
        self.assertEqual(parsed.nazo_server, Path('candidate'))

    def test_capability_report_records_both_success_and_propagated_failure(self):
        with TemporaryDirectory() as temp:
            output = Path(temp)
            path = output / 'report.json'
            with capability_report(output, {'complete': False}):
                pass
            self.assertEqual(json.loads(path.read_text()), dict(complete=True, observations=[]))
            with self.assertRaisesRegex(RuntimeError, 'startup failed'):
                with capability_report(output, {'complete': False}):
                    raise RuntimeError('startup failed')
            self.assertEqual(json.loads(path.read_text()), dict(
                complete=False, observations=[],
                failure=dict(type='RuntimeError', message='startup failed')))


if __name__ == '__main__':
    unittest.main()
