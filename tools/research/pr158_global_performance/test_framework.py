"""Synthetic runner controls and Git-only plans; no product compilation or execution."""
import contextlib
import copy
import io
import json
import os
from pathlib import Path
import tempfile
import time
from types import SimpleNamespace
import unittest
from unittest import mock

import framework as f

CANDIDATE = '7b434a55b2d6718453ed5857234efed7c9eda8cb'
PAIRED_BASELINE = 'e2bdf516a56862c7798bd9b96a7ad15668a1517a'


def sample(role, block, cell, ratio=1):
    value = dict(role=role, block=block, mode='memory', surface=cell['surface'],
        final_state_verified=True, reopen_verified=False, minimum_batches_met=True,
        time_target_met=True, tail_sample_target_met=False, hit_batch_cap=False,
        hit_wal_budget=False, batch_cap_per_client=1000000, samples=[{'batches': 1000}])
    value.update({metric: 1000.0 for metric in f.metrics_for(cell['surface'])})
    value['cpu_ns'] *= ratio
    return value


def compiler_command(crate, kind, *, cgu='1', lto='thin', features=None):
    expected = {'core': ['fixed-clock'], 'server': ['default', 'lua']}
    features = features if features is not None else expected['core' if crate == 'nazo_state' else 'server']
    cfg = ' '.join('--cfg '+repr('feature="'+value+'"') for value in features)
    code = '-C linker-plugin-lto' if kind == 'lib' else '-C lto='+lto
    return ('Running `/compiler/rustc --crate-name '+crate+' --crate-type '+kind+
            ' -C opt-level=3 -C codegen-units='+cgu+' -C debuginfo=1 '+code+' '+cfg+' src.rs`')


