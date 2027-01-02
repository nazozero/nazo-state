"""Scope exclusions cannot promote unsupported APIs or hide retained commands."""
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

from io import BytesIO

from wire import Connection
from matrix import coverage_rows, observation, unsupported_command, unsupported_request, unsupported_scope
from servers import announced_port, running
from scenarios import commands_for


class CompatibilityScope(unittest.TestCase):
    def test_normalized_replies_are_not_labeled_as_exact(self):
        left = ["*", [["$", "61"], ["$", "62"]]]
        right = ["*", left[1][::-1]]
        row = observation({}, "search alias set", ["FT.ALIASLIST"], left, right, [], [])
        self.assertTrue(row["equal"])
        self.assertFalse(row["wire_equal"])
        self.assertEqual(row["comparison"], "unordered aliases")
        row = observation({}, "read", ["GET", "k"], left, right, [], [])
        self.assertFalse(row["equal"])
        self.assertEqual(row["comparison"], "exact RESP type and value")

    def test_early_exit_and_partial_startup_do_not_leave_a_child(self):
        with TemporaryDirectory() as tmp:
            with self.assertRaisesRegex(RuntimeError, "incomplete server address"):
                with running([sys.executable, "-c", "pass"], Path(tmp)):
                    self.fail("early exit accepted")
            children = []

            def bounded(proc, log_path):
                children.append(proc)
                return announced_port(proc, log_path, timeout=.15)

            with patch("servers.announced_port", bounded), self.assertRaises(TimeoutError):
                with running([sys.executable, "-c", "import time; print('x', end='', flush=True); time.sleep(10)"],
                             Path(tmp)):
                    self.fail("partial address accepted")
            self.assertIsNotNone(children[0].poll())
            self.assertTrue(children[0].stdout.closed)

    def test_transport_errors_cannot_confirm_wire_compatibility(self):
        error = ["transport-error", "EOFError", "truncated RESP line"]
        for reply in (error, ["+", "OK"]):
            row = observation({}, "read", ["GET", "k"], error, reply, [], [])
            self.assertFalse(row["equal"])
            self.assertFalse(row["wire_equal"])

    def test_matching_error_replies_do_not_count_as_successful_commands(self):
        peer = Connection.__new__(Connection)
        peer.reader = BytesIO(b"-ERR\r\n!3\r\nERR\r\n")
        inventory = {"get": {"family": "string", "profiles": ["distribution"]}}
        for _ in range(2):
            reply = peer.read()
            result = observation({}, "read", ["GET", "k"], reply, reply, [], [])
            self.assertTrue(result["equal"])
            row, = coverage_rows(inventory, [dict(result, profile="distribution")], [])
            self.assertEqual(row["successful_behavior_observations"], 0)
            self.assertEqual(row["observation_status"], "matched error scenarios only")

    def test_wire_error_octets_are_distinct_from_escape_sequences(self):
        peer = Connection.__new__(Connection)
        peer.reader = BytesIO(b"-ERR \xff\r\n-ERR \\xff\r\n")
        self.assertNotEqual(peer.read(), peer.read())

    def test_only_declared_command_families_are_excluded(self):
        for command in ('EVAL', 'EVALSHA', 'EVAL_RO', 'EVALSHA_RO', 'SCRIPT|LOAD', 'FUNCTION|LOAD',
                        'FCALL', 'FCALL_RO', 'bgrewriteaof', 'WAITAOF',
                        'cluster|syncslots'):
            self.assertTrue(unsupported_command(command), command)
        for command in ('WAIT', 'SAVE', 'BGSAVE', 'LASTSAVE', 'CONFIG|SET', 'REPLCONF',
                        'MULTI', 'EXEC', 'FT.SEARCH', 'BACKUP', 'backup|status', 'backup|start', 'CONFIG|REWRITE',
                        'CLUSTER|MIGRATION', 'cluster|migration|status',
                        'CLUSTER', 'CLUSTER|SETSLOT', 'CLUSTER|SLOTS', 'MIGRATE',
                        'cluster|migrations', 'cluster|syncslotsx'):
            self.assertFalse(unsupported_command(command), command)

    def test_coverage_preserves_catalog_and_explicit_unsupported_status(self):
        inventory = {name: {'family': 'server', 'profiles': ['distribution']}
                     for name in ('backup', 'backup|status', 'bgrewriteaof', 'waitaof', 'wait', 'save')}
        observations = [{'command': 'wait', 'case': 'acknowledgement', 'equal': False,
                         'reference': [':', '1'], 'candidate': [':', '0'], 'profile': 'distribution'},
                        {'command': 'save', 'case': 'snapshot', 'equal': True,
                         'reference': ['+', 'OK'], 'candidate': ['+', 'OK'], 'profile': 'distribution'}]
        rows = {row['command']: row for row in coverage_rows(inventory, observations, [])}
        self.assertEqual(set(rows), set(inventory))
        for name in ('backup', 'backup|status'):
            self.assertEqual(rows[name]['observation_status'], 'unverified')
            self.assertIsNone(rows[name]['scope_exclusion'])
        for name in ('bgrewriteaof', 'waitaof'):
            self.assertEqual(rows[name]['observation_status'], 'explicitly unsupported')
            self.assertEqual(rows[name]['full_command_semantics'], 'unsupported')
            self.assertEqual(rows[name]['scope_exclusion'], 'redis_aof')
        self.assertEqual(rows['wait']['observation_status'], 'observed difference')
        self.assertEqual(rows['wait']['differences'], 1)
        self.assertEqual(rows['save']['observation_status'], 'matched exercised scenarios')
        self.assertIsNone(rows['save']['scope_exclusion'])

    def test_cluster_boundaries_are_subcommand_specific(self):
        self.assertTrue(unsupported_request(('cluster', 'syncslots', 'CONF', 'NODE-ID', 'x')))
        for name in ('reset', 'forget', 'links', 'replicas', 'migration', 'bumpepoch',
                     'flushslots', 'nodes', 'replicate', 'setslot', 'slots'):
            self.assertFalse(unsupported_request(('CLUSTER', name)))
        self.assertFalse(unsupported_request(('MIGRATE', '127.0.0.1', 1, 'k', 0, 1)))
        self.assertEqual(unsupported_scope('CLUSTER|SYNCSLOTS'), 'redis_syncslots')
        inventory = {name: {'family': 'cluster', 'profiles': ['cluster']}
                     for name in ('cluster', 'cluster|migration', 'cluster|syncslots',
                                  'cluster|setslot', 'migrate')}
        # Historical prototype success is evidence, not current compatibility.
        old = [{'command': 'cluster|syncslots', 'case': 'historical prototype sync',
                'equal': True, 'reference': ['*', []], 'candidate': ['*', []],
                'profile': 'cluster'}]
        flows = [{'name': 'historical prototype', 'passed': True,
                  'successful_commands': ['cluster|syncslots'],
                  'commands': ['cluster|syncslots']}]
        rows = {row['command']: row for row in coverage_rows(inventory, old, flows)}
        row = rows['cluster|syncslots']
        self.assertEqual(row['observation_status'], 'explicitly unsupported')
        self.assertEqual(row['scope_exclusion'], 'redis_syncslots')
        self.assertEqual(row['matched_behavior_observations'], 0)
        self.assertEqual(row['successful_behavior_observations'], 0)
        self.assertEqual(row['integration_flows'], [])
        for name in ('cluster', 'cluster|migration', 'cluster|setslot', 'migrate'):
            self.assertIsNone(rows[name]['scope_exclusion'])
            self.assertEqual(rows[name]['observation_status'], 'unverified')

    def test_direct_cases_keep_normal_wait_and_transactions(self):
        for protocol in (2, 3):
            commands = [request for _, request in commands_for(protocol)]
            self.assertFalse(any(unsupported_request(request) for request in commands))
            for name in ('WAIT', 'MULTI', 'EXEC', 'WATCH', 'FT.SEARCH'):
                self.assertTrue(any(str(request[0]).upper() == name for request in commands), name)


if __name__ == '__main__':
    unittest.main()
