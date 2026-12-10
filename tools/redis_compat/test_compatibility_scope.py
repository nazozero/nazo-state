"""Scope exclusions cannot promote AOF APIs or hide ordinary command differences."""
import unittest

from matrix import coverage_rows, unsupported_command
from scenarios import commands_for


class CompatibilityScope(unittest.TestCase):
    def test_only_declared_command_families_are_excluded(self):
        for command in ('BACKUP', 'backup|status', 'backup|start', 'bgrewriteaof', 'WAITAOF'):
            self.assertTrue(unsupported_command(command), command)
        for command in ('WAIT', 'SAVE', 'BGSAVE', 'LASTSAVE', 'CONFIG|SET', 'REPLCONF',
                        'EVAL', 'FCALL', 'MULTI', 'EXEC', 'FT.SEARCH', 'backupper'):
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

    def test_direct_cases_keep_normal_wait_and_transactions(self):
        for protocol in (2, 3):
            commands = [request for _, request in commands_for(protocol)]
            self.assertFalse(any(unsupported_command(str(request[0])) for request in commands))
            for name in ('WAIT', 'MULTI', 'EXEC', 'WATCH', 'EVAL', 'FCALL', 'FT.SEARCH'):
                self.assertTrue(any(str(request[0]).upper() == name for request in commands), name)


if __name__ == '__main__':
    unittest.main()
