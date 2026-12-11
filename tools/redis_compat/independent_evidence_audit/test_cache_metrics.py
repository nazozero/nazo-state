"""Synthetic protocol counterexamples. No archived experiment or product runs."""
import argparse
from collections import Counter
import copy
import json
import os
from pathlib import Path
import sys
import tempfile
import unittest

import cache_metrics as m

P = None
MEM = {'rss_kib': 4096, 'pss_kib': 2048, 'threads': 3}


def setUpModule():
    global P
    if P is None:
        path = Path(os.environ.get('CACHE_METRICS_PROTOCOL', str(Path(__file__).resolve().parent.parent / 'cache_protocol.json')))
        P = m.read(path)
    if m.hashlib.sha256(m.canonical(P)).hexdigest() != m.PROTOCOL_CANONICAL_SHA256:
        raise RuntimeError('controls require the original frozen protocol; set CACHE_METRICS_PROTOCOL')


def fixture(path='embedded', mode='memory', workload='cache_probe', count=10000):
    prefixes = {
        'cache_get': [], 'cache_get_catalog': [('catalog', {'command': 1, 'command_count': 1})],
        'cache_unique': [], 'cache_pinned4': [('preload', {'script_load': 4})],
        'cache_pinned3584': [('preload', {'script_load': 3584})],
        'cache_pinned3585': [('preload', {'script_load': 3585})],
        'cache_mixed': [('preload', {'script_load': 128, 'eval': 500})],
        'cache_hot': [('preload', {'eval': 500})], 'cache_round_robin': [('preload', {'eval': 500})],
        'cache_skew': [('preload', {'eval': 500})], 'cache_probe': [('preload', {'eval': 500})],
        'cache_history': [('history_fill', {'eval': 500}), ('history_pin', {'script_load': 500}),
                          ('history_refill', {'eval': 500}), ('history_evict', {'eval': 500}),
                          ('history_flush', {'flush': 1, 'exists_miss': 1}), ('history_idle', {}),
                          ('history_reseed', {'eval': 1})]}
    ordinary = workload in ('cache_get', 'cache_get_catalog')
    def steps(start, length):
        if ordinary:
            return {'get': length}
        if workload == 'cache_unique':
            return {'eval': length}
        if workload != 'cache_probe':
            return {'evalsha': length}
        trace = ('evalsha', 'exists_hit', 'evalsha_miss', 'eval', 'exists_miss', 'evalsha_miss')
        return dict(Counter(trace[tick % 6] for tick in range(start, start + length)))
    sequence = [('open', {}), ('setup', {'set': 1})] + prefixes[workload]
    sequence += [('cold', steps(0, 1)), ('warmup', steps(1, 32)), ('measure', steps(33, count)), ('verify', {'get': 1})]
    if path == 'embedded':
        sequence.append(('native_verify', {}))
    sequence.append(('close', {}))
    if path == 'embedded' and mode != 'memory':
        sequence += [('reopen', {'get': 1}), ('reopen_close', {})]
    phases = []
    for index, (name, kinds) in enumerate(sequence):
        driver_before = (index + 1) * 100000
        server_before = (index + 1) * 200000 if path == 'tcp' else None
        cpu = {'driver_before_ns': driver_before, 'driver_after_ns': driver_before + 50000, 'driver_ns': 50000,
               'server_before_ns': server_before, 'server_after_ns': server_before + 40000 if path == 'tcp' else None,
               'server_ns': 40000 if path == 'tcp' else None, 'total_ns': 90000 if path == 'tcp' else 50000}
        memory = {'driver': dict(MEM), 'server': dict(MEM) if path == 'tcp' else None}
        phases.append({'name': name, 'wall_ns': 5*m.NS if name == 'measure' else 500_000_000 if name == 'history_idle' else 1_000_000,
                       'cpu': cpu, 'memory_before': copy.deepcopy(memory), 'memory_after': memory,
                       'commands': sum(kinds.values()), 'successful_lua_commands': kinds.get('eval', 0)+kinds.get('evalsha', 0),
                       'retained_samples_bytes': 16*sum(kinds.values()),
                       'kinds': {kind: {'samples': n, 'checked_replies': n, 'histogram_ns': [[10, n]]} for kind, n in kinds.items()}})
    life_driver = (len(phases) + 2) * 100000
    life_server = (len(phases) + 2) * 200000 if path == 'tcp' else 0
    life = {'wall_ns': sum(item['wall_ns'] for item in phases) + 1_000_000,
            'cpu': {'driver_before_ns': 0, 'driver_after_ns': life_driver, 'driver_ns': life_driver,
                    'server_before_ns': 0 if path == 'tcp' else None,
                    'server_after_ns': life_server if path == 'tcp' else None,
                    'server_ns': life_server if path == 'tcp' else None, 'total_ns': life_driver + life_server},
            'memory_before': copy.deepcopy(phases[0]['memory_before']), 'memory_after': copy.deepcopy(phases[-1]['memory_after'])}
    terminal = None if ordinary else sum(item['successful_lua_commands'] for item in phases)
    result = {'schema': 'pr158.lua-cache-bench.v1', 'status': 'ok', 'path': path, 'mode': mode, 'workload': workload,
              'protocol': 'RESP2', 'resp': 2, 'seed': 15806, 'requested_seconds': 5.0, 'requested_min_commands': 10000,
              'warmup_commands': 32, 'cold_commands': 1, 'all_replies_verified': True,
              'pids': {'driver': 101, 'server': 202 if path == 'tcp' else None},
              'expected_counter': terminal, 'final_nonce': terminal, 'final_value': P['ordinary_value'] if ordinary else str(terminal),
              'catalog_verified': workload == 'cache_get_catalog', 'connection_info_commands': 1 if path == 'tcp' else 0,
              'script_fixture_capacity_bytes': 1024, 'phases': phases, 'lifecycle': life}
    expected = {'cell': 0, 'block': 0, 'role': 'parent', 'path': path, 'mode': mode, 'workload': workload}
    outer = {'wall_ns': life['wall_ns'] + 10_000_000,
             'parent_cpu_before_ns': 0, 'parent_cpu_after_ns': 500000,
             'children_cpu_before': {'user_seconds': 0.0, 'system_seconds': 0.0},
             'children_cpu_after': {'user_seconds': (life_driver + life_server + 5_000_000) / m.NS, 'system_seconds': 0.0}}
    def server(start, length, pid):
        return {'pid': pid, 'before_spawn_ns': start, 'after_spawn_ns': start+10, 'ready_ns': start+100,
                'before_shutdown_ns': start+length-100, 'closed_ns': start+length,
                'spawn_to_public_ready_ns': 100, 'shutdown_ns': 100,
                'smaps_after_ready': 'Rss: 4096 kB\nPss: 2048 kB\n',
                'smaps_before_shutdown': 'Rss: 8192 kB\nPss: 4096 kB\n',
                'status_after_ready': 'Threads: 3\n', 'status_before_shutdown': 'Threads: 4\n'}
    first = server(1000000, life['wall_ns']+1000000, 202) if path == 'tcp' else None
    reopen = {'server': server(first['closed_ns']+1000, 1000000, 303)} if path == 'tcp' and mode != 'memory' else None
    row = {**expected, 'status': 'ok', 'result': result, 'server': first, 'reopen': reopen, 'cell_lifecycle': outer}
    return row, expected


