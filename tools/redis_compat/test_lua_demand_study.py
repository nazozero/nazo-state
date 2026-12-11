"""Adversarial, synthetic receipt controls; no database or Rust product runs.

Fixtures encode the agreed public transcript, independent of the analyzer's
phase/kind generator. They are examples of evidence shapes, not measurements.
"""
from collections import Counter, defaultdict
import copy
import hashlib
import io
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import lua_demand_analyze as audit

P = json.loads(audit.PROTOCOL_PATH.read_text())
MEM = {'rss_kib': 4096, 'pss_kib': 2048, 'threads': 3}


def memory(path):
    return {'driver': dict(MEM), 'server': dict(MEM) if path == 'tcp' else None}


def encode(value):
    if value is None:
        return b'$-1\r\n'
    if type(value) is int:
        return b':' + str(value).encode() + b'\r\n'
    if isinstance(value, list):
        return b'*' + str(len(value)).encode() + b'\r\n' + b''.join(encode(item) for item in value)
    return b'$' + str(len(value)).encode() + b'\r\n' + value + b'\r\n'


def function_wire():
    return encode([[b'library_name', b'pr158_d_demand', b'engine', b'LUA', b'functions',
                    [[b'name', b'pr158_d_demand_run', b'flags', []]],
                    b'library_code', P['sources']['function'].encode()]])


def clocks(index, path, whole=False):
    driver_before = 0 if whole else (index + 1) * 100000
    driver_after = (index + 2) * 100000 if whole else driver_before + 50000
    server_before = (0 if whole else (index + 1) * 200000) if path == 'tcp' else None
    server_after = ((index + 2) * 200000 if whole else server_before + 40000) if path == 'tcp' else None
    driver = driver_after - driver_before
    server = server_after - server_before if path == 'tcp' else None
    return {'driver_before_ns': driver_before, 'driver_after_ns': driver_after, 'driver_ns': driver,
            'server_before_ns': server_before, 'server_after_ns': server_after, 'server_ns': server,
            'total_ns': driver + (server or 0)}


def terminal(family, workload, path, count):
    present = workload != 'demand_cold_ping'
    function = workload in ('demand_cold_function', 'demand_hot_fcall', 'demand_pulse_function')
    ordinary = family != 'cold'
    return {'counter': count, 'counter_present': present, 'ordinary_present': ordinary,
            'function_present': function, 'counter_reply_hex': encode(str(count).encode() if present else None).hex(),
            'ordinary_reply_hex': encode(b'0123456789abcdef0123456789abcdef').hex() if ordinary else None,
            'function_reply_hex': function_wire().hex() if function else None, 'native_verified': path == 'embedded'}


def fixture(family='cold', path='embedded', mode='memory', workload='demand_cold_eval'):
    """Produce one legal observation without using expected_kinds/phase_names."""
    is_function = workload in ('demand_cold_function', 'demand_hot_fcall', 'demand_pulse_function')
    verify = {'get': 1 if family == 'cold' else 2}
    if is_function:
        verify['function_list'] = 1
    if path == 'tcp':
        verify['info'] = 1
    phases_spec = [('open', {})]
    if family == 'cold':
        first = 'ping' if workload.endswith('_ping') else 'eval' if workload.endswith('_eval') else 'function_load'
        phases_spec.append(('first', {first: 1}))
        if is_function:
            phases_spec.append(('business_first', {'fcall': 1}))
        count = 0 if first == 'ping' else 1
    elif family == 'steady':
        prepare = {'set': 2}
        if workload == 'demand_hot_get_active':
            prepare['eval'] = 1
        if is_function:
            prepare['function_load'] = 1
        kind = 'get' if 'get_' in workload else 'fcall' if is_function else 'eval'
        phases_spec += [('prepare', prepare), ('cold', {kind: 1}), ('warmup', {kind: 32}), ('measure', {kind: 10000})]
        count = 0 if workload == 'demand_hot_get_unused' else 1 if workload == 'demand_hot_get_active' else 10033
    else:
        phases_spec += [('prepare', {'set': 2}), ('pulse', {'get': 30000, 'function_load': 1, 'fcall': 2}
                        if is_function else {'get': 30000, 'eval': 2})]
        count = 2
    phases_spec.append(('verify', verify))
    if path == 'embedded':
        phases_spec.append(('native_verify', {}))
    phases_spec.append(('close', {}))
    if path == 'embedded' and mode != 'memory':
        phases_spec += [('reopen', dict(verify)), ('reopen_close', {})]
    start = 1_000_000_000_000
    phases = []
    pulse = None
    for index, (name, kinds) in enumerate(phases_spec):
        wall = 5_000_000_000 if name == 'measure' else 1_000_000
        kind_fields = {kind: {'samples': n, 'checked_replies': n, 'histogram_ns': [[1000, n]]} for kind, n in kinds.items()}
        if name == 'pulse':
            ready, epoch = start + 1000000, start + 21000000
            ordinary = [[i, epoch + i * 200000, epoch + i * 200000 + 1000,
                         epoch + i * 200000 + 6000] for i in range(30000)]
            first = epoch + 2_000_000_000 + 500
            hot = epoch + 4_000_000_000 + 500
            event_spec = [(0, 'function_load', first, first + 20000, 0),
                          (0, 'fcall', first + 21000, first + 41000, 1),
                          (1, 'fcall', hot, hot + 20000, 2)] if is_function else [
                          (0, 'eval', first, first + 40000, 1), (1, 'eval', hot, hot + 20000, 2)]
            events = [{'event': number, 'kind': kind, 'planned_ns': epoch + (number + 1) * 2_000_000_000,
                       'send_ns': sent, 'ack_ns': acked, 'counter_after': counter, 'nonce': counter,
                       'reply_verified': True} for number, kind, sent, acked, counter in event_spec]
            pulse = {'start_ready_ns': ready, 'epoch_ns': epoch, 'start_lead_ns': 20000000,
                     'interval_ns': 200000, 'count': 30000, 'ordinary': ordinary, 'events': events,
                     'first_event': {'start_ns': first, 'end_ns': event_spec[-2][3]},
                     'hot_event': {'start_ns': hot, 'end_ns': event_spec[-1][3]},
                     'first_spill': False, 'hot_start_late_ns': 500,
                     'first_after_memory': memory(path), 'hot_after_memory': memory(path),
                     'drained_ns': ordinary[-1][3] + 1_000_000, 'retained_arrivals_bytes': 960000}
            kind_fields['get']['histogram_ns'] = [[5000, 30000]]
            for kind in set(event['kind'] for event in events):
                frequency = Counter(event['ack_ns'] - event['send_ns'] for event in events if event['kind'] == kind)
                kind_fields[kind]['histogram_ns'] = [list(item) for item in sorted(frequency.items())]
            wall = 6_022_000_000
        quiet = family == 'cold' and name in ('open', 'first', 'business_first')
        value = {'name': name, 'start_ns': start, 'end_ns': start + wall, 'wall_ns': wall,
                 'cpu': clocks(index, path), 'memory_before': None if quiet else memory(path),
                 'memory_after': None if quiet else memory(path), 'commands': sum(kinds.values()),
                 'business_lua_commands': kinds.get('eval', 0) + kinds.get('fcall', 0),
                 'kinds': kind_fields, 'retained_samples_bytes': sum(kinds.values()) * 40}
        if quiet:
            value['memory_observation'] = 'deferred_until_business_ack'
        phases.append(value)
        start += wall + 10000
    life = {'start_ns': phases[0]['start_ns'] - 1000, 'end_ns': phases[-1]['end_ns'] + 1000,
            'wall_ns': phases[-1]['end_ns'] - phases[0]['start_ns'] + 2000,
            'cpu': clocks(len(phases), path, True), 'memory_before': memory(path), 'memory_after': memory(path)}
    if family == 'cold':
        life['memory_before'] = None
        life['memory_observation'] = 'initial_snapshot_deferred_until_business_ack'
    result = {'schema': P['report_schema'], 'status': 'ok', 'family': family, 'path': path, 'mode': mode,
              'workload': workload, 'protocol': 'RESP2', 'clock': 'CLOCK_MONOTONIC',
              # Model the actual Rust serializer, not the validator's expected
              # dictionary: start_lead_ns lives in another protocol section.
              'settings': {'seconds': 5.0, 'min_commands': 10000, 'warmup': 32, 'rate': 5000,
                           'window_commands': 10000, 'window_ns': 2000000000, 'seed': 15807,
                           'start_lead_ns': 20000000},
              'pids': {'driver': 1001, 'server': 1002 if path == 'tcp' else None},
              'constructor_start_ns': phases[0]['start_ns'], 'phases': phases, 'lifecycle': life,
              'terminal': terminal(family, workload, path, count), 'final_nonce': count,
              'all_replies_verified': True, 'reopen_terminal': None}
    by_name = {value['name']: value for value in phases}
    if family == 'cold':
        for field, phase_name in [('first_request', 'first')] + ([('business_first_request', 'business_first')] if is_function else []):
            value = by_name[phase_name]
            result[field] = {'kind': next(iter(value['kinds'])), 'send_ns': value['start_ns'] + 1000,
                             'ack_ns': value['start_ns'] + 2000, 'reply_verified': True}
        ack = result.get('business_first_request', result['first_request'])['ack_ns']
        final_phase = by_name['business_first' if is_function else 'first']
        result['cold_after_memory'] = {'observed_ns': final_phase['end_ns'] + 100, 'memory': memory(path)}
    if pulse is not None:
        result['pulse'] = pulse
    if path == 'embedded' and mode != 'memory':
        result['reopen_terminal'] = copy.deepcopy(result['terminal'])
    row = {'schema': P['row_schema'], 'status': 'ok', 'family': family, 'path': path, 'mode': mode,
           'workload': workload, 'cell': 0, 'comparison': 'AA', 'block': 0, 'rep': 0, 'pair_index': 0,
           'order': 0, 'role': 'parent', 'server': None, 'reopen': None,
           'cell_lifecycle': {'start_ns': life['start_ns'] - 1_000_000, 'end_ns': life['end_ns'] + 1_000_000,
               'wall_ns': life['wall_ns'] + 2_000_000, 'parent_cpu_before_ns': 1000, 'parent_cpu_after_ns': 2000,
               'children_cpu_before': {'user_seconds': 0, 'system_seconds': 0},
               'children_cpu_after': {'user_seconds': 0.1, 'system_seconds': 0.1}},
           'host_before': {}, 'host_after': {}}
    recovery = None
    if path == 'tcp':
        row['server'] = server(life, 1002, family == 'cold')
        if mode != 'memory':
            reopen_start = row['server']['closed_ns'] + 2_000_000
            reopen_phase = copy.deepcopy(by_name['verify'])
            reopen_phase.update(name='reopen', start_ns=reopen_start, end_ns=reopen_start + 1_000_000,
                                wall_ns=1_000_000, cpu=clocks(0, path))
            close = copy.deepcopy(by_name['close'])
            close.update(name='reopen_close', start_ns=reopen_start + 1_010_000,
                         end_ns=reopen_start + 2_010_000, wall_ns=1_000_000, cpu=clocks(1, path))
            reopen_life = {'start_ns': reopen_start - 1000, 'end_ns': close['end_ns'] + 1000,
                          'wall_ns': close['end_ns'] - reopen_start + 2000,
                          'cpu': clocks(2, path, True), 'memory_before': memory(path), 'memory_after': memory(path)}
            recovery = {'schema': 'pr158.lua-demand-reopen.v1', 'status': 'ok', 'path': 'tcp', 'mode': mode,
                        'workload': workload, 'protocol': 'RESP2', 'clock': 'CLOCK_MONOTONIC',
                        'pids': {'driver': 1003, 'server': 1004}, 'verified': True, 'all_replies_verified': True,
                        'terminal': copy.deepcopy(result['terminal']), 'phases': [reopen_phase, close], 'lifecycle': reopen_life}
            row['reopen'] = {'verified': True, 'server': server(reopen_life, 1004), 'driver_report': None}
            row['cell_lifecycle']['end_ns'] = row['reopen']['server']['closed_ns'] + 1000
            row['cell_lifecycle']['wall_ns'] = row['cell_lifecycle']['end_ns'] - row['cell_lifecycle']['start_ns']
    return row, result, recovery


