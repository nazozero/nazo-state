"""Positive and counterfactual controls with no producer-module imports."""
from collections import Counter
import copy
import csv
import json
from pathlib import Path
import tempfile
import unittest
from unittest import mock

import metrics as m
import panel
import audit_demand_metrics as cli

HERE = Path(__file__).resolve().parent
PROTOCOL = m.read_json(HERE / 'protocol.json')


def pulse_fixture(function=False, backlog=False, start=1_000_000_000_000):
    ready, epoch = start + 1000000, start + 21000000
    ordinary, latency = [], Counter()
    previous = epoch
    for index in range(30000):
        due = epoch + index * 200000
        sent = max(due + 100, previous)
        service = 30000000 if backlog and index == 10000 else 5000
        ack = sent + service; previous = ack
        ordinary.append([index, due, sent, ack]); latency[service] += 1
    first, hot = epoch + 2 * m.NS + 50, epoch + 4 * m.NS + 200
    specs = [(0, 'function_load', first, first + 2000000, 0),
             (0, 'fcall', first + 2000100, first + 3000000, 1),
             (1, 'fcall', hot, hot + 2000000, 2)] if function else [
             (0, 'eval', first, first + 3000000, 1), (1, 'eval', hot, hot + 2000000, 2)]
    events = [{'event': number, 'kind': kind, 'planned_ns': epoch + (number + 1) * 2 * m.NS,
               'send_ns': sent, 'ack_ns': ack, 'counter_after': counter, 'nonce': counter, 'reply_verified': True}
              for number, kind, sent, ack, counter in specs]
    histogram = {'get': latency}
    for event in events: histogram.setdefault(event['kind'], Counter())[event['ack_ns'] - event['send_ns']] += 1
    value = {'start_ready_ns': ready, 'epoch_ns': epoch, 'start_lead_ns': 20000000, 'count': 30000, 'interval_ns': 200000,
             'ordinary': ordinary, 'events': events, 'retained_arrivals_bytes': 960000,
             'first_event': {'start_ns': first, 'end_ns': specs[-2][3]},
             'hot_event': {'start_ns': hot, 'end_ns': specs[-1][3]},
             'first_spill': False, 'hot_start_late_ns': 200, 'drained_ns': ordinary[-1][3] + 1000000}
    end = value['drained_ns'] + 1000000
    return value, {'start_ns': start, 'end_ns': end, 'wall_ns': end - start}, histogram


def observed_pairs(case, ratios=None):
    repeat = 1 if case['family'] == 'steady' else 4
    case_id = m.case_inventory().index(case)
    values = {}
    for block in range(6):
        for rep in range(repeat):
            parent_first = (case_id + block + rep) % 2 == 0
            number = block * repeat + rep
            for role in ('parent', 'peer'):
                first = (role == 'parent') == parent_first
                row = {'cell': number * 2 + int(not first), 'order': int(not first)}
                metrics = {key: 100 for key in m.BOUNDS[case['family']]}
                if ratios is not None and role == 'peer': metrics['throughput_ops_s'] = 100 * ratios[number]
                values[(block, rep, role)] = row, metrics
    return values


def wire(value):
    if value is None: return b'$-1\r\n'
    if isinstance(value, list): return b'*' + str(len(value)).encode() + b'\r\n' + b''.join(wire(item) for item in value)
    return b'$' + str(len(value)).encode() + b'\r\n' + value + b'\r\n'


