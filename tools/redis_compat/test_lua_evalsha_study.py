"""Source/protocol and controller controls; never execute a product or benchmark."""
import copy
import hashlib
import io
import json
import socket
import subprocess
import sys
from types import SimpleNamespace
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

from lua_evalsha_gate import load_protocol, phase_contract, response, validate_recovery, validate_journal
from lua_evalsha_sources import MARKER, STEPS, checksum, proof, source
from lua_evalsha_analyze import validate_sources
from lua_evalsha_ci import exact_oracle_output, read_ready_line, recovery_server, run_recovery, run_study, verify_build, runtime_libraries, verify_oracle_runtime
from lua_remote_ci import warm_catalog_aa_decision

PROTOCOL = load_protocol(Path(__file__).with_name('evalsha_protocol.json'))


def encode(value):
    if type(value) is int:
        return f':{value}\r\n'.encode()
    if isinstance(value, bytes):
        return f'${len(value)}\r\n'.encode() + value + b'\r\n'
    if isinstance(value, list):
        return f'*{len(value)}\r\n'.encode() + b''.join(map(encode, value))
    if isinstance(value, dict):
        return f'%{len(value)}\r\n'.encode() + b''.join(encode(key) + encode(item) for key, item in value.items())
    if isinstance(value, tuple) and value[0] in ('simple', 'error'):
        return (b'+' if value[0] == 'simple' else b'-') + value[1] + b'\r\n'
    raise AssertionError('fixture kind outside protocol')


def fixture(path='embedded', resp='RESP2', phase=None):
    report = {'schema': 'pr158.lua-evalsha-recovery.v1', 'status': 'ok', 'label': 'parent',
        'path': path, 'mode': 'sync', 'protocol': resp, 'normal_reopens_verified': 2, 'phases': [], 'transport': []}
    for name in PROTOCOL['recovery']['phases'] if path == 'embedded' else [phase]:
        rows = []
        for label, args, expected in phase_contract(name, PROTOCOL):
            if isinstance(expected, tuple):
                if expected[0] == 'error-contains':
                    expected = ('error', b'ERR user_script:1: ' + expected[1])
                elif expected[0] == 'error-prefix':
                    expected = ('error', expected[1] + b'No matching script')
                elif expected[0] == 'any-error':
                    expected = ('error', b'ERR Write commands are not allowed from read-only scripts.')
            rows.append({'name': label, 'arguments_hex': [value.hex() for value in args], 'reply_hex': encode(expected).hex()})
        report['phases'].append({'name': name, 'passed': True, 'rows': rows})
    if path == 'tcp':
        report.update(target_pid=123, tcp_pid_verified_by_info=True)
        if resp == 'RESP3':
            report['transport'].append({'name': 'hello3', 'arguments_hex': [b'HELLO'.hex(), b'3'.hex()],
                'reply_hex': encode({b'proto': 3}).hex()})
        report['transport'].append({'name': 'server-identity', 'arguments_hex': [b'INFO'.hex(), b'SERVER'.hex()],
            'reply_hex': encode(b'process_id:123\r\n').hex()})
    return report