def server(life, pid, cold=False):
    value = {'pid': pid, 'port': 9999, 'normal_shutdown': True, 'status': 'closed', 'exit_code': 0,
             'shutdown_eof': True, 'shutdown_reply_hex': '', 'exit_before_shutdown': None,
             'readiness': 'stdout-listener-line', 'readiness_public_commands': 0,
             'before_spawn_ns': life['start_ns'] - 500000, 'after_spawn_ns': life['start_ns'] - 400000,
             'ready_ns': life['start_ns'] - 200000, 'before_shutdown_ns': life['end_ns'] + 100000,
             'closed_ns': life['end_ns'] + 500000, 'spawn_to_stdout_ready_ns': 300000, 'shutdown_ns': 400000,
             'shutdown_request_hex': encode([b'SHUTDOWN', b'NOW']).hex(),
             'smaps_after_ready': 'Rss: 4096 kB\nPss: 2048 kB\n',
             'status_after_ready': f'Pid: {pid}\nThreads: 3\n',
             'smaps_before_shutdown': 'Rss: 4096 kB\nPss: 2048 kB\n',
             'status_before_shutdown': f'Pid: {pid}\nThreads: 3\n'}
    if cold:
        value.update(smaps_after_ready=None, status_after_ready=None, ready_memory_observation='deferred_until_business_ack')
    return value


def phase(result, name):
    return next(value for value in result['phases'] if value['name'] == name)


def synthetic_identity(source='parent'):
    libs = {name: {'path': '/runtime/' + name + '.rlib', 'sha256': 'a' * 64, 'bytes': 10}
            for name in P['build']['expected_features']}
    runtime = {name: {'features': features, 'profile': {'opt_level': '3'}}
               for name, features in P['build']['expected_features'].items()}
    def codegen(final):
        argv = ['rustc', '-C', 'opt-level=3', '-C', 'debuginfo=1', '-C', 'codegen-units=1']
        argv += ['-C', 'lto=thin'] if final else ['-C', 'linker-plugin-lto']
        return {'argv': argv, 'resolved_codegen': audit.rustc_options(argv), 'lto_scope': 'synthetic control'}
    actual = {name: codegen(False) for name in libs}
    actual['server'] = codegen(True)
    driver = codegen(True)['argv'] + ['--extern', 'nazo_state=/runtime/nazo-state.rlib',
                                      '--extern', 'nazo_state_server=/runtime/nazo-state-server.rlib']
    source_profile = {'debug': 1, 'lto': 'thin', 'codegen-units': 1}
    identity = {'commit': P[source + '_commit'], 'tree': P[source + '_tree'], 'features_requested': 'Cargo public defaults',
                'native_release_profile': source_profile, 'profile_environment': {'CARGO_INCREMENTAL': '0'},
                'rustc': 'rustc 1.100.0 (synthetic fixture)', 'cargo_lock_sha256': 'b' * 64,
                'common_driver_sources': {name: 'c' * 64 for name in
                    ('lua_path_bench.rs', 'lua_path_bench/demand.rs', 'lua_path_bench/demand/observe.rs', 'lua_path_bench/demand/pulse.rs')},
                'sources_unchanged': True, 'full_feature_verification': runtime, 'runtime_libraries': copy.deepcopy(libs),
                'actual_codegen': actual, 'driver_codegen': driver,
                'native_profile_verification': {'verified': True, 'source_profile': source_profile, 'environment_overrides': {},
                    'final_server': actual['server'], 'driver_argv': driver, 'runtime_inputs': actual},
                'executables': {name: {'path': '/binary/' + name, 'sha256': 'd' * 64, 'bytes': 123} for name in ('server', 'driver')}}
    executed = [{'target': target, 'name': name, 'listed': [name], 'passed': True, 'sha256': 'e' * 64,
                 'stdout_sha256': 'f' * 64, 'artifact': {'target': {'kind': ['test']}, 'profile': {'test': True, 'opt_level': '3'},
                    'features': P['build']['expected_features']['nazo-state-server']}, 'codegen': codegen(True)}
                for target, name in P['common_oracles'].items()]
    identity['public_oracles'] = {'runtime_libraries_match_measured_product': True, 'runtime_features_profiles': runtime,
                                  'runtime_libraries': libs, 'executed': executed}
    return identity


class ProtocolControls(unittest.TestCase):
    def test_current_frozen_protocol_and_actual_receipt_anchors_load(self):
        self.assertEqual(audit.load_protocol(), P)

    def test_unfrozen_independent_audit_is_rejected(self):
        p = copy.deepcopy(P); p['required_correctness_gate']['audit_receipt_sha256'] = 'UNFROZEN_AUDIT'
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / 'unfrozen.json'; path.write_text(json.dumps(p))
            with self.assertRaisesRegex(ValueError, 'independent private audit'):
                audit.load_protocol(path)

    def test_frozen_protocol_cannot_silently_relax_a_bound(self):
        p = copy.deepcopy(P); p['cpu_isolation']['minimum_groups'] = 1
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / 'changed.json'; path.write_text(json.dumps(p))
            with self.assertRaisesRegex(ValueError, 'frozen demand protocol differs'):
                audit.load_protocol(path)

    def test_unfrozen_candidate_is_rejected(self):
        p = copy.deepcopy(P); p['candidate_commit'] = 'UNFROZEN_SHAS'
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / 'unfrozen.json'; path.write_text(json.dumps(p))
            with self.assertRaisesRegex(ValueError, 'frozen source SHA'):
                audit.load_protocol(path)

    def test_unfrozen_private_gate_is_rejected(self):
        p = copy.deepcopy(P); p['required_correctness_gate']['receipt_sha256'] = 'UNFROZEN_GATE'
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / 'unfrozen.json'; path.write_text(json.dumps(p))
            with self.assertRaisesRegex(ValueError, 'private correctness receipt'):
                audit.load_protocol(path)

    def test_duplicate_and_nonfinite_json_rejected(self):
        for text in ('{"a":1,"a":2}', '{"a":NaN}', '{"a":Infinity}'):
            with self.subTest(text=text), self.assertRaises(ValueError):
                audit.loads(text)

    def test_fixed_54_case_inventory_and_pair_balance(self):
        rows = audit.plan(P)
        self.assertEqual(Counter(row['family'] for row in rows), {'cold': 864, 'steady': 288, 'activation': 576})
        pairs = defaultdict(list)
        firsts = defaultdict(Counter)
        for row in rows:
            key = tuple(row[field] for field in audit.CASE_FIELDS)
            pairs[(key, row['pair_index'])].append(row)
            if row['order'] == 0:
                firsts[(key, row['block'])][row['role']] += 1
        self.assertEqual(len(pairs), 864)
        for pair in pairs.values():
            self.assertEqual([row['order'] for row in pair], [0, 1])
            self.assertEqual({row['role'] for row in pair}, {'parent', 'peer'})
        for (case, _), counts in firsts.items():
            if case[0] != 'steady':
                self.assertEqual(counts, {'parent': 2, 'peer': 2})
        self.assertEqual({row['comparison'] for row in audit.plan(P, 'AB')}, {'AB'})

    def test_integer_booleans_are_not_counts(self):
        for value in (True, 1.0, -1):
            with self.assertRaises(ValueError):
                audit.integer(value, 'sample')