def report_fixture(case):
    """Independent public-operation roster; not derived from m.trace/phases."""
    family, path, mode, workload = (case[key] for key in m.FIELDS)
    behavior = {
        'demand_cold_ping': ('ping', False, 0), 'demand_cold_eval': ('eval', False, 1),
        'demand_cold_function': ('fcall', True, 1), 'demand_hot_get_unused': ('get', False, 0),
        'demand_hot_get_active': ('get', False, 1), 'demand_hot_eval': ('eval', False, 10033),
        'demand_hot_fcall': ('fcall', True, 10033), 'demand_pulse_eval': ('eval', False, 2),
        'demand_pulse_function': ('fcall', True, 2)}
    action, function, counter = behavior[workload]
    verify = Counter(get=1 if family == 'cold' else 2)
    if function: verify['function_list'] = 1
    if path == 'tcp': verify['info'] = 1
    roster = [('open', Counter())]
    if family == 'cold':
        roster.append(('first', Counter({('function_load' if function else action): 1})))
        if function: roster.append(('business_first', Counter(fcall=1)))
    else:
        preparation = Counter(set=2)
        if workload == 'demand_hot_get_active': preparation['eval'] = 1
        if workload == 'demand_hot_fcall': preparation['function_load'] = 1
        roster.append(('prepare', preparation))
        if family == 'steady': roster += [('cold', Counter({action: 1})), ('warmup', Counter({action: 32})), ('measure', Counter({action: 10000}))]
        else: roster.append(('pulse', Counter(get=30000, function_load=1, fcall=2) if function else Counter(get=30000, eval=2)))
    roster.append(('verify', verify))
    if path == 'embedded': roster.append(('native_verify', Counter()))
    roster.append(('close', Counter()))
    if path == 'embedded' and mode != 'memory': roster += [('reopen', verify), ('reopen_close', Counter())]
    mem = {'driver': {'rss_kib': 1000, 'pss_kib': 900, 'threads': 2},
           'server': {'rss_kib': 5000, 'pss_kib': 4000, 'threads': 3} if path == 'tcp' else None}

    def clocks(index, whole=False):
        d0, d1 = (0, (index + 2) * 10000) if whole else ((index + 1) * 10000, (index + 1) * 10000 + 1000)
        s0, s1 = ((0, (index + 2) * 20000) if whole else ((index + 1) * 20000, (index + 1) * 20000 + 2000)) if path == 'tcp' else (None, None)
        return {'driver_before_ns': d0, 'driver_after_ns': d1, 'driver_ns': d1 - d0,
                'server_before_ns': s0, 'server_after_ns': s1, 'server_ns': s1 - s0 if path == 'tcp' else None,
                'total_ns': d1 - d0 + (s1 - s0 if path == 'tcp' else 0)}
    stages, now, pulse_data = [], 1_000_000_000_000, None
    for index, (name, counts) in enumerate(roster):
        wall = 5 * m.NS if name == 'measure' else 1000000
        bins = {kind: Counter({1000: n}) for kind, n in counts.items()}
        if name == 'pulse':
            pulse_data, bracket, bins = pulse_fixture(function=function, start=now)
            pulse_data.update(first_after_memory=copy.deepcopy(mem), hot_after_memory=copy.deepcopy(mem)); wall = bracket['wall_ns']
        quiet = family == 'cold' and name in ('open', 'first', 'business_first')
        value = {'name': name, 'start_ns': now, 'end_ns': now + wall, 'wall_ns': wall,
                 'cpu': clocks(index), 'memory_before': None if quiet else copy.deepcopy(mem),
                 'memory_after': None if quiet else copy.deepcopy(mem), 'commands': sum(counts.values()),
                 'business_lua_commands': counts['eval'] + counts['fcall'], 'retained_samples_bytes': sum(counts.values()) * 40,
                 'kinds': {kind: {'samples': n, 'checked_replies': n, 'histogram_ns': [list(item) for item in sorted(bins[kind].items())]}
                           for kind, n in counts.items()}}
        if quiet: value['memory_observation'] = 'deferred_until_business_ack'
        stages.append(value); now += wall + 1000
    life = {'start_ns': stages[0]['start_ns'] - 1000, 'end_ns': now, 'wall_ns': now - stages[0]['start_ns'] + 1000,
            'cpu': clocks(len(stages), True), 'memory_before': None if family == 'cold' else copy.deepcopy(mem), 'memory_after': copy.deepcopy(mem)}
    if family == 'cold': life['memory_observation'] = 'initial_snapshot_deferred_until_business_ack'
    lib = [[b'library_name', b'pr158_d_demand', b'engine', b'LUA', b'functions',
            [[b'name', b'pr158_d_demand_run', b'flags', []]], b'library_code', PROTOCOL['sources']['function'].encode()]]
    terminal = {'counter': counter, 'counter_present': workload != 'demand_cold_ping', 'ordinary_present': family != 'cold',
                'function_present': function, 'native_verified': path == 'embedded',
                'counter_reply_hex': wire(None if workload == 'demand_cold_ping' else str(counter).encode()).hex(),
                'ordinary_reply_hex': wire(b'0123456789abcdef0123456789abcdef').hex() if family != 'cold' else None,
                'function_reply_hex': wire(lib).hex() if function else None}
    result = {'schema': 'pr158.lua-demand-bench.v1', 'status': 'ok', **case, 'protocol': 'RESP2', 'clock': 'CLOCK_MONOTONIC',
              'settings': {'seconds': 5., 'min_commands': 10000, 'warmup': 32, 'rate': 5000, 'window_commands': 10000,
                           'window_ns': 2000000000, 'seed': 15807, 'start_lead_ns': 20000000},
              'pids': {'driver': 100, 'server': 101 if path == 'tcp' else None}, 'constructor_start_ns': stages[0]['start_ns'],
              'phases': stages, 'lifecycle': life, 'terminal': terminal, 'final_nonce': counter, 'all_replies_verified': True,
              'reopen_terminal': copy.deepcopy(terminal) if path == 'embedded' and mode != 'memory' else None}
    raw = {value['name']: value for value in stages}
    if family == 'cold':
        for key, phase in [('first_request', 'first')] + ([('business_first_request', 'business_first')] if function else []):
            value = raw[phase]; result[key] = {'kind': next(iter(value['kinds'])), 'send_ns': value['start_ns'] + 100,
                'ack_ns': value['start_ns'] + 1100, 'reply_verified': True}
        result['cold_after_memory'] = {'observed_ns': raw['business_first' if function else 'first']['end_ns'] + 100, 'memory': copy.deepcopy(mem)}
    if pulse_data is not None: result['pulse'] = pulse_data

    def server(lifecycle, pid, quiet=False):
        value = {'pid': pid, 'port': 7000, 'status': 'closed', 'normal_shutdown': True, 'exit_code': 0,
                 'shutdown_eof': True, 'shutdown_reply_hex': '', 'exit_before_shutdown': None,
                 'readiness': 'stdout-listener-line', 'readiness_public_commands': 0,
                 'shutdown_request_hex': wire([b'SHUTDOWN', b'NOW']).hex(),
                 'before_spawn_ns': lifecycle['start_ns'] - 200000, 'after_spawn_ns': lifecycle['start_ns'] - 190000,
                 'ready_ns': lifecycle['start_ns'] - 100000, 'before_shutdown_ns': lifecycle['end_ns'] + 100000,
                 'closed_ns': lifecycle['end_ns'] + 200000, 'spawn_to_stdout_ready_ns': 100000, 'shutdown_ns': 100000}
        if quiet: value.update(smaps_after_ready=None, status_after_ready=None, ready_memory_observation='deferred_until_business_ack')
        return value
    row = {'schema': 'pr158.lua-demand-row.v1', 'status': 'ok', **case, 'comparison': 'AA', 'cell': 0,
           'block': 0, 'rep': 0, 'pair_index': 0, 'order': 0, 'role': 'parent', 'server': None, 'reopen': None,
           'cell_lifecycle': {'start_ns': life['start_ns'] - 300000, 'end_ns': life['end_ns'] + 300000,
                'wall_ns': life['wall_ns'] + 600000, 'children_cpu_before': {'user_seconds': 0, 'system_seconds': 0},
                'children_cpu_after': {'user_seconds': .0005, 'system_seconds': .0005},
                'parent_cpu_before_ns': 0, 'parent_cpu_after_ns': 100}}
    recovered = None
    if path == 'tcp':
        row['server'] = server(life, 101, family == 'cold')
        if mode != 'memory':
            begin = row['server']['closed_ns'] + 300000
            phase, close = copy.deepcopy(raw['verify']), copy.deepcopy(raw['close'])
            for index, value in enumerate((phase, close)):
                value.update(name='reopen' if index == 0 else 'reopen_close', start_ns=begin + index * 1001000,
                             end_ns=begin + index * 1001000 + 1000000, wall_ns=1000000, cpu=clocks(index))
            second_life = {'start_ns': begin - 1000, 'end_ns': close['end_ns'] + 1000,
                'wall_ns': close['end_ns'] - begin + 2000, 'cpu': clocks(2, True),
                'memory_before': copy.deepcopy(mem), 'memory_after': copy.deepcopy(mem)}
            recovered = {'schema': 'pr158.lua-demand-reopen.v1', 'status': 'ok', 'verified': True, 'all_replies_verified': True,
                'path': 'tcp', 'mode': mode, 'workload': workload, 'protocol': 'RESP2', 'clock': 'CLOCK_MONOTONIC',
                'pids': {'driver': 102, 'server': 103}, 'phases': [phase, close], 'lifecycle': second_life, 'terminal': copy.deepcopy(terminal)}
            row['reopen'] = {'verified': True, 'server': server(second_life, 103)}
            outer = row['cell_lifecycle']; outer['end_ns'] = row['reopen']['server']['closed_ns'] + 1000; outer['wall_ns'] = outer['end_ns'] - outer['start_ns']
    return row, result, recovered


