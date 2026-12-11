"""Synthetic infrastructure controls only: no compiler, Nazo, perf or heavy lock."""
import contextlib
import importlib.util
import io
import json
from pathlib import Path
import tempfile
from types import SimpleNamespace
import unittest
from unittest import mock


spec = importlib.util.spec_from_file_location('session_a_followup', Path(__file__).with_name('followup.py'))
study = importlib.util.module_from_spec(spec)
spec.loader.exec_module(study)


class Harness:
    def __init__(self, mutate=None):
        self.calls = []
        self.mutate = mutate

    def run_cell(self, args, manifest, wire, case, role, block, output):
        phase = output.parent.name
        cell_id = output.name
        self.calls.append(dict(phase=phase, cell=cell_id, role=role, block=block,
                               source=manifest['role'], ms=args.ms, max_ms=args.max_ms,
                               budget=args.max_wal_mib))
        row = dict(block=block, role=role, surface=case[0], mode=case[1], workload=case[2],
                   samples=[dict(batches=1000, seconds=args.ms/1000)],
                   final_state_verified=True, reopen_verified=case[1] != 'memory',
                   minimum_batches_met=True, time_target_met=True)
        row.update({metric: 10000 for metric in study.base.METRICS})
        if self.mutate:
            self.mutate(row, self.calls[-1])
        return row


def instance(root, mode='owner'):
    obj = study.Followup(SimpleNamespace(output=root/'output', work=root/'work',
                                        budget_seconds=60, mode=mode))
    obj.design = study.design(mode)
    obj.sources = obj.design['sources']
    obj.panel = obj.design['cells']
    obj.phases = obj.design['phases']
    obj.schedule = obj.design['schedule']
    obj.decisions, obj.reports = {}, {}
    obj.topology = dict(server_cpus=[0, 1], client_cpus=[2, 3])
    obj.manifests = {role: dict(role=role, binaries={'wire-driver': {'path': '/never-executed'}})
                     for role in obj.sources}
    obj.state.update(mode=mode, contrasts={}, cell_failures=[])
    study.base.write_json(obj.output/'plan.json', dict(infrastructure_test_only=True))
    return obj


class PreregisteredDesign(unittest.TestCase):
    def test_durations_caps_and_frozen_original_inputs(self):
        owner = study.design('owner')
        self.assertEqual(owner['sources'], study.OWNER)
        self.assertEqual(len(owner['cells']), 12)
        for cell in owner['cells']:
            self.assertEqual(cell['ms'], 1000 if cell['mode'] == 'write' else 5000)
            self.assertEqual(cell['max_ms'], 20000)
            self.assertEqual(cell['min_batches'], 1000)
            expected = {'c05-request-write-v4096': 2048,
                        'c06-request-sync-v65536': 4096,
                        'c11-tcp4-write-v65536': 4096}.get(cell['id'], 1024)
            self.assertEqual(cell['max_wal_mib'], expected)
        for path, expected in study.FROZEN_INPUTS.items():
            self.assertEqual(study.base.digest(path), expected)
        clock = study.design('clock')
        self.assertEqual(len(clock['cells']), 8)
        self.assertEqual(set(clock['sources']), {'parent', 'clock'})
        self.assertEqual(clock['sources']['clock'], study.CLOCK)
        self.assertTrue(all(cell['max_wal_mib'] == 1024 for cell in clock['cells']))

    def test_each_phase_has_four_unique_balanced_pairs(self):
        for mode in ('owner', 'clock', 'direct'):
            plan = study.design(mode)
            for phase, arms in plan['phases'].items():
                for cell in plan['cells']:
                    rows = [row for row in plan['schedule'] if row['phase'] == phase
                            and row['cell_id'] == cell['id']]
                    self.assertEqual(len(rows), 8)
                    self.assertEqual(len({(row['block'], row['role']) for row in rows}), 8)
                    orders = [tuple(row['role'] for row in rows if row['block'] == block)
                              for block in range(4)]
                    roles = tuple(arms)
                    self.assertEqual(orders.count(roles), 2)
                    self.assertEqual(orders.count(tuple(reversed(roles))), 2)
                    self.assertTrue(all(row['source'] == arms[row['role']] for row in rows))
        owner = study.design('owner')
        self.assertEqual(list(owner['phases']),
                         ['aa-parent', 'parent-neutral', 'aa-neutral', 'neutral-view'])
        self.assertEqual(set(owner['phases']['aa-neutral'].values()), {'neutral'})

    def test_direct_contrast_is_separate_and_not_workflow_enabled(self):
        direct = study.design('direct')
        self.assertEqual(set(direct['sources']), {'parent', 'view'})
        self.assertEqual(list(direct['phases']), ['aa-parent', 'parent-view'])
        self.assertNotIn('parent-view', study.design('owner')['phases'])
        workflow = (study.ROOT/'.github/workflows/session-a-followup.yml').read_text()
        self.assertIn('mode: [owner, clock]', workflow)
        self.assertNotIn('mode: [owner, clock, direct]', workflow)