def numerical_observations(throughput_ratios=None):
    rows = []
    first_case = m.inventory(P)[0]
    for planned in m.schedule(P):
        metrics = {key: 100.0 for key in m.PRIMARY}
        if throughput_ratios and planned['role'] == 'peer' and all(planned[k] == first_case[k] for k in m.CASE):
            metrics['commands_per_second'] *= throughput_ratios[planned['block']]
        rows.append({**planned, 'metrics': metrics})
    return rows


def coordinator(passed, cases):
    commands = []
    for index, name in enumerate(('cache-aa-panel', 'cache-aa-analysis', *(() if not passed else ('cache-ab-panel', 'cache-ab-analysis', 'cache-full-comparison')))):
        commands.append({'name': name, 'exit_code': 0,
                         'started': f'2026-12-11T00:00:{index*2:02d}+00:00',
                         'finished': f'2026-12-11T00:00:{index*2+1:02d}+00:00'})
    return {'status': 'complete' if passed else 'inconclusive', 'cache_ab_started': passed,
            'panel_order': ['cache-aa', 'cache-ab'] if passed else ['cache-aa'],
            'cache_aa_gate': {'ab_allowed': passed, 'failed_cases': [item['case'] for item in cases if not item['aa_passed']]},
            'commands': commands}


class CountsAndHistograms(unittest.TestCase):
    def test_plan_has_exact_32_by_six_balanced_pairs(self):
        plan = m.schedule(P)
        self.assertEqual(len(plan), 384)
        self.assertEqual(len(m.inventory(P)), 32)
        for case in m.inventory(P):
            rows = [row for row in plan if all(row[k] == case[k] for k in m.CASE)]
            self.assertEqual(len(rows), 12)
            self.assertEqual(Counter(min([row for row in rows if row['block'] == block],key=lambda row:row['cell'])['role'] for block in range(6)),
                             {'parent': 3, 'peer': 3})

    def test_probe_continues_from_tick_33_with_hand_counted_kinds(self):
        self.assertEqual(m.trace_counts('cache_probe', 0, 1), {'evalsha': 1})
        self.assertEqual(m.trace_counts('cache_probe', 1, 32), {'evalsha': 5, 'eval': 5, 'exists_hit': 6, 'exists_miss': 5, 'evalsha_miss': 11})
        self.assertEqual(m.trace_counts('cache_probe', 33, 10000), {'evalsha': 1667, 'eval': 1667, 'exists_hit': 1666, 'exists_miss': 1667, 'evalsha_miss': 3333})

    def test_nearest_rank_boundary_does_not_interpolate_tail(self):
        self.assertEqual(m.distribution({1: 9900, 100000: 100})['p99_ns'], 1)
        self.assertEqual(m.distribution({1: 9899, 100000: 101})['p99_ns'], 100000)

    def test_overall_floor_cannot_qualify_small_kind_population(self):
        self.assertTrue(m.distribution({1: 10000})['p99_reporting_floor_met'])
        small = m.distribution({1: 5000})
        self.assertFalse(small['p99_reporting_floor_met']); self.assertIn('descriptive', small['p99_scope'])

    def test_malformed_or_truncated_frequency_tables_are_rejected(self):
        for raw in ([[1, 1], [1, 1]], [[2, 1], [1, 1]], [[1.0, 2]], [[True, 2]], [[1, 0]], [[1, -2]], [[1, 1]]):
            with self.subTest(raw=raw), self.assertRaises(m.EvidenceError):
                m.frequency(raw, 2, m.Audit(), 'counterexample')

    def test_duplicate_and_nonfinite_json_are_rejected(self):
        for raw in ('{"x":1,"x":2}', '{"x":NaN}', '{"x":Infinity}'):
            with self.subTest(raw=raw), self.assertRaises(m.EvidenceError):
                m.parse(raw)