def partial_panel_fixture(root):
    """One synthetic cell plus the full prospective plan; never product evidence."""
    root = Path(root); folder = root / 'demand-aa'; folder.mkdir(parents=True)
    planned = list(m.schedule('AA')); first = planned[0]
    row, report, _ = report_fixture({key: first[key] for key in m.FIELDS}); row.update(first)
    cell = folder / 'cell-0000'; cell.mkdir()
    source = cell / 'driver.stdout'; source.write_text(json.dumps(report))
    error = cell / 'driver.stderr'; error.write_bytes(b'')
    ref = {'path': 'cell-0000/driver.stdout', 'bytes': source.stat().st_size, 'sha256': m.digest(source)}
    row['driver_report'] = ref
    identity = {'executables': {'driver': {'path': '/synthetic/parent-driver', 'bytes': 4, 'sha256': '1' * 64},
                               'server': {'path': '/synthetic/parent-server', 'bytes': 4, 'sha256': '2' * 64}}}
    start = row['cell_lifecycle']['start_ns'] - 1000
    manifest = {'started_ns': start, 'global_deadline_ns': start + 16200 * m.NS, 'status': 'partial',
                'demand_ab_started': False, 'builds': {'parent': identity, 'candidate': copy.deepcopy(identity)},
                'server_cpus': '0,1', 'driver_cpus': '2,3'}
    meta = {'schema': 'pr158.lua-demand-panel.v1', 'protocol': PROTOCOL, 'comparison': 'AA',
            'started_ns': start, 'global_deadline_ns': manifest['global_deadline_ns'],
            'identities': {'parent': identity, 'peer': copy.deepcopy(identity)}}
    command = {'command': ['taskset', '-c', '0,1', '/synthetic/parent-driver', '--path', 'embedded', '--mode', 'memory',
        '--workload', 'demand_cold_ping', '--seconds', '5', '--min-samples', '10000', '--warmup-samples', '32',
        '--shards', '4', '--label', 'parent', '--data-root', '/isolated/data-aa/cell-0000'],
        'exit_code': 0, 'started_ns': report['lifecycle']['start_ns'] - 5000, 'finished_ns': report['lifecycle']['end_ns'] + 5000,
        'driver.stdout': {key: ref[key] for key in ('bytes', 'sha256')},
        'driver.stderr': {'bytes': 0, 'sha256': m.digest(error)}}
    for path, value in ((root / 'manifest.json', manifest), (folder / 'metadata.json', meta),
                        (folder / 'plan.json', planned), (cell / 'command.json', command),
                        (folder / 'partial.json', {'error': 'synthetic incomplete prefix'})):
        path.write_text(json.dumps(value))
    (folder / 'runs.jsonl').write_text(json.dumps(row) + '\n')
    return manifest, {'start_ns': start, 'deadline_ns': manifest['global_deadline_ns']}, row, report


