"""Regression from the retained first demand run; never a performance sample.

The historical row stays partial. A deep copy with status='ok' only exercises
the remaining cell validator after its settings mapping is repaired.
"""
import copy
import hashlib
import json
from pathlib import Path
import unittest

import lua_demand_analyze as audit


DATA = Path(__file__).resolve().parents[2] / 'docs/convergence/lua-demand-reader-repair'
HASHES = {
    'original-driver.stdout': '7e5def0b3a8883c3ec1cc0ca5b3fdd2075811fcd6c5514d9c30318a847daadcf',
    'original-runs.jsonl': 'a11cbd359127639dc47f3f35e22e60ba815c739b2cc116df265faa500a1e0f7c',
    'original-command.json': '893c39074df1e35f1c70965418fab98c80def1cf03b834fc7172c5f7b4595d8a',
    'original-partial.json': '154ef323a77f243b3945ce87bf161d35f76f3eb940b918b3e6b4bb2e61db6a8c',
}


class ActualSettingsRegression(unittest.TestCase):
    def setUp(self):
        for name, expected in HASHES.items():
            self.assertEqual(hashlib.sha256((DATA / name).read_bytes()).hexdigest(), expected)
        self.protocol = audit.load_protocol()
        self.report = json.loads((DATA / 'original-driver.stdout').read_bytes())
        lines = (DATA / 'original-runs.jsonl').read_text().splitlines()
        self.assertEqual(len(lines), 1)
        self.historical = json.loads(lines[0])
        self.prospective = copy.deepcopy(self.historical)
        self.prospective['status'] = 'ok'
        self.prospective.pop('error', None)

    def test_actual_driver_completed_ping_but_original_row_stays_partial(self):
        command = json.loads((DATA / 'original-command.json').read_bytes())
        partial = json.loads((DATA / 'original-partial.json').read_bytes())
        self.assertEqual(command['exit_code'], 0)
        self.assertEqual(self.report['status'], 'ok')
        self.assertIs(self.report['all_replies_verified'], True)
        self.assertEqual(self.report['first_request'], {
            'kind': 'ping', 'send_ns': 2473494376472, 'ack_ns': 2473494450436,
            'reply_verified': True})
        self.assertEqual(partial['failed_cell'], 0)
        self.assertEqual(self.historical['status'], 'partial')
        self.assertIn('driver settings or reply verification differs', self.historical['error'])
        with self.assertRaisesRegex(ValueError, 'partial/failed outer lifecycle'):
            audit.validate_result(self.historical, self.report, self.protocol)

    def test_actual_settings_exposes_the_old_incomplete_fixture(self):
        # This mismatch is the actual first-run failure, not a constructed one.
        self.assertNotEqual(self.report['settings'], self.protocol['settings'])
        self.assertEqual(set(self.report['settings']) - set(self.protocol['settings']), {'start_lead_ns'})
        self.assertEqual(self.report['settings']['start_lead_ns'],
                         self.protocol['families']['activation']['start_lead_ns'])
        self.assertEqual({key: value for key, value in self.report['settings'].items()
                          if key != 'start_lead_ns'}, self.protocol['settings'])

    def test_prospective_copy_passes_complete_cell_validation(self):
        value = audit.validate_result(self.prospective, self.report, self.protocol)
        self.assertEqual(value['metrics']['first_request_ns'], 73964)
        self.assertEqual(value['metrics']['all_phase_business_lua_acks'], 0)
        self.assertIsNone(value['pulse'])
        self.assertEqual(self.historical['status'], 'partial')

    def test_settings_keys_remain_exact(self):
        for mutation in ('missing_lead', 'extra_key', 'wrong_lead', 'wrong_samples'):
            with self.subTest(mutation=mutation):
                report = copy.deepcopy(self.report)
                if mutation == 'missing_lead':
                    del report['settings']['start_lead_ns']
                elif mutation == 'extra_key':
                    report['settings']['unexpected'] = 1
                elif mutation == 'wrong_lead':
                    report['settings']['start_lead_ns'] += 1
                else:
                    report['settings']['min_commands'] = 9999
                with self.assertRaisesRegex(ValueError, 'driver settings or reply verification differs'):
                    audit.validate_result(self.prospective, report, self.protocol)

    def test_unverified_replies_remain_rejected(self):
        self.report['all_replies_verified'] = False
        with self.assertRaisesRegex(ValueError, 'driver settings or reply verification differs'):
            audit.validate_result(self.prospective, self.report, self.protocol)


if __name__ == '__main__':
    unittest.main()