class CellLocalControl(unittest.TestCase):
    def test_rejected_cell_has_no_ab_and_neutral_calibrates_itself(self):
        def mutate(row, call):
            if (call['phase'], call['cell'], call['role'], call['block']) == (
                    'aa-parent', 'c01-commands-memory-v32', 'parent_b', 0):
                row['commands_per_second'] *= 2
            if (call['phase'], call['cell'], call['role'], call['block']) == (
                    'aa-neutral', 'c02-commands-write-v32', 'neutral_b', 0):
                row['p99_us'] *= 3
        with tempfile.TemporaryDirectory() as directory:
            obj = instance(Path(directory))
            harness = Harness(mutate)
            with contextlib.redirect_stdout(io.StringIO()):
                self.assertFalse(obj.measurements(harness))
            self.assertEqual(len(harness.calls), 368)
            self.assertFalse(any(c['phase'] == 'parent-neutral' and c['cell'] == 'c01-commands-memory-v32'
                                 for c in harness.calls))
            self.assertFalse(any(c['phase'] == 'neutral-view' and c['cell'] == 'c02-commands-write-v32'
                                 for c in harness.calls))
            self.assertEqual(sum(c['phase'] == 'neutral-view' and c['cell'] == 'c01-commands-memory-v32'
                                 for c in harness.calls), 8)
            self.assertEqual(sum(c['phase'] == 'parent-neutral' and c['cell'] == 'c02-commands-write-v32'
                                 for c in harness.calls), 8)
            self.assertTrue(all(c['source'] == 'neutral' for c in harness.calls if c['phase'] == 'aa-neutral'))
            report = next(r for r in obj.reports['parent-neutral']
                          if r['cell']['id'] == 'c01-commands-memory-v32')
            self.assertEqual(report['execution'], 'not-run-aa-rejected')
            self.assertEqual(report['observed_rows'], 0)
            self.assertFalse(report['valid'])
            self.assertEqual(report['calibration']['calibration'], 'aa-parent')
            later = next(r for r in obj.reports['neutral-view']
                         if r['cell']['id'] == 'c01-commands-memory-v32')
            self.assertTrue(later['valid'])
            self.assertEqual(later['calibration']['calibration'], 'aa-neutral')
            self.assertFalse(obj.state['performance_accepted'])

    def test_duration_and_client_floor_failure_block_only_their_own_cell(self):
        def mutate(row, call):
            if call['phase'] == 'aa-parent' and call['block'] == 0:
                if call['cell'] == 'c05-request-write-v4096':
                    row['time_target_met'] = False
                if call['cell'] == 'c06-request-sync-v65536':
                    row['samples'].append(dict(batches=999, seconds=5))
        with tempfile.TemporaryDirectory() as directory:
            obj = instance(Path(directory))
            harness = Harness(mutate)
            with contextlib.redirect_stdout(io.StringIO()):
                self.assertFalse(obj.measurements(harness))
            for cell_id in ('c05-request-write-v4096', 'c06-request-sync-v65536'):
                self.assertFalse(obj.decisions['parent-neutral'][cell_id]['eligible'])
                self.assertTrue(obj.decisions['neutral-view'][cell_id]['eligible'])
                self.assertFalse(any(c['phase'] == 'parent-neutral' and c['cell'] == cell_id
                                     for c in harness.calls))
            self.assertEqual(len([c for c in harness.calls if c['phase'] == 'neutral-view']), 96)

    def test_execution_exception_is_retained_and_stops_later_measurements(self):
        def mutate(row, call):
            if call['phase'] == 'aa-parent' and call['cell'] == 'c03-commands-sync-v32':
                raise RuntimeError('synthetic cell failure before a completed observation')
        with tempfile.TemporaryDirectory() as directory:
            obj = instance(Path(directory))
            harness = Harness(mutate)
            with contextlib.redirect_stdout(io.StringIO()):
                with self.assertRaisesRegex(RuntimeError, 'synthetic cell failure'):
                    obj.measurements(harness)
            relevant = [c for c in harness.calls if c['phase'] == 'aa-parent'
                        and c['cell'] == 'c03-commands-sync-v32']
            self.assertEqual(len(relevant), 1)
            self.assertFalse(any(c['phase'] == 'parent-neutral' and c['cell'] == 'c03-commands-sync-v32'
                                 for c in harness.calls))
            scheduled = [row for row in obj.schedule if row['phase'] == 'aa-parent']
            first_failure = next(index for index, row in enumerate(scheduled)
                                 if row['cell_id'] == 'c03-commands-sync-v32')
            self.assertEqual(len(harness.calls), first_failure+1)
            self.assertNotIn('parent-neutral', obj.reports)
            receipt = obj.output/'measurements/aa-parent/c03-commands-sync-v32/execution-failure.json'
            failure = json.loads(receipt.read_text())
            self.assertIn('synthetic cell failure', failure['traceback'])
            self.assertEqual(len(obj.state['cell_failures']), 1)

    def test_global_budget_is_not_reclassified_as_a_local_exclusion(self):
        def mutate(row, call):
            raise study.base.BudgetExpired('synthetic global budget')
        with tempfile.TemporaryDirectory() as directory:
            obj = instance(Path(directory))
            harness = Harness(mutate)
            with contextlib.redirect_stdout(io.StringIO()):
                with self.assertRaises(study.base.BudgetExpired):
                    obj.measurements(harness)
            self.assertEqual(len(harness.calls), 1)
            self.assertEqual(obj.state['cell_failures'], [])
            self.assertNotIn('parent-neutral', obj.reports)

    def test_global_termination_survives_original_failed_cell_archival(self):
        raw_spec = importlib.util.spec_from_file_location(
            'followup_original_archiver', study.base.HARNESS/'run.py')
        raw = importlib.util.module_from_spec(raw_spec)
        raw_spec.loader.exec_module(raw)
        for failed in (False, True):
            with self.subTest(failed=failed), tempfile.TemporaryDirectory() as directory:
                obj = instance(Path(directory))
                cell_id = next(row['cell_id'] for row in obj.schedule
                               if row['phase'] == 'aa-parent')
                real_digest = raw.digest

                def terminate_payload(path):
                    if Path(path).name == 'state.wal':
                        obj.terminate('synthetic early termination during archive')
                    return real_digest(path)

                def archive_one(row, call):
                    destination = obj.output/'measurements/aa-parent'/cell_id
                    args = SimpleNamespace(storage=obj.storage, retain_raw=True)
                    with mock.patch.object(raw, 'digest', side_effect=terminate_payload):
                        with raw.cell_directory(args, destination, 'termination-control') as path:
                            (path/'state.wal').write_bytes(b'tiny synthetic fixture')
                            (path/'driver.log').write_text('No product process started.\n')
                            if failed:
                                raise RuntimeError('synthetic ordinary cell failure')

                harness = Harness(archive_one)
                with contextlib.redirect_stdout(io.StringIO()):
                    with self.assertRaises(study.base.BudgetExpired):
                        obj.measurements(harness)
                self.assertEqual(len(harness.calls), 1)
                self.assertEqual(obj.rows['aa-parent'], [])
                self.assertEqual(obj.state['cell_failures'], [])
                self.assertNotIn('parent-neutral', obj.reports)
                archived = obj.output/'measurements/aa-parent'/cell_id/'raw/termination-control'
                inventory = json.loads((archived/'files.json').read_text())
                self.assertIn('BudgetExpired', inventory['archive_interrupted'])
                self.assertEqual((archived/'driver.log').read_text(), 'No product process started.\n')
                self.assertIn('state.wal', inventory['files'])
                self.assertIsNone(inventory['files']['state.wal']['sha256'])
                with self.assertRaises(study.base.BudgetExpired):
                    obj.remaining()

    def test_first_termination_reason_remains_recorded_after_another_exception(self):
        with tempfile.TemporaryDirectory() as directory:
            obj = instance(Path(directory))
            with self.assertRaises(study.base.BudgetExpired):
                obj.terminate('first termination')
            receipt = obj.state['termination_requested'].copy()
            with self.assertRaisesRegex(study.base.BudgetExpired, 'first termination'):
                obj.terminate('later cancellation')
            self.assertEqual(obj.state['termination_requested'], receipt)
            self.assertEqual(obj.termination_reason, 'first termination')

    def test_clock_has_no_owner_gate_or_owner_build_requirement(self):
        with tempfile.TemporaryDirectory() as directory:
            obj = instance(Path(directory), 'clock')
            harness = Harness()
            with contextlib.redirect_stdout(io.StringIO()):
                self.assertTrue(obj.measurements(harness))
            self.assertEqual(set(obj.manifests), {'parent', 'clock'})
            self.assertEqual(len(harness.calls), 128)
            self.assertEqual(set(c['phase'] for c in harness.calls), {'aa-parent', 'parent-clock'})
            self.assertFalse(obj.state['performance_accepted'])


if __name__ == '__main__':
    unittest.main()
