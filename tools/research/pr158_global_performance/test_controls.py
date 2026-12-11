"""Bounded controller tests; these are not product or performance evidence."""
import ast
import json
import os
from pathlib import Path
import signal
import subprocess
import sys
import tempfile
import time
import unittest

import measurement
import process_metrics


class ControllerTests(unittest.TestCase):
    def child(self, code):
        child = subprocess.Popen([sys.executable, '-u', '-c', code], stdout=subprocess.PIPE,
                                 stdin=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        self.addCleanup(self.retire, child)
        return child

    @staticmethod
    def retire(child):
        if child.poll() is None:
            child.kill()
        child.wait(timeout=5)
        for pipe in (child.stdin, child.stdout, child.stderr):
            pipe.close()

    def test_partial_line_obeys_complete_deadline_and_retains_bytes(self):
        child = self.child("import sys,time;print('ready');sys.stdout.write('{');sys.stdout.flush();time.sleep(2)")
        self.assertEqual(measurement.read_line(child, 1), 'ready\n')
        transcript = []
        started = time.monotonic()
        with self.assertRaises(TimeoutError):
            measurement.read_result(child, .03, transcript)
        self.assertLess(time.monotonic() - started, 1)
        self.assertEqual(''.join(transcript), '{')

    def test_both_buffered_lines_remain_available(self):
        child = self.child("import time;print('{\"n\":1}\\n{\"n\":2}',flush=True);time.sleep(2)")
        transcript = []
        self.assertEqual(measurement.read_result(child, 1, transcript), {'n': 1})
        self.assertEqual(measurement.read_result(child, 1, transcript), {'n': 2})
        self.assertEqual(''.join(transcript), '{"n":1}\n{"n":2}\n')

    def test_real_sigkill_is_required_at_the_completed_boundary(self):
        with tempfile.TemporaryDirectory() as raw:
            directory = Path(raw)
            child = self.child("import time;print('ready');time.sleep(2)")
            measurement.read_line(child, 1)
            measurement.terminate_server(child, directory, 'live', True)
            self.assertEqual(child.returncode, -signal.SIGKILL)
            self.assertTrue(json.loads((directory/'live-exit.json').read_text())['sigkill_verified'])
            exited = self.child('pass')
            exited.wait(timeout=1)
            with self.assertRaises(RuntimeError):
                measurement.terminate_server(exited, directory, 'exited', True)
            record = json.loads((directory/'exited-exit.json').read_text())
            self.assertFalse(record['sigkill_verified'])
            self.assertEqual(record['exit'], 0)
            self.assertIsNotNone(record['error'])

    def test_failed_kill_keeps_an_exit_record(self):
        class Refused:
            pid = 123
            def poll(self): return None
            def kill(self): raise PermissionError('injected controller failure')
        with tempfile.TemporaryDirectory() as raw:
            directory = Path(raw)
            with self.assertRaises(PermissionError):
                measurement.terminate_server(Refused(), directory, 'refused', True)
            record = json.loads((directory/'refused-exit.json').read_text())
            self.assertFalse(record['sigkill_sent'])
            self.assertIn('PermissionError', record['error'])

    def test_resource_totals_include_clients_and_reject_process_reuse(self):
        def entry(pid, cpu, rss, pss):
            return dict(pid=pid, start_ticks=7, cpu_ns=cpu,
                        rss_kib=rss, pss_kib=pss, peak_rss_kib=rss+10)
        before = {'server': entry(10, 100, 20, 10), 'client-0': entry(11, 50, 8, 6)}
        after = {'server': entry(10, 300, 24, 11), 'client-0': entry(11, 150, 10, 7)}
        result = process_metrics.summarize(before, after, 10, True)
        self.assertEqual(result['server']['cpu_ns'], 20)
        self.assertEqual(result['clients']['cpu_ns'], 10)
        self.assertEqual(result['total']['cpu_ns'], 30)
        self.assertEqual((result['total']['rss_kib'], result['total']['pss_kib']), (34, 18))
        after['client-0']['start_ticks'] += 1
        with self.assertRaises(RuntimeError):
            process_metrics.summarize(before, after, 10, True)

    def test_actual_proc_reader_and_clock_are_bound_to_this_process(self):
        before = process_metrics.snapshot({'embedded': os.getpid()}, before=True)
        after = process_metrics.snapshot({'embedded': os.getpid()}, before=False)
        result = process_metrics.summarize(before, after, 1, False)
        self.assertGreaterEqual(result['embedded']['cpu_ns'], 0)
        self.assertGreater(result['embedded']['pss_kib'], 0)
        self.assertIn('steal', process_metrics.system_snapshot()['cpu_ticks'])

    def test_actual_byte_budget_signals_once_and_retains_checks(self):
        class Child:
            pid = 321
            signals = []
            def poll(self): return None
            def send_signal(self, value): self.signals.append(value)
        with tempfile.TemporaryDirectory() as raw:
            directory = Path(raw)
            (directory/'state.wal').write_bytes(b'x' * 8192)
            child = Child()
            watch = measurement.WalBudget(directory, 4096, [child], True)
            watch(force=True)
            watch(force=True)
            watch.save()
            self.assertEqual(child.signals, [signal.SIGUSR1])
            record = json.loads((directory/'wal-budget.json').read_text())
            self.assertEqual(record['stop']['reason'], 'owned bytes')
            self.assertEqual(len(record['samples']), 1)
            self.assertGreaterEqual(record['samples'][0]['logical'], 8192)

    def test_all_python_inputs_parse(self):
        for source in Path(__file__).parent.glob('*.py'):
            ast.parse(source.read_text(), filename=str(source))


if __name__ == '__main__':
    unittest.main()