class ScalarControls(unittest.TestCase):
    def test_protocol_and_independent_plan_are_frozen(self):
        value, _ = panel.frozen(m.Audit()); self.assertEqual(value, PROTOCOL)
        rows = list(m.schedule('AA'))
        self.assertEqual(len(rows), 1728)
        self.assertEqual(Counter(row['family'] for row in rows), {'cold': 864, 'steady': 288, 'activation': 576})

    def test_duplicate_nonfinite_json_and_boolean_counts_are_rejected(self):
        for text in ('{"a":1,"a":2}', '{"a":NaN}', '{"a":Infinity}', '{"a":1e999}'):
            with self.subTest(text=text), self.assertRaises(ValueError): m.decode(text)
        for value in (True, 1.0, -1):
            with self.subTest(value=value), self.assertRaises(m.Invalid): m.Audit().integer(value, 'count')

    def test_exact_nearest_rank_and_sample_floor(self):
        self.assertEqual(m.summary(Counter({1: 9899, 2: 1, 100: 100}))['p99_ns'], 2)
        self.assertIsNone(m.summary(Counter({1: 9999}))['p99_ns'])
        self.assertIsNone(m.summary(Counter({1: 10000}), tail=False)['p99_ns'])
        self.assertEqual(m.summary(Counter())['max_ns'], None)

    def test_histogram_frequency_and_order_cannot_drift(self):
        for value in ([[1, 1], [1, 1]], [[2, 1], [1, 1]], [[1, True]], [[1, 1]]):
            with self.subTest(value=value), self.assertRaises(m.Invalid): m.histogram(m.Audit(), value, 2)

    def test_half_open_overlap_excludes_boundaries_and_empty_spans(self):
        self.assertFalse(m.intersects((0, 10), (10, 20)))
        self.assertFalse(m.intersects((5, 5), (0, 10)))
        self.assertTrue(m.intersects((0, 11), (10, 20)))

    def test_embedded_cpu_cannot_duplicate_itself(self):
        value = {'driver_before_ns': 100, 'driver_after_ns': 150, 'driver_ns': 50,
                 'server_before_ns': None, 'server_after_ns': None, 'server_ns': None, 'total_ns': 50}
        self.assertEqual(m.cpu(m.Audit(), value, 'embedded')['total'], 50)
        value['server_ns'] = 0
        with self.assertRaises(m.Invalid): m.cpu(m.Audit(), value, 'embedded')

    def test_outer_cpu_does_not_add_inner_ledger_again(self):
        value = {'children_cpu_before': {'user_seconds': 1.0, 'system_seconds': .1},
                 'children_cpu_after': {'user_seconds': 1.1, 'system_seconds': .2},
                 'parent_cpu_before_ns': 10, 'parent_cpu_after_ns': 50}
        child, parent = m.outer_cpu(m.Audit(), value, 50_000_000)
        self.assertEqual((child, parent), (200_000_000, 40))

    def test_missing_child_work_and_recounted_previous_cpu_fail(self):
        value = {'children_cpu_before': {'user_seconds': 0, 'system_seconds': 0},
                 'children_cpu_after': {'user_seconds': .001, 'system_seconds': 0},
                 'parent_cpu_before_ns': 0, 'parent_cpu_after_ns': 1}
        with self.assertRaises(m.Invalid): m.outer_cpu(m.Audit(), value, 3_000_001)
        with self.assertRaises(m.Invalid): m.continuity(m.Audit(), value, value)