class FrameworkTests(unittest.TestCase):
    def test_executed_profile_and_features_are_required(self):
        features = {'core': ['fixed-clock'], 'server': ['default', 'lua']}
        good = [compiler_command('nazo_state', 'lib'), compiler_command('nazo_state_server', 'lib'),
                compiler_command('nazo_state_server', 'bin')]
        self.assertEqual(len(f.first_party_commands('\n'.join(good), features)), 3)
        multiline = "Running `CARGO_PKG_DESCRIPTION='unrelated first line\nsecond line' third-party-build-script`\n"
        self.assertEqual(len(f.first_party_commands(multiline+'\n'.join(good), features)), 3)
        with self.assertRaises(ValueError):
            f.first_party_commands("Running `rustc --crate-name nazo_state --crate-type lib 'unterminated`", features)
        bad = [good[:2], good+[good[0]],
               good[:2]+[compiler_command('nazo_state_server', 'bin', cgu='128')],
               good[:2]+[compiler_command('nazo_state_server', 'bin', lto='off')],
               good[:2]+[compiler_command('nazo_state_server', 'bin', features=['default'])]]
        for lines in bad:
            with self.subTest(lines=lines), self.assertRaises(RuntimeError):
                f.first_party_commands('\n'.join(lines), features)
        deferred = '\n'.join(good).replace('-C linker-plugin-lto', '-C linker-plugin-lto -C embed-bitcode=no')
        self.assertEqual(len(f.first_party_commands(deferred, features)), 3)

    def test_low_tail_count_is_descriptive_but_execution_and_budget_failures_are_not(self):
        cell = f.contracts.panel('main-native-tcp', 'memory')[0]
        roles = ['baseline_a', 'baseline_b']
        rows = [sample(role, block, cell) for block in range(4) for role in roles]
        report = f.pair_report(rows, roles, cell)
        self.assertTrue(report['valid'])
        self.assertFalse(report['tail_sample_target_met'])
        self.assertEqual(f.aa_reasons(report), [])
        for field, value in [('time_target_met', False), ('hit_wal_budget', True),
                             ('minimum_batches_met', False), ('final_state_verified', False)]:
            changed = copy.deepcopy(rows)
            changed[0][field] = value
            with self.subTest(field=field):
                self.assertTrue(f.aa_reasons(f.pair_report(changed, roles, cell)))
        changed = copy.deepcopy(rows)
        changed[0]['samples'][0]['batches'] = 999
        self.assertTrue(f.aa_reasons(f.pair_report(changed, roles, cell)))

    def test_missing_duplicate_and_nonfinite_evidence_is_not_silently_accepted(self):
        cell = f.contracts.panel('main-native-tcp', 'memory')[0]
        roles = ['baseline_a', 'baseline_b']
        rows = [sample(role, block, cell) for block in range(4) for role in roles]
        self.assertFalse(f.pair_report(rows[:-1], roles, cell)['complete'])
        with self.assertRaises(ValueError):
            f.pair_report(rows+[rows[0]], roles, cell)
        for value in (float('nan'), float('inf'), 0.0, -1.0):
            changed = copy.deepcopy(rows)
            changed[0]['cpu_ns'] = value
            with self.subTest(value=value), self.assertRaises(RuntimeError):
                f.pair_report(changed, roles, cell)

    def test_tcp_client_and_total_cpu_are_actual_aa_metrics(self):
        cell = next(cell for cell in f.contracts.panel('main-native-tcp', 'memory') if cell['surface'] == 'tcp4')
        roles = ['baseline_a', 'baseline_b']
        for metric in ('clients_cpu_ns', 'total_cpu_ns'):
            rows = [sample(role, block, cell) for block in range(4) for role in roles]
            for row in rows:
                if row['role'] == 'baseline_b':
                    row[metric] = 1200
            self.assertTrue(any(metric in reason for reason in f.aa_reasons(f.pair_report(rows, roles, cell))))

    def test_recovery_requires_48_distinct_actual_sigkills(self):
        lines = []
        for mode, disabled in [('sync', 'false'), ('sync', 'true'), ('sync-group', 'false')]:
            for barrier in ('false', 'true'):
                for shared in ('false', 'true'):
                    for width in (4096, 16384, 65536, 65537):
                        keys = 1 if shared == 'true' else 4
                        lines.append(f'mode={mode} disable_group={disabled} explicit_barrier={barrier} shared={shared} width={width} recovered_keys={keys} writers=4 waves=3 crash_signal=9')
        self.assertEqual(len(f.recovery_cases('\n'.join(lines))), 48)
        for bad in ('\n'.join(lines[:-1]), '\n'.join(lines).replace('crash_signal=9', 'crash_signal=0', 1),
                    '\n'.join(lines).replace(' crash_signal=9', ''), '\n'.join(lines+[lines[0]])):
            with self.assertRaises(RuntimeError):
                f.recovery_cases(bad)

    def test_signal_and_driver_environment_is_not_inherited(self):
        with tempfile.TemporaryDirectory() as raw, mock.patch.dict(os.environ, {'WAL_BUDGET_SIGNAL': 'injected', 'REQUEST_BYTE_LIMIT': '7', 'CARGO_PROFILE_RELEASE_LTO': 'off'}):
            study = f.Study(SimpleNamespace(output=Path(raw)/'output', work=Path(raw)/'work', build_jobs=2))
            for name in ('WAL_BUDGET_SIGNAL', 'REQUEST_BYTE_LIMIT', 'CARGO_PROFILE_RELEASE_LTO'):
                self.assertNotIn(name, study.env)
                self.assertIn(name, study.environment['removed_inherited_keys'])

    def test_phase_order_zero_ab_rejection_and_shared_read_configuration(self):
        with tempfile.TemporaryDirectory() as raw:
            study = object.__new__(f.Study)
            study.output, study.storage = Path(raw), Path(raw)/'storage'
            study.storage.mkdir()
            study.started = time.monotonic()
            study.args = SimpleNamespace(budget_seconds=600)
            study.state, study.rows = {}, {}
            study.plan_sha256 = 'synthetic-controller-only-not-performance-evidence'
            study.topology = {'server_cpus': [0], 'client_cpus': [1]}
            native = f.contracts.panel('main-native-tcp', 'memory')[0]
            shared = f.contracts.panel('main-native-tcp', 'memory')[-1]
            cells = [dict(shared, id='good', workload='get'), dict(native, id='bad', workload='set')]
            study.plan = {'cells': cells, 'sources': {'baseline': {'sha': 'a'*40}, 'candidate': {'sha': 'b'*40}},
                          'schedule': f.contracts.balanced_schedule(cells)}
            study.manifests = {role: {'identity': role, 'binaries': {'wire-driver': {'path': 'same-wire-elf', 'sha256': 'd'*64}}}
                               for role in ('baseline', 'candidate')}
            calls = []
            class Fake:
                @staticmethod
                def run_cell(options, manifest, wire, case, role, block, output):
                    cell = next(cell for cell in cells if cell['workload'] == case[2])
                    calls.append((role, cell['id'], manifest['identity'], wire, options.shared_reads, options.timeout))
                    return sample(role, block, cell, 1.2 if role == 'baseline_b' and cell['id'] == 'bad' else 1)
            with contextlib.redirect_stdout(io.StringIO()):
                aa = study.phase('aa', Fake)
                eligible = {report['cell']['id'] for report in aa if not report['aa_reasons']}
                self.assertEqual(eligible, {'good'})
                ab = study.phase('ab', Fake, eligible)
            self.assertEqual(len(calls), 24)
            self.assertTrue(all(call[0].startswith('baseline_') for call in calls[:16]))
            self.assertTrue(all(not call[0].startswith('baseline_') for call in calls[16:]))
            self.assertEqual(next(report for report in ab if report['cell']['id'] == 'bad')['observed_rows'], 0)
            self.assertEqual(next(report for report in ab if report['cell']['id'] == 'good')['observed_rows'], 8)
            self.assertTrue(all(call[2] == 'baseline' for call in calls[:16]))
            self.assertEqual(len({call[3] for call in calls}), 1)
            self.assertTrue(all(call[4] == (call[1] == 'good') for call in calls))
            skips = [json.loads(line) for line in (Path(raw)/'measurements/ab/attempts.jsonl').read_text().splitlines()
                     if 'skipped-aa-ineligible' in line]
            self.assertEqual(len(skips), 8)

    def test_compiler_resource_wrapper_preserves_an_original_failure(self):
        import sys
        with tempfile.TemporaryDirectory() as raw:
            study = f.Study(SimpleNamespace(output=Path(raw)/'output', work=Path(raw)/'work',
                                           build_jobs=2, budget_seconds=60))
            with self.assertRaises(RuntimeError):
                study.command('cargo-controller-only', [sys.executable, '-c',
                    "import sys;print('original failure',file=sys.stderr);raise SystemExit(7)"])
            receipt = json.loads(next((Path(raw)/'output/commands').glob('*.json')).read_text())
            self.assertEqual(receipt['exit'], 7)
            self.assertIn('memory_before', receipt)
            self.assertIn('memory_after', receipt)
            error = Path(raw)/'output'/receipt['stderr']['path']
            self.assertEqual(error.read_text(), 'original failure\n')
            if 'launch_command' in receipt:
                self.assertIn('resources', receipt)

    def test_five_initial_panels_are_frozen_to_the_verified_candidate(self):
        config = json.loads((f.HERE/'initial-frozen-runs.json').read_text())
        self.assertEqual(config['schema'], 'pr158-global-default-v1')
        self.assertEqual(len(config['runs']), 5)
        self.assertEqual({row['candidate'] for row in config['runs']}, {CANDIDATE})
        self.assertEqual({(row['comparison'], row['segment']) for row in config['runs']},
            {('main-native-tcp', mode) for mode in ('memory', 'write', 'sync', 'large')} |
            {('pr-commands-request', 'api')})
        self.assertTrue(all(row['paired_baseline'] == '' for row in config['runs']))
        self.assertTrue(all(row['budget_seconds'] == 14400 for row in config['runs']))

    def test_all_four_comparisons_have_the_exact_frozen_panels(self):
        expected = {'memory': 22, 'write': 19, 'sync': 19, 'large': 4, 'api': 6}
        for comparison in f.COMPARISONS:
            segments = ['api'] if f.contracts.uses_commands(comparison) else ['memory', 'write', 'sync', 'large']
            for segment in segments:
                with self.subTest(comparison=comparison, segment=segment):
                    plan = f.contracts.make_plan(f.ROOT, CANDIDATE, comparison, segment,
                        paired_baseline=PAIRED_BASELINE if comparison.startswith('paired-') else None)
                    self.assertEqual(len(plan['cells']), expected[segment])
                    self.assertEqual(len(plan['schedule']), expected[segment]*16)
                    self.assertEqual(plan['available_comparison_surfaces'], sorted({cell['surface'] for cell in plan['cells']}))
                    for cell in plan['cells']:
                        self.assertEqual(cell['max_wal_mib'], 4096)
                        self.assertEqual(cell['ms'], 1000 if cell['mode'] == 'write' else 5000)
                        self.assertEqual(cell['max_ms'], 120000 if cell['mode'] == 'sync' else 20000)
                        self.assertEqual(cell['min_batches'], 1000)
                        self.assertEqual(cell['tail_min_batches'], 10000)


if __name__ == '__main__':
    unittest.main()
