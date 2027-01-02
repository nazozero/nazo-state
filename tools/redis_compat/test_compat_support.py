"""Offline checks for compatibility reports and command-line contracts."""
from contextlib import redirect_stderr
import io
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import Mock, patch

from capability_support import capability_report
from compat_support import comparison, module_parser, paired_replies, record_group
import search_diff
import search_settings
from wire import frame


class CompatibilitySupportTests(unittest.TestCase):
    def test_missing_peer_is_not_a_null_reply_or_a_success(self):
        oracle = Mock()
        oracle.request.return_value = ["$", None]
        command = ["GET", "absent"]
        expected, actual, equal = search_diff.request_pair(oracle, None, command)
        self.assertEqual(expected, ["$", None])
        self.assertIsNone(actual)
        self.assertEqual(comparison(equal), dict(equal=None, comparison="reference-only"))
        candidate = Mock()
        candidate.request.return_value = expected
        self.assertTrue(search_diff.request_pair(oracle, candidate, command)[2])
        candidate.request.return_value = ["$", ""]
        self.assertFalse(search_diff.request_pair(oracle, candidate, command)[2])

    def test_transcripts_are_strict_even_if_an_empty_candidate_is_provided(self):
        rows = [("label", ["PING"], ["+", "PONG"])]
        self.assertEqual(list(paired_replies(rows, None)), [(*rows[0], None)])
        self.assertEqual(list(paired_replies(rows, rows)), [(*rows[0], rows[0][-1])])
        for actual in ([], rows * 2, [("other", *rows[0][1:])], [("label", ["GET"], rows[0][2])]):
            with self.assertRaises(ValueError):
                list(paired_replies(rows, actual))

    def test_settings_record_only_the_side_that_was_run(self):
        oracle, record = Mock(), Mock()
        oracle.request.return_value = ["+", "OK"]
        with patch.object(search_settings, "cases", return_value=[("exact", ["FLUSHALL"])]):
            search_settings.exercise(oracle, None, 2, None, None, record)
        record.assert_called_once_with(["+", "OK"], None, None, requests=[["FLUSHALL"]])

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