class OriginalFirstCellControls(unittest.TestCase):
    def setUp(self):
        a = HERE / 'fixtures/first-driver.json'; b = HERE / 'fixtures/first-partial-row.jsonl'
        self.assertEqual(m.digest(a), '7e5def0b3a8883c3ec1cc0ca5b3fdd2075811fcd6c5514d9c30318a847daadcf')
        self.assertEqual(m.digest(b), 'a11cbd359127639dc47f3f35e22e60ba815c739b2cc116df265faa500a1e0f7c')
        self.report = m.read_json(a); self.historical = m.decode(b.read_text().splitlines()[0])
        self.row = copy.deepcopy(self.historical); self.row['status'] = 'ok'; self.row.pop('error', None)

    def test_historical_failure_never_becomes_an_accepted_cell(self):
        with self.assertRaisesRegex(m.Invalid, 'partial/failed row'):
            m.cell(m.Audit(), self.historical, self.report, PROTOCOL)

    def test_actual_first_ack_and_all_lifecycle_arithmetic(self):
        value = m.cell(m.Audit(), self.row, self.report, PROTOCOL)
        self.assertEqual(value['metrics']['first_request_ns'], 73964)
        self.assertEqual(value['terminal_counter'], 0)
        self.assertTrue(value['cpu_ledgers_are_alternate'])

    def test_real_eight_field_settings_are_required(self):
        del self.report['settings']['start_lead_ns']
        with self.assertRaisesRegex(m.Invalid, 'settings field inventory'):
            m.cell(m.Audit(), self.row, self.report, PROTOCOL)

    def test_cold_memory_probe_and_unverified_reply_are_rejected(self):
        self.report['phases'][0]['memory_before'] = self.report['lifecycle']['memory_after']
        with self.assertRaisesRegex(m.Invalid, 'before ACK'):
            m.cell(m.Audit(), self.row, self.report, PROTOCOL)
        self.report['phases'][0]['memory_before'] = None
        self.report['first_request']['reply_verified'] = False
        with self.assertRaisesRegex(m.Invalid, 'kind/reply'):
            m.cell(m.Audit(), self.row, self.report, PROTOCOL)


class PulseControls(unittest.TestCase):
    def test_fixed_windows_preserve_backlog_instead_of_resetting_schedule(self):
        value, phase, hist = pulse_fixture(backlog=True)
        metrics, windows, overlap = m.pulse(m.Audit(), value, phase, hist, 'demand_pulse_eval')
        rows = {(row['window'], row['latency']): row for row in windows}
        self.assertGreater(rows[1, 'schedule']['p99_ns'], rows[1, 'service']['p99_ns'])
        self.assertEqual(metrics['pulse_actual_workload_acks'], 30002)
        self.assertTrue(all(row['count'] == 10000 for row in windows))
        self.assertTrue(all(row['p99_ns'] is None for row in overlap if row['count'] < 10000))

    def test_function_event_chain_retains_load_and_correct_counter_prefix(self):
        value, phase, hist = pulse_fixture(function=True)
        metrics, _, _ = m.pulse(m.Audit(), value, phase, hist, 'demand_pulse_function')
        self.assertEqual(metrics['pulse_actual_workload_acks'], 30003)
        value['events'].pop(0)
        with self.assertRaisesRegex(m.Invalid, 'lost LOAD'):
            m.pulse(m.Audit(), value, phase, hist, 'demand_pulse_function')

    def test_missing_arrivals_and_reset_plans_are_rejected(self):
        value, phase, hist = pulse_fixture(backlog=True)
        value['ordinary'][10001][1] = value['ordinary'][10001][2]
        with self.assertRaisesRegex(m.Invalid, 'reset/reordered'):
            m.pulse(m.Audit(), value, phase, hist, 'demand_pulse_eval')
        value['ordinary'].pop()
        with self.assertRaisesRegex(m.Invalid, 'incomplete ordinary'):
            m.pulse(m.Audit(), value, phase, hist, 'demand_pulse_eval')

    def test_aggregate_latency_cannot_disagree_with_raw_arrivals(self):
        value, phase, hist = pulse_fixture()
        value['ordinary'][1][3] += 1
        with self.assertRaisesRegex(m.Invalid, 'aggregate GET histogram'):
            m.pulse(m.Audit(), value, phase, hist, 'demand_pulse_eval')

    def test_event_spill_and_lateness_are_not_clipped(self):
        value, phase, hist = pulse_fixture()
        value['hot_start_late_ns'] = 0
        with self.assertRaisesRegex(m.Invalid, 'lateness differs'):
            m.pulse(m.Audit(), value, phase, hist, 'demand_pulse_eval')
        value['hot_start_late_ns'] = 200; value['first_spill'] = True
        with self.assertRaisesRegex(m.Invalid, 'spill was hidden'):
            m.pulse(m.Audit(), value, phase, hist, 'demand_pulse_eval')