class ResultControls(unittest.TestCase):
    def accepted(self, triple):
        row, result, reopened = triple
        return audit.validate_result(row, result, P, reopened)

    def test_every_declared_cell_shape_has_a_valid_contract_fixture(self):
        for case in audit.cases(P):
            with self.subTest(case=case):
                self.accepted(fixture(**case))

    def test_cold_function_first_use_includes_load_and_fcall(self):
        triple = fixture(workload='demand_cold_function')
        _, result, _ = triple
        metrics = self.accepted(triple)['metrics']
        self.assertEqual(metrics['first_use_cost_ns'], result['business_first_request']['ack_ns'] - result['constructor_start_ns'])
        self.assertGreater(metrics['first_use_cost_ns'], metrics['constructor_to_first_ack_ns'])
        self.assertTrue(all(kind['p99_ns'] is None for stage in self.accepted(triple)['phases'].values() for kind in stage['kinds'].values()))

    def test_cold_tcp_first_use_includes_server_spawn(self):
        triple = fixture(path='tcp')
        row, result, _ = triple
        metrics = self.accepted(triple)['metrics']
        self.assertEqual(metrics['first_use_cost_ns'], result['first_request']['ack_ns'] - row['server']['before_spawn_ns'])
        self.assertGreater(metrics['first_use_cost_ns'], result['first_request']['ack_ns'] - result['constructor_start_ns'])

    def test_tcp_get_active_cpu_counts_both_distinct_processes_once(self):
        triple = fixture('steady', 'tcp', 'memory', 'demand_hot_get_active')
        value = self.accepted(triple)
        self.assertEqual(value['metrics']['measure_unique_cpu_ns_per_ack'], 9)
        self.assertEqual(value['metrics']['measure_target_cpu_ns_per_ack'], 4)
        self.assertEqual(value['terminal_counter'], 1)

    def test_pulse_cpu_uses_complete_family_and_actual_ack_denominator(self):
        for workload, n in [('demand_pulse_eval', 30002), ('demand_pulse_function', 30003)]:
            value = self.accepted(fixture('activation', 'embedded', 'memory', workload))
            self.assertEqual(value['metrics']['complete_cell_children_cpu_ns_per_workload_ack'], 200000000 / n)
            self.assertNotEqual(value['metrics']['complete_cell_children_cpu_ns_per_workload_ack'],
                                value['metrics']['pulse_unique_cpu_ns_per_workload_ack'])

    def test_cold_memory_cannot_be_relabelled_as_phase_boundaries(self):
        triple = fixture(); phase(triple[1], 'first')['memory_after'] = memory('embedded')
        with self.assertRaisesRegex(ValueError, 'defer memory'):
            self.accepted(triple)

    def test_cold_initial_memory_probe_rejected(self):
        triple = fixture(); triple[1]['lifecycle']['memory_before'] = memory('embedded')
        with self.assertRaisesRegex(ValueError, 'initial memory'):
            self.accepted(triple)

    def test_cold_tcp_ready_probe_rejected(self):
        triple = fixture(path='tcp'); triple[0]['server']['smaps_after_ready'] = 'Rss: 4096 kB\nPss: 2048 kB\n'
        with self.assertRaisesRegex(ValueError, 'readiness performed'):
            self.accepted(triple)

    def test_memory_read_before_business_ack_rejected(self):
        triple = fixture(workload='demand_cold_function')
        triple[1]['cold_after_memory']['observed_ns'] = triple[1]['first_request']['ack_ns'] + 1
        with self.assertRaisesRegex(ValueError, 'deferred cold memory time'):
            self.accepted(triple)

    def test_cold_memory_cannot_hide_inside_quiet_phase_cpu(self):
        triple = fixture()
        triple[1]['cold_after_memory']['observed_ns'] = triple[1]['first_request']['ack_ns'] + 1
        with self.assertRaisesRegex(ValueError, 'deferred cold memory time'):
            self.accepted(triple)

    def test_noncold_memory_deferral_rejected(self):
        triple = fixture('steady', workload='demand_hot_get_unused')
        phase(triple[1], 'measure')['memory_observation'] = 'deferred_until_business_ack'
        with self.assertRaisesRegex(ValueError, 'outside cold'):
            self.accepted(triple)

    def test_terminal_raw_counter_is_independently_decoded(self):
        triple = fixture(); triple[1]['terminal']['counter_reply_hex'] = encode(b'2').hex()
        with self.assertRaisesRegex(ValueError, 'raw counter'):
            self.accepted(triple)

    def test_never_lua_null_counter_and_no_function_probe(self):
        triple = fixture(workload='demand_cold_ping')
        triple[1]['terminal']['function_reply_hex'] = encode([]).hex()
        with self.assertRaisesRegex(ValueError, 'without functions'):
            self.accepted(triple)

    def test_function_persistence_requires_exact_source(self):
        triple = fixture(workload='demand_cold_function')
        raw = bytes.fromhex(triple[1]['terminal']['function_reply_hex']).replace(b'return {2,', b'return {9,')
        triple[1]['terminal']['function_reply_hex'] = raw.hex()
        with self.assertRaisesRegex(ValueError, 'source/identity'):
            self.accepted(triple)

    def test_duplicate_function_library_field_rejected(self):
        bad = [[b'library_name', b'pr158_d_demand', b'library_name', b'pr158_d_demand']]
        with self.assertRaisesRegex(ValueError, 'duplicate'):
            audit.function_reply(encode(bad).hex(), P)

    def test_business_nonce_excludes_function_load(self):
        triple = fixture(workload='demand_cold_function')
        phase(triple[1], 'first')['business_lua_commands'] = 1
        with self.assertRaisesRegex(ValueError, 'another kind'):
            self.accepted(triple)

    def test_unchecked_reply_count_rejected(self):
        triple = fixture(); phase(triple[1], 'first')['kinds']['eval']['checked_replies'] = 0
        with self.assertRaisesRegex(ValueError, 'unchecked'):
            self.accepted(triple)

    def test_missing_warmup_rejected(self):
        triple = fixture('steady', workload='demand_hot_eval')
        triple[1]['phases'] = [value for value in triple[1]['phases'] if value['name'] != 'warmup']
        with self.assertRaisesRegex(ValueError, 'missing/reordered'):
            self.accepted(triple)

    def test_steady_requires_duration_and_sample_floor(self):
        for field, amount in [('commands', 9999), ('wall_ns', 4_999_999_999)]:
            triple = fixture('steady', workload='demand_hot_eval')
            phase(triple[1], 'measure')[field] = amount
            with self.subTest(field=field), self.assertRaises(ValueError):
                self.accepted(triple)

    def test_raw_histogram_mutations_rejected(self):
        for histogram in ([[1000, 9999]], [[1000, 5000], [1000, 5000]], [[1001, 5000], [1000, 5000]], [[1000, 0]], [[True, 10000]]):
            with self.subTest(histogram=histogram), self.assertRaises(ValueError):
                audit.histogram(histogram, 10000, 'control')

    def test_serial_sum_must_fit_phase(self):
        triple = fixture(); phase(triple[1], 'first')['kinds']['eval']['histogram_ns'] = [[1000001, 1]]
        with self.assertRaisesRegex(ValueError, 'serial command latencies'):
            self.accepted(triple)

    def test_cpu_delta_tampering_rejected(self):
        triple = fixture(); phase(triple[1], 'first')['cpu']['driver_ns'] += 1
        with self.assertRaisesRegex(ValueError, 'raw clocks'):
            self.accepted(triple)

    def test_embedded_double_count_rejected(self):
        triple = fixture(); triple[1]['pids']['server'] = 1001
        with self.assertRaisesRegex(ValueError, 'second process'):
            self.accepted(triple)

    def test_tcp_pid_alias_rejected(self):
        triple = fixture(path='tcp'); triple[1]['pids']['driver'] = 1002
        with self.assertRaisesRegex(ValueError, 'PID attribution'):
            self.accepted(triple)

    def test_omitted_child_cpu_rejected(self):
        triple = fixture(path='tcp')
        triple[0]['cell_lifecycle']['children_cpu_after'] = {'user_seconds': 0, 'system_seconds': 0}
        with self.assertRaisesRegex(ValueError, 'omits measured'):
            self.accepted(triple)

    def test_nonmonotonic_cpu_phase_rejected(self):
        triple = fixture(); phase(triple[1], 'verify')['cpu'] = clocks(0, 'embedded')
        with self.assertRaisesRegex(ValueError, 'CPU chronology'):
            self.accepted(triple)

    def test_phase_outside_lifecycle_rejected(self):
        triple = fixture(); triple[1]['lifecycle']['start_ns'] += 2000000
        triple[1]['lifecycle']['wall_ns'] = triple[1]['lifecycle']['end_ns'] - triple[1]['lifecycle']['start_ns']
        with self.assertRaisesRegex(ValueError, 'chronology'):
            self.accepted(triple)

    def test_actual_forced_shutdown_cannot_count_as_normal(self):
        triple = fixture(path='tcp'); triple[0]['server']['forced_kill'] = True
        with self.assertRaisesRegex(ValueError, 'close normally'):
            self.accepted(triple)

    def test_public_ping_readiness_is_not_a_cold_cell(self):
        triple = fixture(path='tcp'); triple[0]['server']['ping_reply_hex'] = b'+PONG\r\n'.hex()
        with self.assertRaisesRegex(ValueError, 'readiness probe'):
            self.accepted(triple)

    def test_normal_reopen_preserves_raw_state(self):
        triple = fixture(path='tcp', mode='sync')
        triple[2]['terminal']['counter_reply_hex'] = encode(b'0').hex()
        with self.assertRaisesRegex(ValueError, 'raw counter'):
            self.accepted(triple)

    def test_memory_cannot_claim_durable_reopen(self):
        triple = fixture(path='tcp'); triple[0]['reopen'] = {'verified': True}
        with self.assertRaisesRegex(ValueError, 'falsely claims'):
            self.accepted(triple)

    def test_reopen_must_follow_normal_server_close(self):
        triple = fixture(path='tcp', mode='write')
        triple[0]['reopen']['server']['before_spawn_ns'] = triple[0]['server']['closed_ns'] - 1
        triple[0]['reopen']['server']['spawn_to_stdout_ready_ns'] = triple[0]['reopen']['server']['ready_ns'] - triple[0]['reopen']['server']['before_spawn_ns']
        with self.assertRaisesRegex(ValueError, 'reopen lifecycle'):
            self.accepted(triple)

    def test_partial_cell_always_rejected(self):
        triple = fixture(); triple[0]['status'] = 'partial'
        with self.assertRaisesRegex(ValueError, 'partial/failed'):
            self.accepted(triple)


