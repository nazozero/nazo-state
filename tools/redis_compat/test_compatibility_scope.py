"""Scope exclusions cannot promote unsupported APIs or hide retained commands."""
import unittest

from matrix import coverage_rows, unsupported_command, unsupported_request, unsupported_scope
from scenarios import commands_for


class CompatibilityScope(unittest.TestCase):
    def test_only_declared_command_families_are_excluded(self):
        for command in ('EVAL', 'EVALSHA', 'EVAL_RO', 'EVALSHA_RO', 'SCRIPT|LOAD', 'FUNCTION|LOAD',
                        'FCALL', 'FCALL_RO', 'BACKUP', 'backup|status', 'backup|start', 'bgrewriteaof', 'WAITAOF',
                        'CLUSTER|MIGRATION', 'cluster|migration|status', 'cluster|syncslots'):
            self.assertTrue(unsupported_command(command), command)
        for command in ('WAIT', 'SAVE', 'BGSAVE', 'LASTSAVE', 'CONFIG|SET', 'REPLCONF',
                        'MULTI', 'EXEC', 'FT.SEARCH', 'backupper',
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
        for name in ('backup', 'backup|status', 'bgrewriteaof', 'waitaof'):
            self.assertEqual(rows[name]['observation_status'], 'explicitly unsupported')
            self.assertEqual(rows[name]['full_command_semantics'], 'unsupported')
            self.assertEqual(rows[name]['scope_exclusion'], 'redis_aof')
        self.assertEqual(rows['wait']['observation_status'], 'observed difference')
        self.assertEqual(rows['wait']['differences'], 1)
        self.assertEqual(rows['save']['observation_status'], 'matched exercised scenarios')
        self.assertIsNone(rows['save']['scope_exclusion'])

    def test_cluster_boundaries_are_subcommand_specific(self):
        for name in ('reset', 'forget', 'links'):
            self.assertTrue(unsupported_request(('CLUSTER', name)))
        for name in ('bumpepoch', 'flushslots', 'nodes', 'replicate', 'setslot', 'slots'):
            self.assertFalse(unsupported_request(('CLUSTER', name)))

    def test_atomic_migration_scope_does_not_hide_classic_slot_transfer(self):
        for request in [('CLUSTER', 'MIGRATION', 'STATUS', 'ALL'),
                        ('cluster', 'syncslots', 'CONF', 'NODE-ID', 'x')]:
            self.assertTrue(unsupported_request(request))
        for request in [('CLUSTER', 'SETSLOT', 1, 'STABLE'),
                        ('MIGRATE', '127.0.0.1', 1, 'k', 0, 1)]:
            self.assertFalse(unsupported_request(request))
        self.assertEqual(unsupported_scope('CLUSTER|MIGRATION'), 'atomic_slot_migration')
        inventory = {name: {'family': 'cluster', 'profiles': ['cluster']}
                     for name in ('cluster', 'cluster|migration', 'cluster|syncslots',
                                  'cluster|setslot', 'migrate')}
        # Historical prototype success is evidence, not current compatibility.
        old = [{'command': 'cluster|migration', 'case': 'historical prototype status',
                'equal': True, 'reference': ['*', []], 'candidate': ['*', []],
                'profile': 'cluster'}]
        flows = [{'name': 'historical prototype', 'passed': True,
                  'successful_commands': ['cluster|migration'],
                  'commands': ['cluster|migration']}]
        rows = {row['command']: row for row in coverage_rows(inventory, old, flows)}
        for name in ('cluster|migration', 'cluster|syncslots'):
            self.assertEqual(rows[name]['observation_status'], 'explicitly unsupported')
            self.assertEqual(rows[name]['scope_exclusion'], 'atomic_slot_migration')
            self.assertEqual(rows[name]['matched_behavior_observations'], 0)
            self.assertEqual(rows[name]['successful_behavior_observations'], 0)
            self.assertEqual(rows[name]['integration_flows'], [])
        for name in ('cluster', 'cluster|setslot', 'migrate'):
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