class CellControls(unittest.TestCase):
    def check(self, row, expected):
        return m.validate_cell(row, expected, P, m.Audit())

    def test_all_32_legal_public_shapes_and_phase_ledgers(self):
        for case in m.inventory(P):
            with self.subTest(case=case):
                row, expected = fixture(**case)
                value = self.check(row, expected)
                self.assertEqual(len(value['phases']), len(row['result']['phases']))

    def test_probe_terminal_includes_preload_cold_warmup_and_measure(self):
        row, expected = fixture()
        self.assertEqual(self.check(row, expected)['terminal_counter'], 3845)

    def test_measure_tick_reset_cannot_hide_probe_misses(self):
        row, expected = fixture()
        phase = next(item for item in row['result']['phases'] if item['name'] == 'measure')
        for kind, count in m.trace_counts('cache_probe', 0, 10000).items():
            phase['kinds'][kind] = {'samples': count, 'checked_replies': count, 'histogram_ns': [[10, count]]}
        with self.assertRaisesRegex(m.EvidenceError, 'missing replies'):
            self.check(row, expected)

    def test_script_load_is_not_a_successful_lua_execution(self):
        row, expected = fixture(workload='cache_pinned4')
        next(item for item in row['result']['phases'] if item['name'] == 'preload')['successful_lua_commands'] = 4
        with self.assertRaisesRegex(m.EvidenceError, 'Lua executions'):
            self.check(row, expected)

    def test_nonce_cannot_ignore_preparation(self):
        row, expected = fixture(workload='cache_mixed')
        row['result']['final_nonce'] -= 500
        with self.assertRaisesRegex(m.EvidenceError, 'terminal counter/nonce'):
            self.check(row, expected)

    def test_missing_preload_or_history_stage_is_rejected(self):
        for workload, name in [('cache_hot', 'preload'), ('cache_history', 'history_pin')]:
            row, expected = fixture(workload=workload)
            row['result']['phases'] = [item for item in row['result']['phases'] if item['name'] != name]
            with self.subTest(workload=workload), self.assertRaisesRegex(m.EvidenceError, 'lifecycle phase'):
                self.check(row, expected)

    def test_history_idle_cost_cannot_be_shortened(self):
        row, expected = fixture(workload='cache_history')
        next(item for item in row['result']['phases'] if item['name'] == 'history_idle')['wall_ns'] = 499999999
        with self.assertRaisesRegex(m.EvidenceError, '500ms'):
            self.check(row, expected)

    def test_both_duration_and_count_are_required(self):
        row, expected = fixture(count=9999)
        with self.assertRaises(m.EvidenceError): self.check(row, expected)
        row, expected = fixture()
        next(item for item in row['result']['phases'] if item['name'] == 'measure')['wall_ns'] = 5*m.NS-1
        with self.assertRaisesRegex(m.EvidenceError, 'five seconds'):
            self.check(row, expected)

    def test_embedded_cpu_cannot_count_a_fake_second_process(self):
        row, expected = fixture()
        row['result']['phases'][0]['cpu']['server_ns'] = 0
        with self.assertRaisesRegex(m.EvidenceError, 'one process'):
            self.check(row, expected)

    def test_cpu_delta_must_match_its_original_counters(self):
        row, expected = fixture()
        row['result']['phases'][0]['cpu']['driver_ns'] += 1
        with self.assertRaisesRegex(m.EvidenceError, 'raw counters'):
            self.check(row, expected)

    def test_outer_and_inner_cpu_are_alternative_ledgers(self):
        row, expected = fixture(path='tcp')
        value = self.check(row, expected)
        self.assertEqual(value['metrics']['complete_cell.cpu_ns'],
                         value['metrics']['complete_cell.children_cpu_ns'] + value['metrics']['complete_cell.runner_cpu_ns'])
        self.assertNotEqual(value['metrics']['complete_cell.cpu_ns'],
                            value['metrics']['complete_cell.children_cpu_ns'] + value['metrics']['complete_cell.runner_cpu_ns'] + value['lifecycle']['cpu']['total'])

    def test_outer_cpu_cannot_omit_observed_work(self):
        row, expected = fixture(path='tcp')
        row['cell_lifecycle']['children_cpu_after']['user_seconds'] = 0
        with self.assertRaisesRegex(m.EvidenceError, 'omits inner work'):
            self.check(row, expected)

    def test_memory_and_observer_buffers_remain_visible(self):
        row, expected = fixture()
        value = self.check(row, expected)
        self.assertEqual(value['phases']['measure']['retained_samples_bytes'], 160000)
        self.assertEqual(value['phases']['measure']['memory_after']['driver']['rss_kib'], 4096)
        row['result']['phases'][0]['memory_after']['driver']['pss_kib'] = 9000
        with self.assertRaisesRegex(m.EvidenceError, 'PSS exceeds RSS'):
            self.check(row, expected)

    def test_partial_and_unchecked_replies_never_enter_statistics(self):
        for corruption in ('partial', 'unchecked'):
            row, expected = fixture()
            if corruption == 'partial': row['status'] = 'partial'
            else: row['result']['phases'][1]['kinds']['set']['checked_replies'] = 0
            with self.subTest(corruption=corruption), self.assertRaises(m.EvidenceError):
                self.check(row, expected)