class PulseControls(unittest.TestCase):
    def setUp(self):
        self.triple = fixture('activation', 'embedded', 'memory', 'demand_pulse_eval')
        self.result = self.triple[1]
        self.pulse = self.result['pulse']

    def validate(self):
        return audit.validate_result(self.triple[0], self.result, P)

    def test_complete_30000_arrivals_produce_three_fixed_10000_histograms(self):
        out = self.validate()['pulse']
        self.assertEqual([window['schedule']['samples'] for window in out['windows']], [10000] * 3)
        self.assertEqual(out['windows'][0]['service']['p99_ns'], 5000)
        self.assertEqual(out['windows'][0]['schedule']['p99_ns'], 6000)
        self.assertEqual(out['windows'][0]['schedule']['histogram_ns'], [[6000, 10000]])
        self.assertEqual(out['overlap']['first']['service']['count'], 1)
        self.assertIsNone(out['overlap']['first']['service']['p99_ns'])

    def test_small_event_overlaps_cannot_establish_tail_improvement(self):
        for event in self.validate()['pulse']['overlap'].values():
            for scope in event.values():
                self.assertLess(scope['count'], 10000)
                self.assertIsNone(scope['p99_ns'])
                self.assertEqual(scope['p99_scope'], 'descriptive only')

    def test_coordinated_omission_by_deleting_arrival_rejected(self):
        del self.pulse['ordinary'][10000]
        with self.assertRaisesRegex(ValueError, 'missing/extra scheduled'):
            self.validate()

    def test_arrival_schedule_cannot_reset_after_lateness(self):
        self.pulse['ordinary'][10000][1] += 1
        with self.assertRaisesRegex(ValueError, 'schedule reset'):
            self.validate()

    def test_raw_arrival_reorder_rejected(self):
        self.pulse['ordinary'][100], self.pulse['ordinary'][101] = self.pulse['ordinary'][101], self.pulse['ordinary'][100]
        with self.assertRaisesRegex(ValueError, 'missing, duplicated, or reordered'):
            self.validate()

    def test_changed_actual_latency_must_change_complete_histogram(self):
        self.pulse['ordinary'][10000][3] += 100
        with self.assertRaisesRegex(ValueError, 'complete service histogram'):
            self.validate()

    def test_late_send_is_retained_in_schedule_latency(self):
        self.pulse['ordinary'][0][2] += 100000
        self.pulse['ordinary'][0][3] += 100000
        out = self.validate()['pulse']['windows'][0]
        self.assertEqual(out['schedule']['max_ns'], 106000)
        self.assertEqual(out['service']['max_ns'], 5000)
        self.assertEqual(out['schedule']['samples'], 10000)

    def test_early_send_and_parallel_gets_rejected(self):
        self.pulse['ordinary'][1][2] = self.pulse['ordinary'][0][2]
        with self.assertRaisesRegex(ValueError, 'serial send/ACK'):
            self.validate()

    def test_first_function_load_cannot_be_omitted(self):
        self.triple = fixture('activation', 'embedded', 'memory', 'demand_pulse_function')
        del self.triple[1]['pulse']['events'][0]
        with self.assertRaisesRegex(ValueError, 'missing/extra Lua'):
            audit.validate_result(self.triple[0], self.triple[1], P)

    def test_event_nonce_and_counter_prefix_checked(self):
        self.pulse['events'][0]['nonce'] = 2
        with self.assertRaisesRegex(ValueError, 'nonce/counter'):
            self.validate()

    def test_first_event_bracket_cannot_omit_front_cost(self):
        self.pulse['first_event']['start_ns'] += 1
        with self.assertRaisesRegex(ValueError, 'narrowed or moved'):
            self.validate()

    def test_start_lead_uses_both_lanes_ready_observation(self):
        self.pulse['start_ready_ns'] += 1
        with self.assertRaisesRegex(ValueError, 'observed ready time'):
            self.validate()

    def test_hot_lateness_cannot_be_clipped(self):
        self.pulse['hot_start_late_ns'] = 0
        with self.assertRaisesRegex(ValueError, 'lateness differs'):
            self.validate()

    def test_first_spill_cannot_be_hidden(self):
        first, hot = self.pulse['events']
        first['ack_ns'] = self.pulse['epoch_ns'] + 4_100_000_000
        hot['send_ns'] = first['ack_ns'] + 1
        hot['ack_ns'] = hot['send_ns'] + 20000
        self.pulse['first_event']['end_ns'] = first['ack_ns']
        self.pulse['hot_event'] = {'start_ns': hot['send_ns'], 'end_ns': hot['ack_ns']}
        self.pulse['hot_start_late_ns'] = hot['send_ns'] - self.pulse['epoch_ns'] - 4_000_000_000
        phase(self.result, 'pulse')['kinds']['eval']['histogram_ns'] = [[20000, 1], [first['ack_ns'] - first['send_ns'], 1]]
        with self.assertRaisesRegex(ValueError, 'spill was hidden'):
            self.validate()
        self.pulse['first_spill'] = True
        self.assertTrue(self.validate()['pulse']['first_spill'])

    def test_empty_half_open_intervals_do_not_overlap(self):
        self.assertEqual(audit.overlap_summary([[0, 10, 10, 10]], (5, 15), 'service')['count'], 0)
        value = audit.overlap_summary([[0, 10, 10, 11]], (20, 25), 'schedule')
        self.assertEqual(value['count'], 0); self.assertIsNone(value['max_ns'])

    def test_concurrent_lane_latency_sum_may_exceed_phase_wall(self):
        phase_ = copy.deepcopy(phase(self.result, 'pulse'))
        phase_['kinds']['get']['histogram_ns'] = [[phase_['wall_ns'] // 30000, 30000]]
        phase_['kinds']['eval']['histogram_ns'] = [[phase_['wall_ns'] // 2, 2]]
        summary, _ = audit.validate_phase(phase_, 'activation', 'embedded', {'get': 30000, 'eval': 2})
        self.assertGreater(summary['latency_sum_ns'], phase_['wall_ns'])
        # This checks the coarse phase exception only. validate_pulse still
        # requires the real serial lane's raw timestamps and exact histograms.


class PairingControls(unittest.TestCase):
    def setup_pairs(self):
        case = audit.cases(P)[0]
        rows = [row for row in audit.plan(P) if all(row[k] == v for k, v in case.items())]
        metrics = {key: 100 for key in P['families']['cold']['primary_AA_gates']}
        values = [{'metrics': dict(metrics)} for _ in rows]
        return case, rows, values

    def test_all_24_ratios_and_six_blocks_retained(self):
        case, rows, values = self.setup_pairs()
        # A single adverse pair is retained even though the prospective median
        # gate passes; it is not deleted as an outlier.
        peer = max(index for index, row in enumerate(rows) if row['role'] == 'peer')
        values[peer]['metrics']['first_use_cost_ns'] = 1000
        result = audit.paired(rows, values, P, 'AA', [case])[0]
        self.assertTrue(result['aa_passed']); self.assertEqual(len(result['pairs']), 24)
        self.assertEqual(result['ratio_statistics']['first_use_cost_ns']['max'], 10)
        self.assertEqual(len(result['ratio_statistics']['first_use_cost_ns']['six_block_medians']), 6)

    def test_real_prior_order_counterexample_fails_new_prospective_strata(self):
        case = next(case for case in audit.cases(P) if case == {
            'family': 'steady', 'path': 'tcp', 'mode': 'memory', 'workload': 'demand_hot_get_unused'})
        rows = [row for row in audit.plan(P) if all(row[key] == value for key, value in case.items())]
        counterexample = [.8870, 1.1242, .7191, 1.2460, .8479, 1.3202]
        values = []
        for row in rows:
            metrics = {key: 100 for key in P['families']['steady']['primary_AA_gates']}
            if row['role'] == 'peer':
                metrics['throughput_ops_s'] *= counterexample[row['pair_index']]
            values.append({'metrics': metrics})
        result = audit.paired(rows, values, P, 'AA', [case])[0]
        gate = result['aa_metrics']['throughput_ops_s']
        self.assertTrue(gate['overall_passed'])
        self.assertAlmostEqual(gate['median_peer_over_parent'], 1.0056)
        self.assertFalse(gate['passed']); self.assertFalse(result['aa_passed'])
        self.assertEqual([value['pairs'] for value in gate['order_strata'].values()], [3, 3])
        self.assertTrue(all(not value['passed'] for value in gate['order_strata'].values()))
        for observed, expected in zip([pair['ratios']['throughput_ops_s'] for pair in result['pairs']], counterexample):
            self.assertAlmostEqual(observed, expected)

    def test_cold_and_activation_each_have_two_12_pair_quality_strata(self):
        for family, metric, lower, upper in [('cold', 'first_use_cost_ns', 89, 111),
            ('activation', 'complete_cell_children_cpu_ns_per_workload_ack', 94, 106)]:
            case = next(case for case in audit.cases(P) if case['family'] == family)
            rows = [row for row in audit.plan(P) if all(row[key] == value for key, value in case.items())]
            firsts = {row['pair_index']: row['role'] for row in rows if row['order'] == 0}
            values = []
            for row in rows:
                metrics = {key: 100 for key in P['families'][family]['primary_AA_gates']}
                if row['role'] == 'peer':
                    metrics[metric] = lower if firsts[row['pair_index']] == 'parent' else upper
                values.append({'metrics': metrics})
            with self.subTest(family=family):
                result = audit.paired(rows, values, P, 'AA', [case])[0]
                gate = result['aa_metrics'][metric]
                self.assertTrue(gate['overall_passed']); self.assertFalse(gate['passed'])
                self.assertEqual([value['pairs'] for value in gate['order_strata'].values()], [12, 12])
                self.assertEqual(len(result['pairs']), 24)

    def test_strata_cannot_drop_or_reassign_pair_order_to_pass(self):
        case, rows, values = self.setup_pairs()
        rows = copy.deepcopy(rows)
        rows[0]['order'], rows[1]['order'] = rows[1]['order'], rows[0]['order']
        result = audit.paired(rows, values, P, 'AA', [case])[0]
        self.assertFalse(result['aa_passed'])
        self.assertTrue(all(gate['overall_passed'] for gate in result['aa_metrics'].values()))

    def test_zero_denominator_fails_required_gate(self):
        case, rows, values = self.setup_pairs()
        parent = next(index for index, row in enumerate(rows) if row['role'] == 'parent')
        values[parent]['metrics']['first_use_cost_ns'] = 0
        result = audit.paired(rows, values, P, 'AA', [case])[0]
        self.assertFalse(result['aa_passed'])
        self.assertIsNone(result['ratio_statistics']['first_use_cost_ns']['median'])
        self.assertEqual(result['ratio_statistics']['first_use_cost_ns']['undefined_pairs'], 1)

    def test_missing_or_duplicate_pair_does_not_disappear(self):
        case, rows, values = self.setup_pairs()
        for trial_rows, trial_values in [(rows[:-1], values[:-1]), (rows + rows[:1], values + values[:1])]:
            result = audit.paired(trial_rows, trial_values, P, 'AA', [case])[0]
            self.assertFalse(result['complete']); self.assertFalse(result['aa_passed'])

    def test_all_families_must_pass_before_ab(self):
        aa = {'valid': True, 'comparison': 'AA', 'aa_gate': {'ab_allowed': False}, 'finished_ns': 1,
              'started_ns': 0, 'binary_sha256': {'parent': {}}, 'global_deadline_ns': 100, 'private_gate_sha256': 'f' * 64}
        ab = {**aa, 'comparison': 'AB', 'started_ns': 2}
        with self.assertRaisesRegex(ValueError, 'despite failed AA'):
            audit.comparison([aa, ab])
        aa['aa_gate']['ab_allowed'] = True
        ab['started_ns'] = 0
        with self.assertRaisesRegex(ValueError, 'before all AA'):
            audit.comparison([aa, ab])

    def test_measured_parent_elf_cannot_change_between_panels(self):
        aa = {'valid': True, 'comparison': 'AA', 'aa_gate': {'ab_allowed': True}, 'finished_ns': 1,
              'started_ns': 0, 'binary_sha256': {'parent': {'driver': 'a'}}, 'global_deadline_ns': 100,
              'private_gate_sha256': 'f' * 64}
        ab = {**aa, 'comparison': 'AB', 'started_ns': 2, 'binary_sha256': {'parent': {'driver': 'b'}}}
        with self.assertRaisesRegex(ValueError, 'parent ELF changed'):
            audit.comparison([aa, ab])


class IdentityControls(unittest.TestCase):
    def meta(self):
        return {'comparison': 'AA', 'identities': {'parent': synthetic_identity(), 'peer': synthetic_identity()}}

    def test_native_library_inputs_may_defer_thin_lto_to_final_link(self):
        audit.identities(self.meta(), P)

    def test_retention_metadata_does_not_change_original_input_identity(self):
        meta = self.meta()
        for identity in meta['identities'].values():
            for item in identity['runtime_libraries'].values():
                item.update(retained_path='/retained/example', artifact_path='/artifact/example')
        audit.identities(meta, P)

    def test_legacy_final_lto_off_is_rejected(self):
        meta = self.meta()
        codegen = meta['identities']['parent']['actual_codegen']['server']
        codegen['argv'][-1] = 'lto=off'; codegen['resolved_codegen']['lto'] = 'off'
        with self.assertRaisesRegex(ValueError, 'ThinLTO'):
            audit.identities(meta, P)

    def test_legacy_codegen128_and_debug0_are_rejected(self):
        for option in ('codegen-units=128', 'debuginfo=0'):
            meta = self.meta(); identity = meta['identities']['parent']
            codegen = identity['actual_codegen']['omnilua']
            codegen['argv'] += ['-C', option]; codegen['resolved_codegen'] = audit.rustc_options(codegen['argv'])
            with self.subTest(option=option), self.assertRaisesRegex(ValueError, 'CGU1'):
                audit.identities(meta, P)

    def test_actual_feature_omission_is_rejected(self):
        meta = self.meta()
        meta['identities']['parent']['full_feature_verification']['nazo-state-server'] = {'features': ['default'], 'profile': {'opt_level': '3'}}
        with self.assertRaisesRegex(ValueError, 'capability/profile'):
            audit.identities(meta, P)

    def test_oracle_runtime_hash_mismatch_rejected(self):
        meta = self.meta()
        meta['identities']['parent']['runtime_libraries']['omnilua']['sha256'] = '0' * 64
        with self.assertRaisesRegex(ValueError, 'runtime bytes/link input'):
            audit.identities(meta, P)

    def test_wrong_common_exact_is_rejected(self):
        meta = self.meta(); meta['identities']['parent']['public_oracles']['executed'][0]['name'] = 'unrelated_old_exact'
        with self.assertRaisesRegex(ValueError, 'oracle identity/pass'):
            audit.identities(meta, P)

    def test_aa_binary_alias_is_verified(self):
        meta = self.meta(); meta['identities']['peer']['executables']['driver']['sha256'] = '0' * 64
        with self.assertRaisesRegex(ValueError, 'same measured ELF'):
            audit.identities(meta, P)


class FileControls(unittest.TestCase):
    def test_report_hash_and_original_path_required(self):
        with tempfile.TemporaryDirectory() as directory:
            folder = Path(directory); file = folder / 'cell-0000/driver.stdout'
            file.parent.mkdir(); file.write_text('{"status":"ok"}\n')
            ref = {'path': 'cell-0000/driver.stdout', 'bytes': file.stat().st_size, 'sha256': audit.file_digest(file)}
            self.assertEqual(audit.referenced_report(folder, ref, ref['path'])[0], {'status': 'ok'})
            file.write_text('{"status":"no"}\n')
            with self.assertRaisesRegex(ValueError, 'fingerprint'):
                audit.referenced_report(folder, ref, ref['path'])

    def test_symlink_and_relative_traversal_rejected(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory); folder = root / 'panel'; folder.mkdir()
            outside = root / 'outside'; outside.write_text('{}')
            (folder / 'cell-0000').mkdir(); (folder / 'cell-0000/driver.stdout').symlink_to(outside)
            for locator in ('../outside', 'cell-0000/driver.stdout'):
                ref = {'path': locator, 'bytes': 2, 'sha256': audit.file_digest(outside)}
                with self.subTest(locator=locator), self.assertRaisesRegex(ValueError, 'escaped'):
                    audit.referenced_report(folder, ref, locator)

    def test_complete_marker_cannot_hide_partial_or_missing_rows(self):
        with tempfile.TemporaryDirectory() as directory:
            folder = Path(directory)
            meta = {'schema': P['panel_schema'], 'protocol': P, 'comparison': 'AA', 'started_ns': 1,
                    'global_deadline_ns': 10**15, 'identities': {'parent': synthetic_identity(), 'peer': synthetic_identity()}}
            for name, value in [('metadata.json', meta), ('plan.json', audit.plan(P)),
                                ('complete.json', {'status': 'complete', 'cells': 1728, 'finished_ns': 2, 'no_retry': True}),
                                ('partial.json', {'status': 'partial'})]:
                (folder / name).write_text(json.dumps(value))
            (folder / 'runs.jsonl').write_text('')
            envelope = {'started_ns': 0, 'deadline_ns': 10**15, 'private_gate_sha256': 'a' * 64,
                        'private_audit_sha256': 'b' * 64, 'cpu_topology_sha256': 'c' * 64}
            with patch.object(audit, 'execution_envelope', return_value=envelope):
                result = audit.audit(folder, P, io.StringIO())
            self.assertFalse(result['valid']); self.assertFalse(result['aa_gate']['ab_allowed'])
            self.assertTrue(any('partial receipt' in error for error in result['errors']))
            self.assertTrue(any('expected 1728' in error for error in result['errors']))


def private_receipt():
    gate = P['required_correctness_gate']
    codegen = {'flags': {'opt-level': '3', 'lto': 'thin', 'codegen-units': '1', 'debuginfo': '1'},
               'features': P['build']['expected_features']['nazo-state-server']}
    normal = {'sha256': 'a' * 64, 'bytes': 12345, 'runtime_libraries': {'synthetic': {'sha256': 'c' * 64}}, 'actual_codegen': codegen}
    negative = {**normal, 'sha256': 'b' * 64, 'bytes': 12443}
    return {'schema': P['required_correctness_gate']['producer_schema'],
            'source_sha': P['candidate_commit'], 'source_tree': P['candidate_tree'], 'status': 'complete',
            'positive_results': [{'exact': exact, 'passed': True} for exact in gate['positive_exacts']],
            'negative_result': {'expected_failure': True, 'marker': gate['negative_marker']},
            'source_inputs_match_after_normal_build': True, 'restored_inputs_match': True,
            'final_inputs_match': True, 'shutdown_source_restored': True,
            'negative_source': {'path': gate['negative_source_path'],
                'normal': {'bytes': 1000, 'sha256': 'd' * 64}, 'negative': {'bytes': 902, 'sha256': 'e' * 64}},
            'normal_binary': normal, 'negative_binary': negative}


def independent_private_receipt(producer, fingerprint):
    return {'schema': P['required_correctness_gate']['independent_audit_schema'], 'status': 'verified',
            'findings': [], 'checks': 1, 'producer_receipt_sha256': fingerprint,
            'evidence_inventory_sha256': '1' * 64, 'auditor_sha256': '2' * 64,
            'metrics': {'candidate': P['candidate_commit'], 'tree': P['candidate_tree'],
                'passed_exacts': list(P['required_correctness_gate']['positive_exacts']),
                'builds': {name: {'sha256': producer[original]['sha256'], 'bytes': producer[original]['bytes'],
                                 'actual_codegen': copy.deepcopy(producer[original]['actual_codegen']['flags'])}
                          for name, original in (('normal', 'normal_binary'), ('without-stopped-check', 'negative_binary'))}}}


def synthetic_topology(groups=None, allowed=None):
    # Explicit group fixtures, with all known siblings retained even when the
    # process is allowed only part of a guest core. No live host is queried.
    if groups is None:
        groups = [(0, cpu, [cpu]) for cpu in range(4)]
    if allowed is None:
        allowed = sorted(cpu for _, _, cpus in groups for cpu in cpus)
    record = {'schema': P['cpu_isolation']['record_schema'], 'scope': P['cpu_isolation']['scope'],
              'allowed_cpus': list(allowed), 'cpus': {}, 'groups': []}
    for package, core, members in sorted(groups):
        visible = sorted(set(members) & set(allowed))
        if not visible:
            continue
        record['groups'].append({'package_id': package, 'core_id': core, 'cpus': visible})
        for cpu in visible:
            texts = {'physical_package_id': str(package), 'core_id': str(core),
                     'thread_siblings_list': ','.join(map(str, members))}
            files = {}
            for name, text in texts.items():
                raw = (text + '\n').encode('ascii')
                files[name] = {'path': f'/sys/devices/system/cpu/cpu{cpu}/topology/{name}',
                               'text': raw.decode('ascii'), 'bytes': len(raw), 'sha256': hashlib.sha256(raw).hexdigest()}
            record['cpus'][str(cpu)] = {'physical_package_id': package, 'core_id': core,
                                      'thread_siblings_list': list(members), 'files': files}
    record['server_cpus'] = [cpu for group in record['groups'][:-1] for cpu in group['cpus']]
    record['driver_cpus'] = list(record['groups'][-1]['cpus'])
    return record


class PrivateReceiptControls(unittest.TestCase):
    def test_actual_status_schema_needs_no_invented_passed_wrapper(self):
        value = private_receipt()
        self.assertNotIn('passed', value)
        audit.validate_private_receipt(value, P)

    def test_private_pending_or_failed_status_rejected(self):
        for status in ('running', 'failed'):
            value = private_receipt(); value['status'] = status
            with self.subTest(status=status), self.assertRaisesRegex(ValueError, 'exact candidate'):
                audit.validate_private_receipt(value, P)

    def test_eleven_boolean_passes_cannot_replace_exact_identities(self):
        value = private_receipt(); value['positive_results'][0]['exact'] = value['positive_results'][1]['exact']
        with self.assertRaisesRegex(ValueError, 'exact inventory'):
            audit.validate_private_receipt(value, P)

    def test_unexpected_counterfactual_success_is_not_accepted(self):
        value = private_receipt(); value['negative_result']['expected_failure'] = False
        with self.assertRaisesRegex(ValueError, 'counterfactual'):
            audit.validate_private_receipt(value, P)

    def test_counterfactual_wrong_failure_marker_rejected(self):
        value = private_receipt(); value['negative_result']['marker'] = 'unrelated panic'
        with self.assertRaisesRegex(ValueError, 'counterfactual'):
            audit.validate_private_receipt(value, P)

    def test_every_input_restore_flag_required(self):
        for name in ('source_inputs_match_after_normal_build', 'restored_inputs_match', 'final_inputs_match', 'shutdown_source_restored'):
            value = private_receipt(); value[name] = False
            with self.subTest(name=name), self.assertRaisesRegex(ValueError, 'not restored'):
                audit.validate_private_receipt(value, P)

    def test_negative_source_cannot_delete_a_larger_fence(self):
        value = private_receipt(); value['negative_source']['negative']['bytes'] = 900
        with self.assertRaisesRegex(ValueError, 'another source boundary'):
            audit.validate_private_receipt(value, P)

    def test_negative_must_use_distinct_elf_and_same_runtime_inputs(self):
        value = private_receipt(); value['negative_binary']['sha256'] = value['normal_binary']['sha256']
        with self.assertRaisesRegex(ValueError, 'ELF or unchanged runtime'):
            audit.validate_private_receipt(value, P)

    def test_private_profile_is_actual_native_release(self):
        value = private_receipt(); value['normal_binary']['actual_codegen']['flags']['codegen-units'] = '128'
        with self.assertRaisesRegex(ValueError, 'native profile'):
            audit.validate_private_receipt(value, P)


class EnvelopeControls(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.folder = self.root / 'demand-aa'; self.folder.mkdir()
        self.p = copy.deepcopy(P)
        receipt = private_receipt()
        raw = self.root / 'private-correctness-receipt.json'; raw.write_text(json.dumps(receipt))
        digest = audit.file_digest(raw)
        self.p['required_correctness_gate']['receipt_sha256'] = digest
        independent = independent_private_receipt(receipt, digest)
        audit_path = self.root / 'private-independent-audit.json'; audit_path.write_text(json.dumps(independent))
        audit_digest = audit.file_digest(audit_path)
        self.p['required_correctness_gate']['audit_receipt_sha256'] = audit_digest
        self.meta = {'started_ns': 200, 'comparison': 'AA', 'global_deadline_ns': 1 + 16200 * audit.NS}
        self.manifest = {'protocol': self.p, 'started_ns': 1, 'global_deadline_ns': self.meta['global_deadline_ns'],
                         'no_retry': True, 'native_profile_overrides': {}, 'affinity': [0, 1, 2, 3],
                         'server_cpus': '0,1,2', 'driver_cpus': '3',
                         'private_correctness_gate': {'sha256': digest, 'receipt': receipt},
                         'private_correctness_audit': {'sha256': audit_digest, 'bytes': audit_path.stat().st_size, 'receipt': independent},
                         'source_proof': {'verified': True, 'production_base': {'verified': True, 'commit': P['production_base'],
                            'tree': P['production_base_tree']}, 'roles': {role: {'commit': P[role + '_commit'],
                            'tree': P[role + '_tree']} for role in ('parent', 'candidate')}}, 'commands': []}
        for role in ('parent', 'candidate'):
            for suffix in ('source-manifest-before', 'cargo-build', 'link-driver', 'public-oracle-build',
                           'public-lua_runtime-list', 'public-lua_runtime', 'public-tcp-list', 'public-tcp',
                           'source-manifest-after'):
                self.manifest['commands'].append({'name': role + '/' + suffix, 'exit_code': 0,
                                                  'started_ns': 50, 'finished_ns': 100})
        builds = {role: synthetic_identity(role) for role in ('parent', 'candidate')}
        common = self.root / 'common'; common.mkdir()
        inventory = {}
        for name in builds['parent']['common_driver_sources']:
            path = common / name; path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text('synthetic source control: ' + name)
            inventory[name] = audit.file_digest(path)
        for role, identity in builds.items():
            identity['common_driver_sources'] = dict(inventory)
            link = next(value for value in self.manifest['commands'] if value['name'] == role + '/link-driver')
            link['command'] = copy.deepcopy(identity['driver_codegen'])
            for stream in ('stdout', 'stderr'):
                path = self.root / role / ('link-driver.' + stream); path.parent.mkdir(exist_ok=True)
                path.write_text('synthetic completed linker log')
                link[stream] = {'path': str(path), 'bytes': path.stat().st_size, 'sha256': audit.file_digest(path)}
        self.manifest['builds'] = builds
        self.manifest['common_files'] = inventory
        self.manifest['source_proof']['common_oracle_sources'] = {'Cargo.lock': {'sha256': 'b' * 64}}
        self.meta['identities'] = {'parent': copy.deepcopy(builds['parent']), 'peer': copy.deepcopy(builds['parent'])}
        self.manifest['cpu_topology'] = synthetic_topology()
        (self.root / 'cpu-topology.json').write_text(json.dumps(self.manifest['cpu_topology']))

    def check(self):
        (self.root / 'manifest.json').write_text(json.dumps(self.manifest))
        return audit.execution_envelope(self.folder, self.meta, self.p)

    def test_same_exact_private_gate_and_all_builds_precede_measurement(self):
        self.assertEqual(self.check()['server_cpus'], '0,1,2')

    def test_build_or_oracle_cannot_overlap_measurement(self):
        self.manifest['commands'][-1]['finished_ns'] = 201
        with self.assertRaisesRegex(ValueError, 'overlapped or followed'):
            self.check()

    def test_private_original_receipt_bytes_must_match(self):
        file = self.root / 'private-correctness-receipt.json'
        file.write_text(file.read_text() + '\n')
        with self.assertRaisesRegex(ValueError, 'does not accept exact'):
            self.check()

    def test_correctness_gate_from_another_candidate_is_rejected(self):
        receipt = self.manifest['private_correctness_gate']['receipt']
        receipt['source_sha'] = P['parent_commit']
        raw = self.root / 'private-correctness-receipt.json'; raw.write_text(json.dumps(receipt))
        digest = audit.file_digest(raw)
        self.p['required_correctness_gate']['receipt_sha256'] = digest
        self.manifest['private_correctness_gate']['sha256'] = digest
        with self.assertRaisesRegex(ValueError, 'does not accept exact'):
            self.check()

    def test_named_command_cannot_be_retried(self):
        self.manifest['commands'].append(copy.deepcopy(self.manifest['commands'][0]))
        with self.assertRaisesRegex(ValueError, 'retried'):
            self.check()

    def test_disjoint_cpu_roles_required(self):
        self.manifest['driver_cpus'] = '2,3'
        with self.assertRaisesRegex(ValueError, 'CPU sets overlap'):
            self.check()

    def test_common_oracle_parent_cannot_hide_another_production_base(self):
        self.manifest['source_proof']['production_base']['commit'] = P['parent_commit']
        with self.assertRaisesRegex(ValueError, 'production/common-parent'):
            self.check()

    def test_global_budget_cannot_be_extended(self):
        self.manifest['global_deadline_ns'] += 1
        self.meta['global_deadline_ns'] += 1
        with self.assertRaisesRegex(ValueError, 'prospective budget'):
            self.check()

    def test_ab_needs_completed_all_family_aa_analysis(self):
        self.meta['comparison'] = 'AB'
        self.meta['identities']['peer'] = copy.deepcopy(self.manifest['builds']['candidate'])
        self.manifest.update(demand_ab_started=True, aa_gate={'ab_allowed': True})
        self.manifest['commands'].append({'name': 'demand-aa-analysis', 'exit_code': 0, 'finished_ns': 201})
        with self.assertRaisesRegex(ValueError, 'before independent'):
            self.check()
        self.manifest['commands'][-1]['finished_ns'] = 199
        self.check()


class CommandControls(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory(); self.addCleanup(self.temp.cleanup)
        self.folder = Path(self.temp.name)
        self.path = self.folder / 'cell-0000/driver.stdout'; self.path.parent.mkdir()
        self.row, self.result, _ = fixture(workload='demand_cold_ping')
        self.identity = synthetic_identity()
        self.path.write_text(json.dumps(self.result))
        self.path.with_name('driver.stderr').write_text('synthetic control\n')
        self.ref = {'path': 'cell-0000/driver.stdout', 'sha256': audit.file_digest(self.path), 'bytes': self.path.stat().st_size}
        self.command = {'exit_code': 0, 'started_ns': self.row['cell_lifecycle']['start_ns'] + 1,
                        'finished_ns': self.row['cell_lifecycle']['end_ns'] - 1,
                        'command': ['taskset', '-c', '0,1', '/binary/driver', '--path', 'embedded', '--mode', 'memory',
                                    '--workload', 'demand_cold_ping', '--seconds', '5', '--min-samples', '10000',
                                    '--warmup-samples', '32', '--shards', '4', '--label', 'parent',
                                    '--data-root', '/synthetic/data-aa/cell-0000']}
        for name in ('driver.stdout', 'driver.stderr'):
            file = self.path.with_name(name)
            self.command[name] = {'sha256': audit.file_digest(file), 'bytes': file.stat().st_size}

    def check(self):
        self.path.with_name('command.json').write_text(json.dumps(self.command))
        return audit.command_receipt(self.path, self.ref, self.result, self.row, self.identity, cpus='0,1')

    def test_raw_command_and_report_reference_match(self):
        self.check()

    def test_actual_command_cannot_shorten_requested_duration(self):
        i = self.command['command'].index('--seconds'); self.command['command'][i + 1] = '4'
        with self.assertRaisesRegex(ValueError, 'command settings differ'):
            self.check()

    def test_command_cannot_execute_another_elf(self):
        self.command['command'][3] = '/binary/other'
        with self.assertRaisesRegex(ValueError, 'another ELF'):
            self.check()

    def test_command_cannot_reuse_another_cell_storage(self):
        self.command['command'][-1] = '/synthetic/data-aa/cell-0001'
        with self.assertRaisesRegex(ValueError, 'fresh data root'):
            self.check()

    def test_command_cannot_change_reserved_cpu_role(self):
        self.command['command'][2] = '2'
        with self.assertRaisesRegex(ValueError, 'affinity differs'):
            self.check()

    def test_duplicate_option_rejected_even_if_one_value_is_right(self):
        self.command['command'] += ['--seconds', '5']
        with self.assertRaisesRegex(ValueError, 'duplicated'):
            self.check()

    def test_stderr_original_bytes_required(self):
        self.path.with_name('driver.stderr').write_text('changed evidence')
        with self.assertRaisesRegex(ValueError, 'log bytes differ'):
            self.check()

    def test_one_valid_streamed_cell_does_not_become_a_complete_panel(self):
        self.check()
        self.row['driver_report'] = self.ref
        meta = {'schema': P['panel_schema'], 'protocol': P, 'comparison': 'AA',
                'started_ns': self.row['cell_lifecycle']['start_ns'] - 1, 'global_deadline_ns': 10**15,
                'identities': {'parent': self.identity, 'peer': synthetic_identity()}}
        for name, value in [('metadata.json', meta), ('plan.json', audit.plan(P)),
                            ('complete.json', {'status': 'complete', 'cells': 1728,
                             'finished_ns': self.row['cell_lifecycle']['end_ns'] + 1, 'no_retry': True})]:
            (self.folder / name).write_text(json.dumps(value))
        (self.folder / 'runs.jsonl').write_text(json.dumps(self.row) + '\n')
        envelope = {'started_ns': 0, 'deadline_ns': 10**15, 'private_gate_sha256': 'a' * 64,
                    'private_audit_sha256': 'b' * 64, 'cpu_topology_sha256': 'c' * 64,
                    'server_cpus': '0,1', 'driver_cpus': '2'}
        with patch.object(audit, 'execution_envelope', return_value=envelope):
            result = audit.audit(self.folder, P, io.StringIO())
        self.assertEqual(result['observed_rows'], 1)
        self.assertTrue(result['observations'][0]['valid'], result['errors'])
        self.assertFalse(result['valid']); self.assertFalse(result['aa_gate']['ab_allowed'])


class BoundaryReviewControls(unittest.TestCase):
    def envelope(self):
        context = EnvelopeControls()
        context.setUp()
        self.addCleanup(context.doCleanups)
        return context

    def test_real_producer_binding_has_a_valid_shape(self):
        context = self.envelope()
        context.check()

    def test_internally_consistent_aa_identity_cannot_drift_from_actual_build(self):
        context = self.envelope()
        for role in ('parent', 'peer'):
            context.meta['identities'][role]['executables']['driver']['sha256'] = '0' * 64
        audit.identities(context.meta, context.p)  # This old internal-only check passes.
        with self.assertRaisesRegex(ValueError, 'actual producer build'):
            context.check()

    def test_driver_identity_must_match_original_executed_link_command(self):
        context = self.envelope()
        link = next(row for row in context.manifest['commands'] if row['name'] == 'parent/link-driver')
        link['command'] = ['another', 'link', 'command']
        with self.assertRaisesRegex(ValueError, 'executed link command'):
            context.check()

    def test_saved_driver_source_bytes_are_rehashed(self):
        context = self.envelope()
        (context.root / 'common/lua_path_bench/demand.rs').write_text('different source')
        with self.assertRaisesRegex(ValueError, 'source bytes differ'):
            context.check()

    def test_cargo_lock_identity_is_bound_to_actual_source_proof(self):
        context = self.envelope()
        context.manifest['source_proof']['common_oracle_sources']['Cargo.lock']['sha256'] = '0' * 64
        with self.assertRaisesRegex(ValueError, 'Cargo lock differs'):
            context.check()

    def test_driver_cannot_link_another_arm_runtime_even_if_metadata_agrees(self):
        context = self.envelope()
        identity = context.manifest['builds']['parent']
        i = identity['driver_codegen'].index('nazo_state=/runtime/nazo-state.rlib')
        identity['driver_codegen'][i] = 'nazo_state=/other/runtime.rlib'
        context.meta['identities'] = {'parent': copy.deepcopy(identity), 'peer': copy.deepcopy(identity)}
        link = next(row for row in context.manifest['commands'] if row['name'] == 'parent/link-driver')
        link['command'] = copy.deepcopy(identity['driver_codegen'])
        with self.assertRaisesRegex(ValueError, 'linked another runtime'):
            context.check()

    def test_private_independent_original_bytes_are_required(self):
        context = self.envelope()
        path = context.root / 'private-independent-audit.json'; path.write_text(path.read_text() + ' ')
        with self.assertRaisesRegex(ValueError, 'original bytes differ'):
            context.check()

    def test_independent_audit_must_bind_the_actual_producer_receipt(self):
        context = self.envelope()
        independent = copy.deepcopy(context.manifest['private_correctness_audit']['receipt'])
        independent['producer_receipt_sha256'] = '0' * 64
        with self.assertRaisesRegex(ValueError, 'another producer receipt'):
            audit.validate_private_audit(independent, context.manifest['private_correctness_gate']['receipt'],
                context.manifest['private_correctness_gate']['sha256'], context.p)

    def test_independent_audit_must_describe_the_same_test_elf(self):
        context = self.envelope()
        independent = copy.deepcopy(context.manifest['private_correctness_audit']['receipt'])
        independent['metrics']['builds']['normal']['bytes'] += 1
        with self.assertRaisesRegex(ValueError, 'another test ELF'):
            audit.validate_private_audit(independent, context.manifest['private_correctness_gate']['receipt'],
                context.manifest['private_correctness_gate']['sha256'], context.p)

    def test_independent_codegen_is_the_actual_flat_flags_not_a_rewrapped_record(self):
        context = self.envelope()
        independent = copy.deepcopy(context.manifest['private_correctness_audit']['receipt'])
        original = context.manifest['private_correctness_gate']['receipt']
        audit.validate_private_audit(independent, original,
            context.manifest['private_correctness_gate']['sha256'], context.p)
        independent['metrics']['builds']['normal']['actual_codegen'] = copy.deepcopy(original['normal_binary']['actual_codegen'])
        with self.assertRaisesRegex(ValueError, 'another test ELF'):
            audit.validate_private_audit(independent, original,
                context.manifest['private_correctness_gate']['sha256'], context.p)

    def test_standalone_ab_cannot_be_accepted_or_audited(self):
        with self.assertRaisesRegex(ValueError, 'same-invocation AA'):
            audit.comparison([{'valid': True, 'comparison': 'AB'}])
        with tempfile.TemporaryDirectory() as directory:
            folder = Path(directory); (folder / 'metadata.json').write_text('{"comparison":"AB"}')
            with self.assertRaisesRegex(ValueError, 'standalone AB audit is forbidden'):
                audit.audit(folder, P)
            with self.assertRaisesRegex(ValueError, 'standalone AB'):
                audit.input_order([folder])

    def test_ab_requires_fresh_aa_gate_in_this_cli_invocation(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            for comparison in ('AA', 'AB'):
                folder = root / comparison; folder.mkdir()
                (folder / 'metadata.json').write_text(json.dumps({'comparison': comparison}))
            out = root / 'comparison.json'
            arguments = ['lua_demand_analyze.py', '--protocol', str(audit.PROTOCOL_PATH),
                         '--input', str(root / 'AA'), '--input', str(root / 'AB'), '--output', str(out)]
            fresh_failed_aa = {'valid': True, 'comparison': 'AA', 'aa_gate': {'ab_allowed': False}}
            with patch('sys.argv', arguments), patch.object(audit, 'load_protocol', return_value=P), \
                    patch.object(audit, '_audit_panel', return_value=fresh_failed_aa) as recompute:
                self.assertEqual(audit.main(), 1)
                self.assertEqual(recompute.call_count, 1)
            self.assertFalse(json.loads(out.read_text())['valid'])

    def test_cumulative_child_ledger_cannot_recount_an_earlier_cell(self):
        previous = {'children_cpu_after': {'user_seconds': .2, 'system_seconds': .1}, 'parent_cpu_after_ns': 2000}
        current = {'children_cpu_before': {'user_seconds': .2, 'system_seconds': .1}, 'parent_cpu_before_ns': 2001}
        audit.ledger_continuity(previous, current)
        current['children_cpu_before']['user_seconds'] = 0
        with self.assertRaisesRegex(ValueError, 'duplicated or omitted'):
            audit.ledger_continuity(previous, current)

    def test_child_ledger_cannot_omit_between_cell_work(self):
        previous = {'children_cpu_after': {'user_seconds': .2, 'system_seconds': .1}, 'parent_cpu_after_ns': 2000}
        current = {'children_cpu_before': {'user_seconds': .3, 'system_seconds': .1}, 'parent_cpu_before_ns': 2001}
        with self.assertRaisesRegex(ValueError, 'duplicated or omitted'):
            audit.ledger_continuity(previous, current)

    def test_new_panel_cpu_ledger_is_independent_not_cross_process(self):
        fresh = {'children_cpu_before': {'user_seconds': 0, 'system_seconds': 0}, 'parent_cpu_before_ns': 1}
        audit.ledger_continuity(None, fresh)
        audit.ledger_continuity(None, fresh)

    def test_collector_cpu_cannot_reverse_inside_a_panel(self):
        previous = {'children_cpu_after': {'user_seconds': .2, 'system_seconds': .1}, 'parent_cpu_after_ns': 2000}
        current = {'children_cpu_before': {'user_seconds': .2, 'system_seconds': .1}, 'parent_cpu_before_ns': 1000}
        with self.assertRaisesRegex(ValueError, 'reset or reversed'):
            audit.ledger_continuity(previous, current)


class TopologyControls(unittest.TestCase):
    def check(self, record, server=None, driver=None):
        manifest = {'affinity': record['allowed_cpus'],
                    'server_cpus': ','.join(map(str, record['server_cpus'])) if server is None else server,
                    'driver_cpus': ','.join(map(str, record['driver_cpus'])) if driver is None else driver}
        return audit.validate_cpu_topology(record, manifest, P)

    @staticmethod
    def raw(record, cpu, name, text):
        raw = text.encode('ascii')
        record['cpus'][str(cpu)]['files'][name].update(text=text, bytes=len(raw), sha256=hashlib.sha256(raw).hexdigest())

    def test_adjacent_smt_siblings_are_kept_in_one_role(self):
        record = synthetic_topology([(0, 0, [0, 1]), (0, 1, [2, 3])])
        self.assertEqual([group['cpus'] for group in self.check(record)], [[0, 1], [2, 3]])

    def test_interleaved_smt_siblings_are_kept_in_one_role(self):
        record = synthetic_topology([(0, 0, [0, 2]), (0, 1, [1, 3])])
        self.check(record)
        self.assertEqual(record['server_cpus'], [0, 2]); self.assertEqual(record['driver_cpus'], [1, 3])

    def test_server_cpu_order_follows_groups_not_global_numeric_sort(self):
        record = synthetic_topology([(0, 0, [0, 2]), (1, 0, [1, 3]), (2, 0, [4, 5])])
        self.check(record)
        self.assertEqual(record['server_cpus'], [0, 2, 1, 3])
        with self.assertRaisesRegex(ValueError, 'entire observed guest core'):
            self.check(record, server='0,1,2,3')

    def test_partial_affinity_preserves_unassigned_sibling_observation(self):
        record = synthetic_topology([(0, 0, [0, 1]), (0, 1, [2, 3])], allowed=[0, 2])
        self.assertEqual([group['cpus'] for group in self.check(record)], [[0], [2]])
        self.assertEqual(record['cpus']['0']['thread_siblings_list'], [0, 1])

    def test_same_core_id_on_distinct_packages_is_not_one_group(self):
        record = synthetic_topology([(0, 0, [0, 1]), (1, 0, [2, 3])])
        self.assertEqual(len(self.check(record)), 2)

    def test_one_guest_group_cannot_supply_two_isolated_roles(self):
        record = synthetic_topology([(0, 0, [0, 1, 2, 3])])
        with self.assertRaisesRegex(ValueError, 'at least two observed'):
            self.check(record)

    def test_old_disjoint_logical_split_still_shares_a_guest_core(self):
        record = synthetic_topology([(0, 0, [0, 1]), (0, 1, [2, 3])])
        self.assertFalse(set([0, 1, 2]) & set([3]))
        with self.assertRaisesRegex(ValueError, 'entire observed guest core'):
            self.check(record, server='0,1,2', driver='3')

    def test_raw_topology_bytes_are_rehashed(self):
        record = synthetic_topology(); record['cpus']['0']['files']['core_id']['text'] = '1\n'
        with self.assertRaisesRegex(ValueError, 'original bytes/fingerprint'):
            self.check(record)

    def test_parsed_identifier_cannot_disagree_with_raw_sysfs(self):
        record = synthetic_topology(); record['cpus']['0']['core_id'] = 99
        with self.assertRaisesRegex(ValueError, 'identifier differs from original'):
            self.check(record)

    def test_unknown_raw_identifier_is_not_inferred(self):
        record = synthetic_topology(); self.raw(record, 0, 'physical_package_id', '-1\n')
        with self.assertRaisesRegex(ValueError, 'unknown or invalid'):
            self.check(record)

    def test_allowed_siblings_must_agree_with_observed_package_core(self):
        record = synthetic_topology([(0, 0, [0, 1]), (0, 1, [2, 3])])
        record['cpus']['0']['thread_siblings_list'] = [0, 2]
        self.raw(record, 0, 'thread_siblings_list', '0,2\n')
        with self.assertRaisesRegex(ValueError, 'siblings disagree'):
            self.check(record)

    def test_raw_range_notation_is_reconstructed(self):
        record = synthetic_topology([(0, 0, [0, 1]), (0, 1, [2, 3])])
        self.raw(record, 0, 'thread_siblings_list', '0-1\n')
        self.check(record)

    def test_corrupt_range_does_not_trigger_unbounded_expansion(self):
        record = synthetic_topology(); self.raw(record, 0, 'thread_siblings_list', '0-99999999999999\n')
        with self.assertRaisesRegex(ValueError, 'bounded declared inventory'):
            self.check(record)

    def test_duplicate_or_missing_allowed_cpu_is_rejected(self):
        for mutation in ('duplicate', 'missing'):
            record = synthetic_topology()
            if mutation == 'duplicate':
                record['allowed_cpus'].append(3)
            else:
                del record['cpus']['3']
            with self.subTest(mutation=mutation), self.assertRaisesRegex(ValueError, 'affinity'):
                self.check(record)

    def test_original_topology_file_cannot_drift_from_manifest(self):
        context = EnvelopeControls(); context.setUp(); self.addCleanup(context.doCleanups)
        path = context.root / 'cpu-topology.json'
        record = json.loads(path.read_text()); record['scope'] = 'invented host exclusivity'
        path.write_text(json.dumps(record))
        with self.assertRaisesRegex(ValueError, 'retained guest topology differs'):
            context.check()

    def test_panel_comparison_binds_both_private_receipts_and_topology(self):
        aa = {'valid': True, 'comparison': 'AA', 'aa_gate': {'ab_allowed': True}, 'finished_ns': 1,
              'started_ns': 0, 'binary_sha256': {'parent': {}}, 'global_deadline_ns': 100,
              'private_gate_sha256': 'a' * 64, 'private_audit_sha256': 'b' * 64, 'cpu_topology_sha256': 'c' * 64}
        ab = {**aa, 'comparison': 'AB', 'started_ns': 2}
        self.assertTrue(audit.comparison([aa, ab]))
        for field in ('private_audit_sha256', 'cpu_topology_sha256'):
            other = {**ab, field: 'd' * 64}
            with self.subTest(field=field), self.assertRaisesRegex(ValueError, 'same experiment/gate'):
                audit.comparison([aa, other])


if __name__ == '__main__':
    unittest.main()