class PairControls(unittest.TestCase):
    def setUp(self):
        self.case = next(case for case in m.case_inventory() if case['family'] == 'steady')

    def test_real_prior_order_flip_does_not_pass_by_overall_median(self):
        values = observed_pairs(self.case, [.887, 1.1242, .7191, 1.246, .8479, 1.3202])
        result = panel.pairs(self.case, values, 'AA')
        metric = result['metrics']['throughput_ops_s']
        self.assertAlmostEqual(metric['median'], 1.0056)
        self.assertFalse(metric['aa_passed']); self.assertFalse(result['aa_passed'])
        self.assertEqual(metric['order_strata']['parent_first']['count'], 3)
        self.assertEqual(metric['order_strata']['peer_first']['count'], 3)

    def test_all_ratios_and_six_block_medians_are_retained(self):
        for family in ('cold', 'activation'):
            case = next(case for case in m.case_inventory() if case['family'] == family)
            result = panel.pairs(case, observed_pairs(case), 'AA')
            self.assertTrue(result['aa_passed']); self.assertEqual(len(result['pairs']), 24)
            for metric in result['metrics'].values():
                self.assertEqual(len(metric['ratios']), 24); self.assertEqual(len(metric['block_medians']), 6)
                self.assertEqual(metric['order_strata']['parent_first']['count'], 12)
                self.assertEqual(metric['order_strata']['peer_first']['count'], 12)

    def test_zero_denominator_is_not_assumed_to_be_one(self):
        values = observed_pairs(self.case)
        for role in ('parent', 'peer'): values[0, 0, role][1]['measure_unique_cpu_ns_per_ack'] = 0
        result = panel.pairs(self.case, values, 'AA')
        self.assertIsNone(result['metrics']['measure_unique_cpu_ns_per_ack']['ratios'][0])
        self.assertFalse(result['aa_passed'])

    def test_missing_pair_is_incomplete_not_a_full_false_quality_gate(self):
        values = observed_pairs(self.case); del values[2, 0, 'peer']
        result = panel.pairs(self.case, values, 'AA')
        self.assertFalse(result['complete']); self.assertIsNone(result['aa_passed'])

    def test_order_strata_cannot_be_reassigned_to_remove_noise(self):
        values = observed_pairs(self.case)
        for (block, rep, role), (row, _) in values.items(): row['order'] = 0 if role == 'parent' else 1
        self.assertFalse(panel.pairs(self.case, values, 'AA')['aa_passed'])

    def test_partial_and_quality_inconclusive_outcomes_are_distinct(self):
        manifest = {'status': 'inconclusive', 'demand_ab_started': False, 'aa_gate': {'ab_allowed': True}}
        aa = {'numerically_complete': True, 'all_AA_gates_passed': False}
        self.assertEqual(cli.outcome(m.Audit(), {'AA': aa}, manifest), 'verified-AA-quality-inconclusive')
        self.assertEqual(cli.outcome(m.Audit(), {'AA': {'numerically_complete': False}}, manifest), 'incomplete-AA')
        with self.assertRaises(m.Invalid): cli.outcome(m.Audit(), {'AA': aa, 'AB': {}}, manifest)


class IntegratedCellControls(unittest.TestCase):
    def chosen(self, **wanted):
        return next(case for case in m.case_inventory() if all(case[key] == value for key, value in wanted.items()))

    def test_all_54_shapes_and_streamed_output_keep_complete_lifecycles(self):
        audits = m.Audit()
        with tempfile.TemporaryDirectory() as folder:
            sink = cli.Sink(folder)
            try:
                for case in m.case_inventory():
                    with self.subTest(case=case):
                        row, report, reopened = report_fixture(case)
                        result = m.cell(audits, row, report, PROTOCOL, reopened)
                        self.assertEqual(result['metrics']['all_phase_public_acks'], sum(stage['commands'] for stage in result['phases']))
                        self.assertEqual(result['metrics']['complete_cell_children_cpu_ns'], 1000000)
                        self.assertEqual(result['metrics']['complete_cell_all_cpu_ns'], 1000100)
                        self.assertTrue(result['cpu_ledgers_are_alternate'])
                        if case['family'] == 'cold':
                            self.assertFalse(any(key.endswith('p99_ns') for key in result['metrics']))
                        if reopened is not None:
                            self.assertIn('tcp_reopen.memory_after.server.rss_kib', result['metrics'])
                            self.assertGreater(result['reopen_inner_cpu_ns'], 0)
                        sink.cell('AA', row, result)
            finally:
                sink.close()
            with (Path(folder) / 'cells.csv').open() as stream:
                rows = list(csv.DictReader(stream))
            self.assertEqual(len(rows), 54)
            with (Path(folder) / 'windows.csv').open() as stream:
                self.assertEqual(sum(1 for _ in csv.DictReader(stream)), 12 * 9)
            self.assertGreater(audits.checks, 1000000)

    def test_tcp_cold_origin_includes_process_start_and_function_load(self):
        case = self.chosen(path='tcp', mode='memory', workload='demand_cold_function')
        row, report, _ = report_fixture(case)
        value = m.cell(m.Audit(), row, report, PROTOCOL)['metrics']
        self.assertEqual(value['first_use_cost_ns'], report['business_first_request']['ack_ns'] - row['server']['before_spawn_ns'])
        self.assertGreater(value['first_use_cost_ns'], report['first_request']['ack_ns'] - report['constructor_start_ns'])
        report['business_first_request']['send_ns'] = report['first_request']['send_ns']
        with self.assertRaises(m.Invalid): m.cell(m.Audit(), row, report, PROTOCOL)

    def test_reopened_native_bytes_cannot_use_expected_value_in_place_of_reply(self):
        for mode in ('write', 'sync'):
            case = self.chosen(path='tcp', mode=mode, workload='demand_hot_fcall')
            row, report, recovered = report_fixture(case)
            recovered['terminal']['counter_reply_hex'] = wire(b'0').hex()
            with self.subTest(mode=mode), self.assertRaisesRegex(m.Invalid, 'actual terminal counter reply'):
                m.cell(m.Audit(), row, report, PROTOCOL, recovered)

    def test_normal_reopen_close_is_inside_whole_cell(self):
        case = self.chosen(path='tcp', mode='write', workload='demand_cold_eval')
        row, report, recovered = report_fixture(case)
        outer = row['cell_lifecycle']; outer['end_ns'] = row['server']['closed_ns']; outer['wall_ns'] = outer['end_ns'] - outer['start_ns']
        with self.assertRaisesRegex(m.Invalid, 'reopen escapes'):
            m.cell(m.Audit(), row, report, PROTOCOL, recovered)

    def test_reopen_process_cpu_cannot_disappear_from_family_cost(self):
        case = self.chosen(path='tcp', mode='sync', workload='demand_cold_eval')
        row, report, recovered = report_fixture(case)
        cpu = recovered['lifecycle']['cpu']
        for field in ('driver_after_ns', 'driver_ns', 'total_ns'): cpu[field] += 2000000
        with self.assertRaisesRegex(m.Invalid, 'omits measured process work'):
            m.cell(m.Audit(), row, report, PROTOCOL, recovered)

    def test_cold_tcp_cannot_probe_memory_before_business_ack(self):
        case = self.chosen(path='tcp', mode='memory', workload='demand_cold_ping')
        row, report, _ = report_fixture(case)
        row['server']['smaps_after_ready'] = 'Rss: 1000 kB\n'
        with self.assertRaisesRegex(m.Invalid, 'ready-memory probe'):
            m.cell(m.Audit(), row, report, PROTOCOL)

    def test_normal_close_not_forced_kill_is_required_for_recovery(self):
        case = self.chosen(path='tcp', mode='sync', workload='demand_hot_get_active')
        row, report, recovered = report_fixture(case)
        row['reopen']['server']['forced_kill'] = True
        with self.assertRaisesRegex(m.Invalid, 'normal owned shutdown'):
            m.cell(m.Audit(), row, report, PROTOCOL, recovered)

    def test_steady_count_and_duration_floors_cannot_be_relaxed(self):
        case = self.chosen(path='embedded', mode='memory', workload='demand_hot_eval')
        for reduced in ('count', 'duration'):
            row, report, _ = report_fixture(case)
            measured = next(value for value in report['phases'] if value['name'] == 'measure')
            if reduced == 'count': measured['commands'] = 9999
            else:
                measured['wall_ns'] -= 1; measured['end_ns'] -= 1
            with self.subTest(reduced=reduced), self.assertRaises(m.Invalid):
                m.cell(m.Audit(), row, report, PROTOCOL)

    def test_synthetic_overflow_and_oversized_raw_report_fail_without_truncation(self):
        value = {'children_cpu_before': {'user_seconds': 0, 'system_seconds': 0},
                 'children_cpu_after': {'user_seconds': 1e308, 'system_seconds': 0},
                 'parent_cpu_before_ns': 0, 'parent_cpu_after_ns': 1}
        with self.assertRaisesRegex(m.Invalid, 'overflows'): m.outer_cpu(m.Audit(), value, 0)
        with tempfile.TemporaryDirectory() as folder:
            source = Path(folder) / 'large.json'
            with source.open('wb') as stream: stream.truncate(m.LIMIT + 1)
            with self.assertRaisesRegex(m.Invalid, 'never truncated'): m.read_json(source)
            self.assertEqual(source.stat().st_size, m.LIMIT + 1)