class OriginalGateControls(unittest.TestCase):
    def test_original_median_gate_retains_adverse_order_pairs_without_new_threshold(self):
        ratios = [.8870, 1.1242, .7191, 1.2460, .8479, 1.3202]
        cases = m.paired(numerical_observations(ratios), P, 'AA', m.Audit())
        first = cases[0]
        self.assertTrue(first['aa_passed'])
        self.assertEqual(len(first['pairs']), 6)
        self.assertAlmostEqual(first['metrics']['commands_per_second']['median'], 1.0056)
        self.assertFalse(first['order_sensitivity']['changes_original_gate'])
        orders = first['order_sensitivity']['metrics']['commands_per_second']
        self.assertLess(orders['parent_first']['median'], .95)
        self.assertGreater(orders['peer_first']['median'], 1.05)

    def test_all_four_original_main_gates_are_required(self):
        for metric in m.PRIMARY:
            rows = numerical_observations()
            first = m.inventory(P)[0]
            for row in rows:
                if row['role'] == 'peer' and all(row[key] == first[key] for key in m.CASE):
                    row['metrics'][metric] *= 1.25
            with self.subTest(metric=metric):
                self.assertFalse(m.paired(rows, P, 'AA', m.Audit())[0]['aa_passed'])

    def test_zero_denominator_is_not_silently_dropped(self):
        rows = numerical_observations(); first = m.inventory(P)[0]
        next(row for row in rows if row['role'] == 'parent' and all(row[key] == first[key] for key in m.CASE))['metrics']['commands_per_second'] = 0
        result = m.paired(rows, P, 'AA', m.Audit())[0]
        self.assertFalse(result['aa_passed'])
        self.assertEqual(result['metrics']['commands_per_second']['undefined_pairs'], 1)
        self.assertEqual(len(result['pairs']), 6)

    def test_missing_or_duplicate_pair_is_not_accepted(self):
        rows = numerical_observations()
        for changed in (rows[:-1], rows + rows[:1]):
            with self.assertRaises(m.EvidenceError): m.paired(changed, P, 'AA', m.Audit())

    def test_aa_failure_is_valid_inconclusive_with_all_aa_and_no_ab(self):
        cases = m.paired(numerical_observations([.7]*6), P, 'AA', m.Audit())
        with tempfile.TemporaryDirectory() as directory:
            result = m.experiment_outcome(coordinator(False, cases), {'AA': {'cases': cases}}, Path(directory), m.Audit())
        self.assertEqual(result, ('inconclusive', False))

    def test_aa_failure_with_ab_files_or_execution_is_rejected(self):
        cases = m.paired(numerical_observations([.7]*6), P, 'AA', m.Audit())
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory); (path/'cache-ab').mkdir()
            with self.assertRaisesRegex(m.EvidenceError, 'AB evidence'):
                m.experiment_outcome(coordinator(False, cases), {'AA': {'cases': cases}}, path, m.Audit())

    def test_aa_success_needs_ab_after_complete_original_aa_analysis(self):
        cases = m.paired(numerical_observations(), P, 'AA', m.Audit())
        aa = {'cases': cases, 'finished_ns': 100, 'parent_elf': {'driver': 'same'}}
        ab = {'started_ns': 101, 'parent_elf': {'driver': 'same'}}
        manifest = coordinator(True, cases)
        with tempfile.TemporaryDirectory() as directory:
            self.assertEqual(m.experiment_outcome(manifest, {'AA': aa, 'AB': ab}, Path(directory), m.Audit()), ('complete', True))
            manifest['commands'][2]['started'] = '2026-12-11T00:00:02+00:00'
            with self.assertRaisesRegex(m.EvidenceError, 'before the completed'):
                m.experiment_outcome(manifest, {'AA': aa, 'AB': ab}, Path(directory), m.Audit())


