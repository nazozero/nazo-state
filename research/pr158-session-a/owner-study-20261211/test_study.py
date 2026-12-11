"""Infrastructure checks only: no Nazo build, service, benchmark or heavy lock."""
import contextlib
import importlib.util
import io
import json
import os
from pathlib import Path
import signal
import sys
import tempfile
import time
from types import SimpleNamespace
import unittest
from unittest import mock
import zipfile


def load(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


study = load('owner_study', Path(__file__).with_name('study.py'))
harness = load('owner_harness', study.HARNESS/'run.py')


def observations(ratios=(1, 1, 1, 1)):
    result = []
    for block, ratio in enumerate(ratios):
        for role in ('a', 'b'):
            row = dict(block=block, role=role, mode='memory', samples=[{'batches': 1000}],
                       final_state_verified=True, reopen_verified=False,
                       minimum_batches_met=True, time_target_met=True)
            row.update({metric: 10000 for metric in study.METRICS})
            if role == 'b':
                row['commands_per_second'] *= ratio
            result.append(row)
    return result


class SchedulingAndInterpretation(unittest.TestCase):
    def test_actual_colored_cargo_log_and_missing_profile_evidence(self):
        with zipfile.ZipFile(Path(__file__).with_name('first-run.zip')) as archive:
            original = archive.read('commands/021-cargo-parent.stderr').decode()
        commands = study.first_party_commands(original)
        self.assertEqual(len(commands), 3)
        self.assertEqual(sum('--crate-name nazo_state ' in line for line in commands), 1)
        self.assertEqual(sum('--crate-name nazo_state_server ' in line for line in commands), 2)
        self.assertEqual(study.first_party_commands('\n'.join(commands)), commands)
        for wrong in ('\n'.join(commands).replace('-C codegen-units=128', '-C codegen-units=16', 1),
                      '\n'.join(commands[:-1]), '\n'.join(commands+commands[:1]),
                      '\n'.join(commands).replace('-C opt-level=3', '-C opt-level=0', 1)):
            with self.subTest(invalid_stream=wrong[:80]):
                with self.assertRaisesRegex(RuntimeError, 'did not prove'):
                    study.first_party_commands(wrong)

    def test_balanced_predeclared_pairs_and_size_identity(self):
        panel = study.cells(True)
        self.assertEqual(len(panel), 12)
        self.assertEqual(len({cell['id'] for cell in panel}), 12)
        self.assertEqual(len(study.cells(False)), 9)
        phases = {'aa': {'a': 'parent', 'b': 'parent'}}
        schedule = study.schedule(panel, phases)
        self.assertEqual(len(schedule), 96)
        for cell in panel:
            orders = [tuple(row['role'] for row in schedule
                            if row['cell_id'] == cell['id'] and row['block'] == block)
                      for block in range(4)]
            self.assertEqual(orders.count(('a', 'b')), 2)
            self.assertEqual(orders.count(('b', 'a')), 2)
        large = next(cell for cell in panel if cell['surface'] == 'tcp4' and cell['mode'] == 'write')
        self.assertEqual((large['value_bytes'], large['pipeline'], large['max_wal_mib']), (65536, 1, 4096))
        self.assertEqual(len(study.clock_cells(True)), 8)
        self.assertEqual(len(study.clock_cells(False)), 6)

    def test_same_binary_aa_and_adverse_pair_not_hidden_by_median(self):
        self.assertEqual(study.aa_reasons(study.pair_report(observations(), ['a', 'b'])), [])
        report = study.pair_report(observations((0.79, 1.21, 1, 1)), ['a', 'b'])
        self.assertEqual(report['commands_per_second']['paired_median'], 1)
        self.assertTrue(study.aa_reasons(report))
        self.assertEqual(report['commands_per_second']['paired_ratios'], [0.79, 1.21, 1, 1])

    def test_incomplete_time_and_individual_client_floor_are_inconclusive(self):
        self.assertTrue(study.aa_reasons(study.pair_report(observations()[:-1], ['a', 'b'])))
        for key in ('time_target_met', 'minimum_batches_met'):
            rows = observations()
            rows[0][key] = False
            self.assertTrue(study.aa_reasons(study.pair_report(rows, ['a', 'b'])))
        rows = observations()
        rows[0]['samples'].append({'batches': 999})
        self.assertTrue(study.aa_reasons(study.pair_report(rows, ['a', 'b'])))
        with self.assertRaisesRegex(ValueError, 'duplicate'):
            study.pair_report(observations()+observations()[:1], ['a', 'b'])

    def test_real_retained_oracle_log_and_pretty_prefix(self):
        log = (study.ROOT/'research/pr158-session-a/shared-owner-20261211/parent-run.log').read_text()
        cases = study.recovery_cases(log)
        self.assertEqual(len(cases), 48)
        lines = ['mode={} disable_group={} explicit_barrier={} shared={} width={} '
                 'recovered_keys={} writers={} waves={}'.format(*case) for case in cases]
        self.assertEqual(len(study.recovery_cases('test example ... '+ '\n'.join(lines))), 48)
        with self.assertRaisesRegex(RuntimeError, '48 unique'):
            study.recovery_cases('\n'.join(lines[:-1]+[lines[0]]))


class RawRetention(unittest.TestCase):
    def test_tcp4_connection_limit_is_independent_of_two_cpu_mask(self):
        with tempfile.TemporaryDirectory() as path:
            child = mock.Mock()
            child.stdout = io.StringIO('127.0.0.1:12345\n')
            child.pid = 123
            child.poll.return_value = None
            selector = mock.MagicMock()
            selector.__enter__.return_value.select.return_value = [(1, 1)]
            with mock.patch.object(harness.subprocess, 'Popen', return_value=child) as launch, \
                 mock.patch.object(harness.selectors, 'DefaultSelector', return_value=selector), \
                 mock.patch.object(harness.socket, 'create_connection', return_value=contextlib.nullcontext()):
                with harness.server('/not-executed', 'memory', [0, 1], Path(path), 4):
                    self.assertEqual(launch.call_args.args[0], ['/not-executed', '127.0.0.1:0', '8'])

    def test_success_and_post_measurement_failure_keep_compact_raw(self):
        with tempfile.TemporaryDirectory() as path:
            root = Path(path)
            for failed in (False, True):
                options = SimpleNamespace(storage=root, retain_raw=True)
                label = str(failed)
                try:
                    with harness.cell_directory(options, root/'output', label) as directory:
                        (directory/'hist').mkdir()
                        (directory/'hist'/'0').write_text('1000 1000\n')
                        (directory/'result.json').write_text('{"minimum_batches_met":true}')
                        (directory/'reopen-0.log').write_text('original reopen output\n')
                        (directory/'state.wal').write_bytes(b'original WAL payload')
                        if failed:
                            raise RuntimeError('injected after measurement/reopen')
                except RuntimeError:
                    if not failed:
                        raise
                destination = root/'output'/'raw'/label
                receipt = json.loads((destination/'files.json').read_text())
                self.assertTrue(receipt['complete'])
                self.assertEqual(receipt['failed'], failed)
                self.assertEqual((destination/'hist'/'0').read_text(), '1000 1000\n')
                self.assertTrue((destination/'result.json').exists())
                self.assertFalse((destination/'state.wal').exists())
                self.assertEqual(receipt['files']['state.wal']['bytes'], 20)
                self.assertIsNotNone(receipt['files']['state.wal']['sha256'])

    def test_deadline_during_wal_hash_keeps_logs_and_incomplete_identity(self):
        with tempfile.TemporaryDirectory() as path:
            root = Path(path)
            options = SimpleNamespace(storage=root, retain_raw=True)
            original = harness.digest
            def interrupted(file):
                if Path(file).name == 'state.wal':
                    raise study.BudgetExpired('injected archive deadline')
                return original(file)
            with mock.patch.object(harness, 'digest', side_effect=interrupted):
                with self.assertRaises(study.BudgetExpired):
                    with harness.cell_directory(options, root/'output', 'deadline') as directory:
                        (directory/'result.json').write_text('{"batches":1234}')
                        (directory/'server-0.log').write_text('raw service stderr\n')
                        (directory/'state.wal').write_bytes(b'wal')
            destination = root/'output'/'raw'/'deadline'
            receipt = json.loads((destination/'files.json').read_text())
            self.assertFalse(receipt['complete'])
            self.assertIn('archive_interrupted', receipt)
            self.assertEqual((destination/'result.json').read_text(), '{"batches":1234}')
            self.assertEqual((destination/'server-0.log').read_text(), 'raw service stderr\n')

    def test_failed_process_group_leader_does_not_leave_a_live_descendant(self):
        with tempfile.TemporaryDirectory() as path:
            root = Path(path)
            instance = study.Study(SimpleNamespace(output=root/'output', work=root/'work', budget_seconds=60))
            pidfile = root/'descendant.pid'
            code = ('import subprocess,sys,pathlib; '
                    'child=subprocess.Popen([sys.executable,"-c","import time; time.sleep(30)"]); '
                    'pathlib.Path(sys.argv[1]).write_text(str(child.pid)); sys.exit(7)')
            pid = None
            try:
                with self.assertRaisesRegex(RuntimeError, 'failed'):
                    instance.command('intentional-failure', [sys.executable, '-c', code, str(pidfile)], timeout=5)
                pid = int(pidfile.read_text())
                for _ in range(100):
                    status = Path(f'/proc/{pid}/stat')
                    if not status.exists() or status.read_text().split()[2] == 'Z':
                        break
                    time.sleep(0.01)
                else:
                    self.fail('failed leader left a live descendant')
            finally:
                if pid is not None:
                    with contextlib.suppress(ProcessLookupError):
                        os.kill(pid, signal.SIGKILL)

    def test_broken_pipe_cleanup_retires_all_four_mock_clients(self):
        events = []
        class Pipe:
            def __init__(self, number):
                self.number = number
            def close(self):
                events.append(('close', self.number))
                if self.number == 0:
                    raise BrokenPipeError('injected already-broken pipe')
        class Child:
            def __init__(self, number):
                self.number, self.dead = number, False
                self.stdin, self.stdout = Pipe(number), io.StringIO()
            def poll(self):
                return -9 if self.dead else None
            def kill(self):
                self.dead = True
                events.append(('kill', self.number))
            def wait(self, timeout=None):
                events.append(('wait', self.number))
                return -9
        children = [Child(i) for i in range(4)]
        with tempfile.TemporaryDirectory() as path:
            root = Path(path)
            options = SimpleNamespace(storage=root, keys=64, tcp4_keys=64, value_bytes=32,
                tcp4_value_bytes=32, resident_keys=None, key_bytes=8, pipeline=16, max_wal_mib=1024,
                max_batches=100000, min_batches=1000, max_ms=8000, shared_reads=False,
                server_cpus=[0], client_cpus=[1], ms=1000, timeout=1, retain_raw=True)
            with mock.patch.object(harness, 'server', return_value=contextlib.nullcontext((12345, 1, 'memory'))), \
                 mock.patch.object(harness.subprocess, 'Popen', side_effect=children), \
                 mock.patch.object(harness, 'read_result', side_effect=RuntimeError('injected ready failure')):
                with self.assertRaisesRegex(RuntimeError, 'ready failure'):
                    harness.run_cell(options, {'binaries': {'server': {'path': '/not-executed'}}},
                                     '/not-executed-wire', ('tcp4', 'memory', 'mixed50'), 'a', 0, root/'output')
            self.assertEqual(events[:4], [('kill', i) for i in range(4)])
            self.assertEqual([event for event in events if event[0] == 'wait'], [('wait', i) for i in range(4)])
            raw = root/'output'/'raw'/'0-a-tcp4-memory-mixed50'
            self.assertTrue(all((raw/f'driver-{i}-stdout.jsonl').exists() for i in range(4)))


if __name__ == '__main__':
    unittest.main()