class EnvelopeControls(unittest.TestCase):
    def audit_prefix(self, folder, change=None):
        manifest, envelope, row, report = partial_panel_fixture(folder)
        if change: change(Path(folder), manifest, row, report)
        output = Path(folder) / 'numeric'; output.mkdir(); sink = cli.Sink(output)
        try:
            return panel.read_panel(m.Audit(), Path(folder), 'AA', PROTOCOL, manifest, envelope, sink)
        finally:
            sink.close()

    def test_complete_driver_in_incomplete_panel_is_diagnostic_not_false_gate(self):
        with tempfile.TemporaryDirectory() as folder:
            value = self.audit_prefix(folder)
        self.assertEqual((value['observed_rows'], value['complete_driver_reports'], value['accepted_cells']), (1, 1, 1))
        self.assertFalse(value['numerically_complete']); self.assertIsNone(value['all_AA_gates_passed'])
        self.assertTrue(any('1728' in error for error in value['errors']))

    def test_runs_are_streamed_not_whole_read_into_context_or_memory(self):
        text_reader, byte_reader = Path.read_text, Path.read_bytes
        def checked(method):
            def read(path, *args, **kwargs):
                if path.name == 'runs.jsonl': raise AssertionError('whole JSONL read')
                return method(path, *args, **kwargs)
            return read
        with tempfile.TemporaryDirectory() as folder, mock.patch.object(Path, 'read_text', checked(text_reader)), \
                mock.patch.object(Path, 'read_bytes', checked(byte_reader)):
            self.assertEqual(self.audit_prefix(folder)['accepted_cells'], 1)

    def test_actual_driver_cpu_path_flags_and_data_root_are_bound(self):
        for index, replacement in ((2, '2,3'), (3, '/different/driver'), (9, 'demand_cold_eval'),
                                   (13, '9999'), (21, '/isolated/data-aa/cell-0001')):
            def change(folder, _manifest, _row, _report):
                path = folder / 'demand-aa/cell-0000/command.json'; value = m.read_json(path)
                value['command'][index] = replacement; path.write_text(json.dumps(value))
            with self.subTest(index=index), tempfile.TemporaryDirectory() as folder:
                value = self.audit_prefix(folder, change)
                self.assertEqual(value['accepted_cells'], 0); self.assertTrue(value['errors'])

    def test_original_partial_status_is_not_erased_by_a_successful_driver(self):
        def change(folder, _manifest, row, _report):
            row['status'] = 'partial'; (folder / 'demand-aa/runs.jsonl').write_text(json.dumps(row) + '\n')
        with tempfile.TemporaryDirectory() as folder:
            value = self.audit_prefix(folder, change)
        self.assertEqual(value['complete_driver_reports'], 1); self.assertEqual(value['accepted_cells'], 0)
        self.assertIsNone(value['all_AA_gates_passed'])

    def test_raw_body_mutation_and_top_level_identity_drift_are_detected(self):
        def corrupt(folder, _manifest, _row, _report):
            path = folder / 'demand-aa/cell-0000/driver.stdout'; path.write_bytes(path.read_bytes() + b' ')
        with tempfile.TemporaryDirectory() as folder:
            self.assertEqual(self.audit_prefix(folder, corrupt)['accepted_cells'], 0)
        def drift(folder, _manifest, _row, _report):
            path = folder / 'demand-aa/metadata.json'; value = m.read_json(path)
            value['identities']['peer']['executables']['driver']['sha256'] = 'f' * 64; path.write_text(json.dumps(value))
        with tempfile.TemporaryDirectory() as folder, self.assertRaisesRegex(m.Invalid, 'actual compiled input'):
            self.audit_prefix(folder, drift)

    def test_smoke_is_explicitly_rejected_as_a_performance_comparison(self):
        with self.assertRaisesRegex(m.Invalid, 'not a performance panel'):
            panel.read_panel(m.Audit(), Path('/unused'), 'SMOKE', PROTOCOL, {}, {}, None)

    def test_numeric_prefix_diagnostics_survive_failed_source_metadata(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder); partial_panel_fixture(root)
            for relative in ('origin/demand-aa', 'demand-smoke'):
                target = root / relative; target.mkdir(parents=True)
                (target / 'runs.jsonl').write_text('this must not be opened as performance\n')
            with mock.patch.object(cli.subprocess, 'check_output', return_value='a' * 40 + '\n'):
                receipt = cli.run(root, root / 'result', '/synthetic/repository')
            self.assertEqual(receipt['status'], 'invalid-metadata-or-evidence')
            self.assertEqual(receipt['observed_outcome'], 'incomplete-AA')
            self.assertEqual(set(receipt['panels']), {'AA'})
            self.assertEqual(receipt['panels']['AA']['accepted_cells'], 1)
            self.assertTrue(any(item['scope'] == 'download-provenance' for item in receipt['findings']))
            self.assertTrue(any(item['scope'] == 'metadata' for item in receipt['findings']))

    def test_actual_new_download_run_is_bound_independently_of_reader_flags(self):
        value = {'schema': 'pr158.independent-evidence-download.v1', 'status': 'verified', 'run_id': 48854468538,
                 'head_sha': '2738c1de0b52c206a9b7ccc928464f9f62fbaa47', 'artifact_id': 123,
                 'archive_bytes': 456, 'archive_sha256': 'a' * 64}
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / 'provenance.json'; path.write_text(json.dumps(value))
            self.assertEqual(cli.provenance_binding(m.Audit(), path)['actual_new_archive']['artifact_id'], 123)
            for key, changed in (('run_id', 48839008374), ('head_sha', 'b' * 40), ('status', 'partial'),
                                 ('archive_bytes', False), ('archive_sha256', 'not-a-digest')):
                path.write_text(json.dumps({**value, key: changed}))
                with self.subTest(key=key), self.assertRaises(m.Invalid): cli.provenance_binding(m.Audit(), path)

    def test_forged_completion_marker_cannot_promote_one_cell_prefix(self):
        def change(folder, _manifest, row, _report):
            (folder / 'demand-aa/partial.json').unlink()
            (folder / 'demand-aa/complete.json').write_text(json.dumps({'status': 'complete', 'cells': 1728,
                'no_retry': True, 'finished_ns': row['cell_lifecycle']['end_ns'] + 1000}))
        with tempfile.TemporaryDirectory() as folder:
            value = self.audit_prefix(folder, change)
        self.assertFalse(value['numerically_complete']); self.assertIsNone(value['all_AA_gates_passed'])

    def test_complete_ab_requires_own_valid_aa_chronology_and_same_parent(self):
        aa = {'numerically_complete': True, 'all_AA_gates_passed': True, 'finished_ns': 100,
              'executables': {'parent': {'driver': 'frozen-parent'}}}
        ab = {'numerically_complete': True, 'started_ns': 101, 'executables': copy.deepcopy(aa['executables'])}
        manifest = {'status': 'complete', 'demand_ab_started': True}
        self.assertEqual(cli.outcome(m.Audit(), {'AA': aa, 'AB': ab}, manifest), 'verified-complete-AA-AB')
        for changed in ({**ab, 'started_ns': 99}, {**ab, 'executables': {'parent': {'driver': 'changed-parent'}}}):
            with self.subTest(changed=changed), self.assertRaises(m.Invalid):
                cli.outcome(m.Audit(), {'AA': aa, 'AB': changed}, manifest)


if __name__ == '__main__':
    unittest.main()