def journal_fixture(path, report):
    events = [{'type': 'start', **{key: report[key] for key in ('path', 'mode', 'protocol', 'label')}}]
    def command(row):
        events.append({'type': 'request', 'name': row['name'], 'arguments_hex': row['arguments_hex']})
        if report['path'] == 'tcp':
            reply = bytes.fromhex(row['reply_hex']); split = max(1, len(reply) // 2)
            events.append({'type': 'tcp-chunk', 'chunk_hex': reply[:split].hex(), 'received_bytes': split})
            if split < len(reply):
                events.append({'type': 'tcp-chunk', 'chunk_hex': reply[split:].hex(), 'received_bytes': len(reply)})
        events.append({'type': 'response', 'name': row['name'], 'reply_hex': row['reply_hex']})
    for row in report.get('transport', []): command(row)
    for phase in report['phases']:
        events.append({'type': 'phase-start', 'name': phase['name']})
        for row in phase['rows']: command(row)
        events.append({'type': 'phase-result', 'name': phase['name'], 'passed': True})
    events.append({'type': 'complete'})
    records = [{'sequence': index, 'event': event} for index, event in enumerate(events)]
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(''.join(json.dumps(row) + '\n' for row in records))
    report.update(journal_path=str(path), journal_events=len(records))
    return records


def hot_summary(passed=True):
    cases = []
    for path in PROTOCOL['paths']:
        for workload in PROTOCOL['workloads']:
            metrics = {metric: {'lower': bounds[0], 'upper': bounds[1], 'median_peer_over_parent': 1.0, 'passed': True}
                for metric, bounds in PROTOCOL['aa_bounds_peer_over_parent'].items()}
            cases.append({'path': path, 'mode': 'memory', 'workload': workload, 'catalog_state': 'as-is',
                'valid': True, 'aa_attribution_gate': {'passed': True, 'panel_valid': True, 'metrics': metrics}})
    if not passed:
        cases[-1]['aa_attribution_gate']['passed'] = False
        cases[-1]['aa_attribution_gate']['metrics']['p99_us'].update(median_peer_over_parent=1.150001, passed=False)
    return {'valid': True, 'panels': [{'valid': True, 'comparison': 'A/A', 'catalog_state': 'as-is',
        'planned_cells': 240, 'observed_cells': 240, 'cases': cases}]}


class EvalshaStudyControls(unittest.TestCase):
    def test_source_bytes_hashes_and_independent_closed_form_checksum(self):
        for steps in STEPS:
            # Each written step contributes its own nonzero polynomial weight.
            closed = (7 * pow(33, steps, 1000003) + sum(step * pow(33, steps - step, 1000003) for step in range(1, steps + 1))) % 1000003
            self.assertEqual(checksum(steps), closed)
            for kind in ('read', 'ro'):
                name = f'evalsha_{kind}_{steps}'; item = proof(name); text = source(name)
                self.assertEqual(item, PROTOCOL['sources'][name])
                self.assertEqual(text.count('x=(x*33+'), steps)
                self.assertNotIn('--', text)
                self.assertEqual(item['source_sha1'], hashlib.sha1(text.encode()).hexdigest())
                for step in range(1, steps + 1):
                    self.assertNotEqual(pow(33, steps - step, 1000003), 0)
        self.assertEqual(len(MARKER), 32)
        self.assertIn(0, MARKER); self.assertIn(255, MARKER)

    def test_frozen_protocol_rejects_source_count_duration_and_gate_changes(self):
        for mutate in (
            lambda p: p['sources']['evalsha_read_8'].update(source_utf8='return 17'),
            lambda p: p.update(expected_aa_cells=216),
            lambda p: p.update(seconds_per_cell=1.0),
            lambda p: p['aa_bounds_peer_over_parent'].update(p99_us=[0.8, 1.2]),
            lambda p: p['recovery'].update(protocols=['RESP2']),
        ):
            with tempfile.TemporaryDirectory() as raw:
                changed = copy.deepcopy(PROTOCOL); mutate(changed)
                path = Path(raw) / 'protocol.json'; path.write_text(json.dumps(changed))
                with self.assertRaises(ValueError): load_protocol(path)

    def test_public_recovery_all_paths_protocols_and_three_phases(self):
        for resp in ['RESP2', 'RESP3']:
            result = validate_recovery(fixture(resp=resp), PROTOCOL, role='parent', path='embedded', mode='sync', resp=resp)
            self.assertEqual(result['commands_verified'], 47)
            self.assertEqual(result['acknowledged_counter_increments'], 34)
            for phase in ['before', 'after', 'final']:
                result = validate_recovery(fixture('tcp', resp, phase), PROTOCOL,
                    role='parent', path='tcp', mode='sync', resp=resp, phase=phase)
                self.assertTrue(result['valid'])

    def test_recovery_rejects_wrong_ack_binary_marker_native_reopen_or_protocol(self):
        variants = []
        value = fixture(); value['phases'][0]['rows'][3]['reply_hex'] = encode([391243, 2, MARKER]).hex(); variants.append(value)
        value = fixture(); value['phases'][0]['rows'][3]['reply_hex'] = encode([391243, 1, b'wrong']).hex(); variants.append(value)
        value = fixture(); value['phases'][1]['rows'][0]['reply_hex'] = encode(b'32').hex(); variants.append(value)
        value = fixture(); value['phases'][2]['rows'][0]['reply_hex'] = encode(b'33').hex(); variants.append(value)
        value = fixture(); value['normal_reopens_verified'] = 1; variants.append(value)
        value = fixture(); value['protocol'] = 'RESP3'; variants.append(value)
        for value in variants:
            with self.assertRaises(ValueError): validate_recovery(value, PROTOCOL, role='parent', path='embedded', mode='sync', resp='RESP2')

    def test_recovery_rejects_missing_duplicate_order_and_input_mutation(self):
        for mutation in (
            lambda p: p['phases'].pop(),
            lambda p: p['phases'][0]['rows'].pop(4),
            lambda p: p['phases'][0]['rows'].reverse(),
            lambda p: p['phases'][0]['rows'][3]['arguments_hex'].__setitem__(3, b'wrong-key'.hex()),
            lambda p: p['phases'][1]['rows'][2].update(reply_hex=encode(('error', b'ERR unexpected')).hex()),
            lambda p: p['phases'][0]['rows'][3].update(reply_hex=None),
        ):
            value = fixture(); mutation(value)
            with self.assertRaises(ValueError): validate_recovery(value, PROTOCOL, role='parent', path='embedded', mode='sync', resp='RESP2')

    def test_complete_journal_matches_embedded_and_tcp_raw_rows(self):
        with tempfile.TemporaryDirectory() as raw:
            for path, resp, phase in [('embedded', 'RESP2', None), ('embedded', 'RESP3', None),
                                      ('tcp', 'RESP2', 'before'), ('tcp', 'RESP3', 'after')]:
                report = fixture(path, resp, phase)
                journal = Path(raw) / (path + resp + '.jsonl')
                records = journal_fixture(journal, report)
                checked = validate_journal(journal, report)
                self.assertTrue(checked['complete']); self.assertEqual(checked['events'], len(records))

    def test_missing_partial_mismatched_or_reordered_journal_never_passes(self):
        with tempfile.TemporaryDirectory() as raw:
            journal = Path(raw) / 'partial.jsonl'; report = fixture('tcp', 'RESP3', 'after')
            original = journal_fixture(journal, report)
            changes = [lambda rows: rows.pop(), lambda rows: rows[1].update(sequence=0),
                lambda rows: next(row['event'] for row in rows if row['event']['type'] == 'tcp-chunk').update(chunk_hex='ffff'),
                lambda rows: next(row['event'] for row in rows if row['event']['type'] == 'response').update(reply_hex='00'),
                lambda rows: next(row['event'] for row in rows if row['event']['type'] == 'phase-result').update(passed=False)]
            for change in changes:
                rows = copy.deepcopy(original); change(rows)
                journal.write_text(''.join(json.dumps(row) + '\n' for row in rows))
                with self.assertRaises(ValueError): validate_journal(journal, report)
            journal.write_bytes(b'{"sequence":0,"event":')
            with self.assertRaises(ValueError): validate_journal(journal, report)
            self.assertEqual(journal.read_bytes(), b'{"sequence":0,"event":')

    def test_journal_phase_boundaries_must_enclose_exact_owned_requests(self):
        with tempfile.TemporaryDirectory() as raw:
            for path, resp, phase in [('embedded', 'RESP2', None), ('tcp', 'RESP3', 'after')]:
                report = fixture(path, resp, phase); journal = Path(raw) / (path + '.jsonl')
                records = journal_fixture(journal, report)
                events = [row['event'] for row in records]
                boundaries = [event for event in events if event['type'] in ('phase-start', 'phase-result')]
                # This exact independently reproduced counterexample passed v2:
                # phase receipts were ordered, but all commands were outside them.
                variants = [[events[0], *boundaries,
                    *(event for event in events[1:] if event['type'] not in ('phase-start', 'phase-result'))]]
                first_start = next(index for index, event in enumerate(events) if event['type'] == 'phase-start')
                first_end = next(index for index, event in enumerate(events) if event['type'] == 'phase-result')
                early_result = copy.deepcopy(events)
                early_result.insert(first_start + 1, early_result.pop(first_end))
                variants.append(early_result)
                late_start = copy.deepcopy(events)
                phase_start = late_start.pop(first_start)
                first_reply = next(index for index in range(first_start, len(late_start)) if late_start[index]['type'] == 'response')
                late_start.insert(first_reply + 1, phase_start)
                variants.append(late_start)
                if path == 'tcp':
                    transport_inside_phase = copy.deepcopy(events)
                    transport_inside_phase.insert(1, transport_inside_phase.pop(first_start))
                    variants.append(transport_inside_phase)
                for changed in variants:
                    journal.write_text(''.join(json.dumps({'sequence': index, 'event': event}) + '\n'
                        for index, event in enumerate(changed)))
                    with self.assertRaisesRegex(ValueError, 'ordered transport/phase/request contract'):
                        validate_journal(journal, report)

    def test_real_pipe_partial_readiness_stops_at_deadline_and_keeps_bytes(self):
        with tempfile.TemporaryDirectory() as raw:
            folder = Path(raw); receipt = {}
            child = subprocess.Popen([sys.executable, '-c',
                "import sys,time;sys.stdout.write('partial-ready');sys.stdout.flush();time.sleep(5)"], stdout=subprocess.PIPE)
            try:
                with self.assertRaisesRegex(ValueError, 'readiness deadline'):
                    read_ready_line(child.stdout, folder, receipt, timeout_seconds=0.2)
                self.assertEqual((folder / 'server.stdout').read_bytes(), b'partial-ready')
                self.assertEqual(receipt['readiness_received_bytes'], len(b'partial-ready'))
            finally:
                child.terminate(); child.wait(timeout=5); child.stdout.close()

    def test_real_pipe_readiness_retains_bytes_after_first_line(self):
        with tempfile.TemporaryDirectory() as raw:
            folder = Path(raw); receipt = {}
            child = subprocess.Popen([sys.executable, '-c', "import sys;sys.stdout.write('ready 127.0.0.1:12345\\nextra\\n');sys.stdout.flush()"], stdout=subprocess.PIPE)
            try:
                line = read_ready_line(child.stdout, folder, receipt, timeout_seconds=2)
                self.assertEqual(line, b'ready 127.0.0.1:12345\n')
                self.assertEqual((folder / 'server.stdout').read_bytes(), b'ready 127.0.0.1:12345\nextra\n')
            finally:
                child.wait(timeout=5); child.stdout.close()

    def test_resp3_hello_and_owned_pid_are_actual_raw_requirements(self):
        for mutation in (
            lambda p: p['transport'][0].update(reply_hex=encode({b'proto': 2}).hex()),
            lambda p: p['transport'].__delitem__(0),
            lambda p: p.update(target_pid=124),
            lambda p: p.update(tcp_pid_verified_by_info=False),
        ):
            value = fixture('tcp', 'RESP3', 'after'); mutation(value)
            with self.assertRaises(ValueError): validate_recovery(value, PROTOCOL, role='parent', path='tcp', mode='sync', resp='RESP3', phase='after')

    def test_resp_parser_rejects_trailing_truncated_and_duplicate_map(self):
        for raw in [b':1\r\n:2\r\n', b'$4\r\nabc\r\n', b'%2\r\n+key\r\n:1\r\n+key\r\n:2\r\n']:
            with self.assertRaises(ValueError): response(raw)
        self.assertEqual(response(b'=9\r\ntxt:hello\r\n'), ('verbatim', b'txt', b'hello'))

    def test_new_source_analyzer_checks_full_panel_raw_source_and_terminal_contract(self):
        with tempfile.TemporaryDirectory() as raw:
            panel = Path(raw)
            metadata = {'aa': True, 'arguments': {'paths': 'embedded,tcp', 'modes': 'memory',
                'workloads': ','.join(PROTOCOL['workloads']), 'catalog_state': 'as-is',
                'blocks': 6, 'seconds': 1.5, 'min_samples': 1000, 'warmup_samples': 32, 'seed': 15804}, 'roles': {}}
            for role in ('parent', 'peer'):
                metadata[role + '_identity'] = {'commit': PROTOCOL['parent_commit'],
                    'executables': {kind: {'sha256': kind + '-fixture'} for kind in ('driver', 'server')}}
                metadata['roles'][role] = {kind + '_sha256': kind + '-fixture' for kind in ('driver', 'server')}
            (panel / 'metadata.json').write_text(json.dumps(metadata))
            rows = []
            for path in PROTOCOL['paths']:
                for name in PROTOCOL['workloads']:
                    for unused in range(12):
                        result = {'seconds': 1.5, 'samples': 1000}
                        if name in PROTOCOL['sources']:
                            value = '1033' if name == 'evalsha_write_128' else '0'
                            result.update(evalsha_identity=copy.deepcopy(PROTOCOL['sources'][name]),
                                final_value=value, final_value_bytes=len(value), final_value_sha1=hashlib.sha1(value.encode()).hexdigest(),
                                internal_incr_per_command=int(name == 'evalsha_write_128'))
                        rows.append({'path': path, 'workload': name, 'result': result})
            target = panel / 'runs.jsonl'
            target.write_text(''.join(json.dumps(row) + '\n' for row in rows))
            self.assertEqual(validate_sources(panel, PROTOCOL)['source_cells'], 168)
            for mutation in (
                lambda value: value[0]['result']['evalsha_identity'].update(source_sha1='wrong'),
                lambda value: value[0]['result'].update(final_value='wrong'),
                lambda value: value[0]['result'].update(seconds=1.49),
                lambda value: value.pop(),
            ):
                changed = copy.deepcopy(rows); mutation(changed)
                target.write_text(''.join(json.dumps(row) + '\n' for row in changed))
                with self.assertRaises(ValueError): validate_sources(panel, PROTOCOL)

    def test_exact_optimized_oracle_requires_name_count_and_filtered_inventory(self):
        name = PROTOCOL['correctness_gate']['tests'][0]
        good = f'running 1 test\ntest {name} ... ok\n\ntest result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 5 filtered out; finished in 0.1s\n'
        exact_oracle_output(good, name, 6)
        for text in [good + good, good.replace(name, 'wrong_test'), good.replace('5 filtered', '0 filtered'),
                     good.replace('1 passed; 0 failed', '0 passed; 1 failed'), good.replace(' ... ok', ' ... ignored')]:
            with self.assertRaises(ValueError): exact_oracle_output(text, name, 6)

    def test_actual_full_features_and_runtime_profile_must_match_frozen_sets(self):
        rows = [{'target': {'name': name.replace('-', '_'), 'kind': ['lib']}, 'features': features,
            'profile': {'test': False, 'opt_level': '3'}} for name, features in PROTOCOL['required_actual_features'].items()]
        self.assertEqual(len(verify_build(rows, PROTOCOL)), 4)
        for mutation in [lambda r: r[0]['features'].pop(), lambda r: r[1]['profile'].update(opt_level='0'), lambda r: r.append(r[0])]:
            changed = copy.deepcopy(rows); mutation(changed)
            with self.assertRaises(ValueError): verify_build(changed, PROTOCOL)

    def test_oracle_runtime_requires_measured_rlib_paths_sizes_and_hashes(self):
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw); rows = []
            digest = lambda path: hashlib.sha256(Path(path).read_bytes()).hexdigest()
            for name, features in PROTOCOL['required_actual_features'].items():
                filename = root / ('lib' + name.replace('-', '_') + '.rlib')
                filename.write_bytes(('fixture-' + name).encode())
                rows.append({'target': {'name': name.replace('-', '_'), 'kind': ['lib']}, 'features': features,
                    'profile': {'test': False, 'opt_level': '3'}, 'filenames': [str(filename)]})
            product_runtime = verify_build(rows, PROTOCOL)
            product_libraries = runtime_libraries(rows, PROTOCOL, digest)
            receipt = root / 'comparison.json'
            actual = verify_oracle_runtime(rows, PROTOCOL, digest, product_runtime, product_libraries, receipt)
            self.assertEqual(actual, (product_runtime, product_libraries))
            self.assertTrue(json.loads(receipt.read_text())['rlib_paths_bytes_hashes_match'])
            for index, row in enumerate(rows):
                filename = Path(row['filenames'][0]); original = filename.read_bytes()
                for changed_bytes in (b'X' * len(original), original + b'changed-size'):
                    filename.write_bytes(changed_bytes)
                    with self.assertRaisesRegex(ValueError, 'rlib paths/bytes/hashes differ'):
                        verify_oracle_runtime(rows, PROTOCOL, digest, product_runtime, product_libraries, receipt)
                    self.assertFalse(json.loads(receipt.read_text())['rlib_paths_bytes_hashes_match'])
                filename.write_bytes(original)
                # Identical content from a different artifact path is not the
                # measured Cargo input, despite matching features and profile.
                copied = root / (str(index) + '-other.rlib'); copied.write_bytes(original)
                changed_rows = copy.deepcopy(rows); changed_rows[index]['filenames'] = [str(copied)]
                with self.assertRaisesRegex(ValueError, 'rlib paths/bytes/hashes differ'):
                    verify_oracle_runtime(changed_rows, PROTOCOL, digest, product_runtime, product_libraries, receipt)
                ambiguous = copy.deepcopy(rows); ambiguous[index]['filenames'].append(str(copied))
                with self.assertRaisesRegex(ValueError, 'missing/ambiguous'):
                    runtime_libraries(ambiguous, PROTOCOL, digest)

    def test_original_twenty_case_aa_gate_and_all_observations_remain(self):
        good = warm_catalog_aa_decision(hot_summary(), PROTOCOL)
        self.assertTrue(good['ab_allowed']); self.assertEqual(good['aa_cells'], 240); self.assertEqual(good['aa_cases'], 20)
        self.assertFalse(warm_catalog_aa_decision(hot_summary(False), PROTOCOL)['ab_allowed'])
        invalid = hot_summary(); invalid['panels'][0]['valid'] = False
        with self.assertRaises(ValueError): warm_catalog_aa_decision(invalid, PROTOCOL)

    def simulate_controller(self, aa_pass=True, fail_at=None):
        calls = []
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw); out = root / 'out'; out.mkdir()
            manifest = {'builds': {role: {'executables': {kind: {'path': str(root / role / kind)}
                for kind in ['driver', 'server', 'recovery']}} for role in ['parent', 'candidate']}}
            def recovery(**kwargs):
                calls.append('recovery')
                if fail_at == 'recovery': raise RuntimeError('injected recovery failure')
            def run(name, command, cwd, **kwargs):
                calls.append(name)
                if name == fail_at: raise RuntimeError('injected stage failure')
                if name.endswith('-analysis'):
                    target = Path(command[command.index('--output') + 1]); target.mkdir()
                    (target / 'summary.json').write_text(json.dumps(hot_summary(aa_pass)))
            with patch('lua_evalsha_ci.run_recovery', recovery):
                try:
                    result = run_study(protocol=PROTOCOL, manifest=manifest, out=out, work=root / 'work', common=root / 'common',
                        lock_path=root / 'lock', lock_fd=77, server_cpus='0', driver_cpus='1', run=run,
                        save=lambda: None, check_binaries=lambda: None, aa_gate=warm_catalog_aa_decision)
                except RuntimeError:
                    result = None
            return calls, result, manifest

    def test_a_complete_failed_aa_stops_all_ab_without_retry(self):
        calls, result, manifest = self.simulate_controller(aa_pass=False)
        self.assertEqual(calls, ['recovery', 'evalsha-aa-panel', 'evalsha-aa-analysis'])
        self.assertEqual(result['status'], 'inconclusive'); self.assertFalse(manifest['evalsha_ab_started'])

    def test_correctness_execution_or_analysis_error_stops_later_actions(self):
        for stage in ['recovery', 'evalsha-aa-panel', 'evalsha-aa-analysis', 'evalsha-ab-panel']:
            calls, result, _ = self.simulate_controller(fail_at=stage)
            self.assertIsNone(result); self.assertEqual(calls[-1], stage); self.assertEqual(calls.count(stage), 1)

    def test_success_requires_recovery_then_aa_then_ab_and_combined_analysis(self):
        calls, result, manifest = self.simulate_controller()
        self.assertEqual(calls, ['recovery', 'evalsha-aa-panel', 'evalsha-aa-analysis', 'evalsha-ab-panel', 'evalsha-ab-analysis', 'evalsha-analysis'])
        self.assertEqual(result['status'], 'complete'); self.assertTrue(manifest['evalsha_ab_started'])

    def shutdown_fixture(self, exit_code=0, partial_timeout=False):
        sent = []
        class Connection:
            def __enter__(self): return self
            def __exit__(self, *args): pass
            def sendall(self, value): sent.append(value)
            partial = False
            def recv(self, amount):
                if partial_timeout:
                    if not self.partial:
                        self.partial = True
                        return b'-ERR shutdown failure\r\n'
                    raise socket.timeout('fixture partial shutdown timeout')
                return b''
        class Readiness:
            def __enter__(self): return self
            def __exit__(self, *args): pass
            def register(self, *args): pass
            def select(self, *args): return [True]
        class Process:
            pid = 123
            stdout = io.BytesIO(b'listening 127.0.0.1:12345\n')
            def poll(self): return None
            def wait(self, **kwargs): return exit_code
            def terminate(self): sent.append('terminate')
            def kill(self): sent.append('kill')
        with tempfile.TemporaryDirectory() as raw:
            folder = Path(raw) / 'server'
            def ready(stream, folder, receipt, timeout_seconds=20):
                first = stream.readline(); (folder / 'server.stdout').write_bytes(first); return first
            with patch('lua_evalsha_ci.subprocess.Popen', return_value=Process()), patch('lua_evalsha_ci.read_ready_line', ready), patch('lua_evalsha_ci.socket.create_connection', return_value=Connection()):
                if exit_code == 0 and not partial_timeout:
                    with recovery_server('fixture-only', Path(raw) / 'data', folder, 'sync', '0'):
                        pass
                else:
                    with self.assertRaises(ValueError), recovery_server('fixture-only', Path(raw) / 'data', folder, 'sync', '0'):
                        pass
            return sent, json.loads((folder / 'server.json').read_text())

    def test_normal_tcp_close_uses_public_shutdown_eof_and_exit_zero(self):
        sent, receipt = self.shutdown_fixture()
        self.assertEqual(sent, [b'*2\r\n$8\r\nSHUTDOWN\r\n$3\r\nNOW\r\n'])
        self.assertTrue(receipt['normal_shutdown']); self.assertEqual(receipt['exit_code'], 0)
        self.assertTrue(receipt['shutdown_eof']); self.assertEqual(receipt['shutdown_reply_hex'], '')

    def test_partial_shutdown_timeout_keeps_exact_received_bytes_and_fails(self):
        sent, receipt = self.shutdown_fixture(partial_timeout=True)
        self.assertFalse(receipt['normal_shutdown'])
        self.assertEqual(receipt['shutdown_reply_hex'], b'-ERR shutdown failure\r\n'.hex())
        self.assertIn('shutdown_error', receipt)
        self.assertIn('terminate', sent)

    def test_all_recovery_flows_require_all_protocols_phases_and_journals(self):
        from contextlib import contextmanager
        calls = []; shutdowns = []
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw); out = root / 'out'; out.mkdir()
            manifest = {'builds': {role: {'executables': {kind: {'path': str(root / role / kind)}
                for kind in ['driver', 'server', 'recovery']}} for role in ['parent', 'candidate']}}
            @contextmanager
            def server(binary, data, folder, mode, cpus):
                folder.mkdir(parents=True)
                yield SimpleNamespace(pid=123), 12345
                shutdowns.append(str(folder))
            def run(name, command, cwd, **kwargs):
                calls.append(name)
                argument = lambda flag: command[command.index(flag) + 1]
                path, resp = argument('--path'), argument('--protocol')
                phase = argument('--phase') if path == 'tcp' else None
                report = fixture(path, resp, phase)
                report.update(label=argument('--label'), mode=argument('--mode'))
                journal_fixture(Path(argument('--journal')), report)
                stdout = out / (name + '.stdout'); stdout.parent.mkdir(parents=True, exist_ok=True)
                stdout.write_text(json.dumps(report)); return stdout
            with patch('lua_evalsha_ci.recovery_server', server):
                run_recovery(protocol=PROTOCOL, manifest=manifest, out=out, work=root / 'work', common=root / 'common',
                    server_cpus='0', driver_cpus='1', run=run, save=lambda: None, check_binaries=lambda: None)
            self.assertEqual(len(calls), 32); self.assertEqual(len(shutdowns), 24)
            self.assertEqual(len(manifest['evalsha_recovery']['flows']), 16)
            self.assertEqual(manifest['evalsha_recovery']['status'], 'complete')
            self.assertTrue(all(phase['journal']['valid'] for flow in manifest['evalsha_recovery']['flows'] for phase in flow['phases']))

    def test_signal_exit_is_never_counted_as_normal_reopen(self):
        sent, receipt = self.shutdown_fixture(-15)
        self.assertFalse(receipt['normal_shutdown']); self.assertEqual(receipt['exit_code'], -15)


if __name__ == '__main__':
    unittest.main()