class SavedSummaryControls(unittest.TestCase):
    def setUp(self):
        per_case = {}
        for case in m.inventory(P):
            row, planned = fixture(**case)
            per_case[tuple(case[key] for key in m.CASE)] = m.validate_cell(row, planned, P, m.Audit())
        observations = []
        for row in m.schedule(P):
            value = copy.deepcopy(per_case[tuple(row[key] for key in m.CASE)])
            value.update(row); observations.append(value)
        cases = m.paired(observations, P, 'AA', m.Audit())
        self.computed = {'comparison': 'AA', 'cases': cases, 'observations': observations,
                         'started_ns': 1, 'finished_ns': 20000000000000}
        self.make_declared()

    def make_declared(self):
        cases, observations = self.computed['cases'], self.computed['observations']
        self.declared = {'schema': 'pr158.lua-cache-analysis.v1', 'valid': True, 'errors': [],
                         'comparison': 'AA', 'expected_rows': 384, 'observed_rows': 384,
                         'started_ns': self.computed['started_ns'], 'finished_ns': self.computed['finished_ns'],
                         'cases': [], 'observations': [],
                         'aa_gate': {'ab_allowed': all(item['aa_passed'] for item in cases),
                                     'failed_cases': [item['case'] for item in cases if not item['aa_passed']]}}
        for case in cases:
            self.declared['cases'].append({'case': case['case'], 'complete': True,
                'aa_passed': case['aa_passed'], 'median_peer_over_parent': {key:value['median'] for key,value in case['metrics'].items()},
                'aa_metrics': copy.deepcopy(case['aa_original_gates']),
                'pairs': [{'block': pair['block'], 'complete': True, 'parent': copy.deepcopy(pair['parent']),
                           'peer': copy.deepcopy(pair['peer']), 'ratios': copy.deepcopy(pair['peer_over_parent'])}
                          for pair in case['pairs']]})
        # This is the original saved JSON shape, including the absence of an
        # observation.metrics field. All fixture latency samples are exactly 10ns.
        for observed in observations:
            phase_summary = {}
            for name, phase in observed['phases'].items():
                n = phase['commands']
                kinds = {kind:{'samples':value['samples'], 'checked_replies':value['samples'],
                    'p50_us':.01, 'p99_us':.01, 'max_us':.01,
                    'p99_sample_count_gate':value['samples']>=10000,
                    'p99_scope':'reporting floor met' if value['samples']>=10000 else 'descriptive only'}
                    for kind,value in phase['kinds'].items()}
                phase_summary[name] = {'commands':n, 'successful_lua_commands':phase['successful_lua_commands'],
                    'kinds':kinds,'inventory':{kind:value['samples'] for kind,value in phase['kinds'].items()},
                    'wall_ns':phase['wall_ns'],'cpu':phase['cpu'],'latency_sum_ns':10*n,
                    'p50_us':.01 if n else None,'p99_us':.01 if n else None,'max_us':.01 if n else None,
                    'p99_sample_count_gate':n>=10000}
            self.declared['observations'].append({**{key:observed[key] for key in m.PLAN},'valid':True,
                'measured_public_commands':observed['measured_commands'],
                'measured_successful_lua_commands':observed['measured_successful_lua_commands'],
                'phase_summary':phase_summary})

    def test_original_saved_analysis_shape_recomputes_without_importing_producer(self):
        m.check_declared_analysis(self.declared, self.computed, m.Audit())

    def test_saved_tail_qualification_cannot_claim_an_undersampled_kind(self):
        observed = next(item for item in self.declared['observations'] if item['workload']=='cache_probe')
        observed['phase_summary']['measure']['kinds']['evalsha']['p99_sample_count_gate'] = True
        with self.assertRaisesRegex(m.EvidenceError, 'kind count/tail'):
            m.check_declared_analysis(self.declared, self.computed, m.Audit())

    def test_saved_pair_or_gate_cannot_substitute_a_better_number(self):
        self.declared['cases'][0]['pairs'][0]['ratios']['commands_per_second'] = 2.0
        with self.assertRaisesRegex(m.EvidenceError, 'pair ratio differs'):
            m.check_declared_analysis(self.declared, self.computed, m.Audit())

    def test_saved_nearest_rank_tail_cannot_be_interpolated(self):
        self.declared['observations'][0]['phase_summary']['measure']['p99_us'] = .02
        with self.assertRaisesRegex(m.EvidenceError, 'nearest-rank quantile'):
            m.check_declared_analysis(self.declared, self.computed, m.Audit())

    def test_whole_file_panel_and_inconclusive_outcome_keep_all_384_rows(self):
        for fail_aa in (False, True):
            with self.subTest(fail_aa=fail_aa), tempfile.TemporaryDirectory() as directory:
                root = Path(directory); folder = root/'cache-aa'; folder.mkdir()
                observations, rows, child, parent = [], [], 0.0, 0
                for planned in m.schedule(P):
                    row, _ = fixture(**{key:planned[key] for key in m.CASE})
                    row.update(planned)
                    if fail_aa and planned['path']=='embedded' and planned['mode']=='memory' and planned['workload']=='cache_get' and planned['role']=='peer':
                        next(item for item in row['result']['phases'] if item['name']=='measure')['wall_ns'] += 3*m.NS
                        row['result']['lifecycle']['wall_ns'] += 3*m.NS
                        row['cell_lifecycle']['wall_ns'] += 3*m.NS
                    ledger = row['cell_lifecycle']; delta = ledger['children_cpu_after']['user_seconds']
                    ledger['children_cpu_before']['user_seconds'] = child
                    child += delta; ledger['children_cpu_after']['user_seconds'] = child
                    ledger['parent_cpu_before_ns'] = parent
                    parent += 500000; ledger['parent_cpu_after_ns'] = parent
                    observations.append(m.validate_cell(row, planned, P, m.Audit())); rows.append(row)
                finished = 1 + sum(row['cell_lifecycle']['wall_ns'] for row in rows) + m.NS
                self.computed = {'comparison':'AA','started_ns':1,'finished_ns':finished,
                    'observations':observations,'cases':m.paired(observations,P,'AA',m.Audit())}
                self.make_declared()
                binary = {'executables':{name:{'sha256':'d'*64} for name in ('driver','server')}}
                m.write(folder/'metadata.json',{'schema':'pr158.lua-cache-panel.v1','comparison':'AA','protocol':P,
                    'started_ns':1,'identities':{'parent':binary,'peer':copy.deepcopy(binary)}})
                m.write(folder/'plan.json',m.schedule(P))
                m.write(folder/'complete.json',{'status':'complete','cells':384,'no_retry':True,'finished_ns':finished})
                m.write(root/'cache-aa-analysis.json',self.declared)
                (folder/'runs.jsonl').write_text(''.join(json.dumps(row)+'\n' for row in rows))
                result = m.audit_panel(folder,'AA',P,m.Audit())
                self.assertEqual(result['cells'],384)
                self.assertEqual(all(case['aa_passed'] for case in result['cases']),not fail_aa)
                if fail_aa:
                    self.assertEqual(m.experiment_outcome(coordinator(False,result['cases']),{'AA':result},root,m.Audit()),('inconclusive',False))
                (folder/'runs.jsonl').write_text(''.join(json.dumps(row)+'\n' for row in rows[:-1]))
                with self.assertRaisesRegex(m.EvidenceError,'missing observations'):
                    m.audit_panel(folder,'AA',P,m.Audit())

    def test_compaction_preserves_every_pair_ratio_and_full_phase_observation(self):
        summary = {'panels':{'AA':copy.deepcopy(self.computed)}}
        phase_before = copy.deepcopy(summary['panels']['AA']['observations'][0]['phases'])
        metrics_before = copy.deepcopy(summary['panels']['AA']['cases'][0]['metrics'])
        m.compact_summary(summary)
        self.assertEqual(summary['panels']['AA']['observations'][0]['phases'],phase_before)
        self.assertEqual(summary['panels']['AA']['cases'][0]['metrics'],metrics_before)
        self.assertEqual(len(summary['panels']['AA']['cases'][0]['pairs']),6)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(add_help=False)
    parser.add_argument('--protocol', type=Path, required=True)
    args, remaining = parser.parse_known_args()
    P = m.read(args.protocol)
    if m.hashlib.sha256(m.canonical(P)).hexdigest() != m.PROTOCOL_CANONICAL_SHA256:
        raise SystemExit('controls require the original frozen protocol')
    unittest.main(argv=[sys.argv[0], *remaining])
