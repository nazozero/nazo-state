"""Frozen input and public recovery evidence checks; never executes a product."""
import io
import math
from pathlib import Path
import hashlib
import json

from lua_evalsha_sources import MARKER, WORKLOADS, ERROR_SOURCE, proof


def require(condition, message):
    if not condition:
        raise ValueError(message)


def load_protocol(path):
    protocol = json.loads(Path(path).read_text())
    require(protocol['schema'] == 'pr158.lua-evalsha-identity-study.v1', 'wrong protocol schema')
    require(protocol['parent_commit'] == 'c390072ffdecf14382b3b8bde7f8c5929cbe1e28'
        and protocol['candidate_commit'] == '2afc8ddad56f3693881347242249506f7ea93fef', 'production pair changed')
    require(protocol['workloads'] == WORKLOADS and protocol['paths'] == ['embedded', 'tcp']
        and protocol['modes'] == ['memory'] and protocol['catalog_state'] == 'as-is', 'case declaration changed')
    require(protocol['blocks_per_panel'] == 6 and protocol['seconds_per_cell'] == 1.5
        and protocol['min_samples_per_cell'] == 1000 and protocol['warmup_samples'] == 32
        and protocol['cold_samples'] == 1 and protocol['seed'] == 15804, 'timing/order declaration changed')
    require(protocol['expected_aa_cells'] == 240 and protocol['expected_measured_cells'] == 480, 'cell totals changed')
    require(protocol['aa_bounds_peer_over_parent'] == {'commands_per_second': [0.95, 1.05],
        'cpu_ns_per_op': [0.95, 1.05], 'p99_us': [0.85, 1.15]}, 'inherited AA bounds changed')
    require(protocol['required_actual_features'] == {
        'nazo-state-server': ['default', 'probabilistic', 'sentinel', 'timeseries', 'vector'],
        'nazo-state': ['fixed-clock', 'json', 'key-watch', 'persistence', 'probabilistic', 'search', 'timeseries', 'vector'],
        'omnilua': ['coroutine', 'debug'], 'lua-stdlib': ['coroutine', 'debug']},
        'actual capability declaration differs from the frozen product manifests')
    require(protocol['recovery']['readiness_timeout_seconds'] == 20, 'readiness deadline changed')
    expected = {name: proof(name) for name in WORKLOADS if name.startswith('evalsha_')}
    require(protocol['sources'] == expected, 'semantic source declaration changed')
    recovery = protocol['recovery']
    require(recovery['protocols'] == ['RESP2', 'RESP3'] and recovery['paths'] == ['embedded', 'tcp']
        and recovery['modes'] == ['write', 'sync'] and recovery['roles'] == ['parent', 'candidate']
        and recovery['expected_flows'] == 16 and recovery['expected_driver_invocations'] == 32 and recovery['phases'] == ['before', 'after', 'final']
        and recovery['write_calls'] == 32 and recovery['source_workload'] == 'evalsha_write_128'
        and recovery['error_source'] == ERROR_SOURCE
        and recovery['error_source_sha1'] == hashlib.sha1(ERROR_SOURCE.encode()).hexdigest()
        and recovery['key_hex'] == b'pr158-evalsha-recovery\x00\xff'.hex()
        and recovery['marker_hex'] == MARKER.hex()
        and recovery['expected_before_reopen'] == 33 and recovery['expected_after_reload'] == 34,
        'public recovery declaration changed')
    return protocol


def response(raw):
    stream = io.BytesIO(raw)
    def one(depth=0):
        require(depth <= 32, 'RESP nesting exceeds gate scope')
        line = stream.readline()
        require(line.endswith(b'\r\n'), 'truncated RESP header')
        tag, body = line[:1], line[1:-2]
        if tag == b':':
            return int(body)
        if tag in (b'+', b'-'):
            return ('simple' if tag == b'+' else 'error', body)
        if tag == b'_':
            require(body == b'', 'invalid null RESP3')
            return None
        if tag in (b'$', b'=', b'!'):
            length = int(body)
            if length == -1 and tag == b'$':
                return None
            require(0 <= length <= 16 * 1024 * 1024, 'invalid blob size')
            value = stream.read(length)
            require(len(value) == length and stream.read(2) == b'\r\n', 'truncated RESP blob')
            if tag == b'!':
                return ('error', value)
            if tag == b'=':
                require(len(value) >= 4 and value[3:4] == b':', 'invalid verbatim format')
                return ('verbatim', value[:3], value[4:])
            return value
        if tag in (b'*', b'%'):
            count = int(body)
            if count == -1 and tag == b'*':
                return None
            require(0 <= count <= 10000, 'invalid aggregate count')
            if tag == b'*':
                return [one(depth + 1) for _ in range(count)]
            pairs = [(one(depth + 1), one(depth + 1)) for _ in range(count)]
            require(len({key for key, _ in pairs}) == count, 'duplicate RESP map key')
            return dict(pairs)
        raise ValueError('RESP type outside recovery gate contract: ' + repr(tag))
    value = one()
    require(stream.read() == b'', 'trailing RESP response')
    return value


def phase_contract(name, protocol):
    rec = protocol['recovery']; spec = protocol['sources']['evalsha_write_128']
    key = bytes.fromhex(rec['key_hex']); marker = bytes.fromhex(rec['marker_hex'])
    source = spec['source_utf8'].encode(); digest = spec['source_sha1'].encode()
    failed = rec['error_source'].encode(); failed_digest = rec['error_source_sha1'].encode()
    call = [b'EVALSHA', digest, b'1', key, b'7', marker]
    value = lambda counter: [spec['expected_checksum'], counter, marker]
    if name == 'before':
        rows = [('initialize', [b'SET', key, b'0'], ('simple', b'OK')),
            ('load', [b'SCRIPT', b'LOAD', source], digest),
            ('cache-hit', [b'SCRIPT', b'EXISTS', digest], [1])]
        rows += [(f'ack-{counter:02}', call, value(counter)) for counter in range(1, 33)]
        rows += [('load-error', [b'SCRIPT', b'LOAD', failed], failed_digest),
            ('accepted-prefix-error', [b'EVALSHA', failed_digest, b'1', key], ('error-contains', b'pr158_evalsha_recovery_expected_error')),
            ('readonly-rejection', [b'EVALSHA_RO', digest, b'1', key, b'7', marker], ('any-error',)),
            ('before-close-value', [b'GET', key], b'33')]
        return rows
    if name == 'after':
        return [('reopened-value', [b'GET', key], b'33'),
            ('cache-lost', [b'SCRIPT', b'EXISTS', digest, failed_digest], [0, 0]),
            ('noscript', call, ('error-prefix', b'NOSCRIPT ')),
            ('noscript-unchanged', [b'GET', key], b'33'),
            ('reload', [b'SCRIPT', b'LOAD', source], digest),
            ('continued-ack', call, value(34)), ('continued-value', [b'GET', key], b'34')]
    require(name == 'final', 'wrong public recovery phase')
    return [('second-reopened-value', [b'GET', key], b'34')]


def check_reply(actual, expected):
    if isinstance(expected, tuple) and expected[0] in ('any-error', 'error-contains', 'error-prefix'):
        require(isinstance(actual, tuple) and actual[0] == 'error', 'expected public error response')
        if expected[0] == 'error-contains':
            require(expected[1] in actual[1], 'Lua error boundary text differs')
        if expected[0] == 'error-prefix':
            require(actual[1].startswith(expected[1]), 'NOSCRIPT prefix differs')
    else:
        require(actual == expected, f'public ACK/state differs: {actual!r} != {expected!r}')


def validate_recovery(report, protocol, *, role, path, mode, resp, phase=None):
    require(report.get('schema') == 'pr158.lua-evalsha-recovery.v1' and report.get('status') == 'ok', 'recovery incomplete/failed')
    require(report.get('label') == role and report.get('path') == path and report.get('mode') == mode
        and report.get('protocol') == resp, 'recovery identity differs')
    expected_phases = protocol['recovery']['phases'] if path == 'embedded' else [phase]
    phases = report.get('phases', [])
    require([item.get('name') for item in phases] == expected_phases, 'missing/duplicated/reordered recovery phase')
    observed_commands = 0
    for observed in phases:
        require(observed.get('passed') is True, 'recovery phase failed')
        expected_rows = phase_contract(observed['name'], protocol)
        rows = observed.get('rows', [])
        require(len(rows) == len(expected_rows), 'missing/extra public recovery command')
        for row, (name, args, expected) in zip(rows, expected_rows):
            require(row.get('name') == name and row.get('arguments_hex') == [value.hex() for value in args], 'public command identity/bytes differ')
            require(isinstance(row.get('reply_hex'), str), 'missing raw public response')
            check_reply(response(bytes.fromhex(row['reply_hex'])), expected)
        observed_commands += len(rows)
    if path == 'embedded':
        require(report.get('normal_reopens_verified') == 2, 'embedded two normal reopen boundaries missing')
    else:
        require(report.get('tcp_pid_verified_by_info') is True and type(report.get('target_pid')) is int and report['target_pid'] > 0,
            'TCP owned PID identity missing')
        transport = report.get('transport', [])
        require([row.get('name') for row in transport] == (['hello3'] if resp == 'RESP3' else []) + ['server-identity'], 'protocol/identity command inventory differs')
        if resp == 'RESP3':
            require(transport[0]['arguments_hex'] == [b'HELLO'.hex(), b'3'.hex()], 'wrong RESP3 handshake')
            hello = response(bytes.fromhex(transport[0]['reply_hex']))
            require(isinstance(hello, dict) and hello.get(b'proto') == 3, 'HELLO protocol differs')
        require(transport[-1]['arguments_hex'] == [b'INFO'.hex(), b'SERVER'.hex()], 'wrong INFO identity request')
        info = response(bytes.fromhex(transport[-1]['reply_hex']))
        if isinstance(info, tuple) and info[0] == 'verbatim':
            require(info[1] == b'txt', 'unexpected INFO verbatim format'); info = info[2]
        require(isinstance(info, bytes), 'INFO identity reply type differs')
        pids = [line[len(b'process_id:'):] for line in info.splitlines() if line.startswith(b'process_id:')]
        require(pids == [str(report['target_pid']).encode()], 'raw INFO PID differs')
    return {'valid': True, 'role': role, 'path': path, 'mode': mode, 'protocol': resp,
        'phase': phase, 'commands_verified': observed_commands,
        'acknowledged_counter_increments': 34 if path == 'embedded' else {'before': 33, 'after': 1, 'final': 0}[phase]}


def validate_journal(path, report):
    """A passing gate requires a complete journal matching all final raw rows.

    Failed/truncated journals stay on disk for audit. They never substitute for
    a successful final driver summary and complete public semantic checks.
    """
    path = Path(path)
    raw = path.read_bytes()
    require(report.get('status') == 'ok' and report.get('journal_path') == str(path), 'journal/driver identity mismatch')
    require(raw.endswith(b'\n'), 'journal has a partial final record')
    records = [json.loads(line) for line in raw.splitlines()]
    require(len(records) == report.get('journal_events') and records, 'journal event inventory differs')
    expected = [{'type': 'start', **{key: report[key] for key in ('path', 'mode', 'protocol', 'label')}}]
    def command(row):
        expected.append({'type': 'request', 'name': row['name'], 'arguments_hex': row['arguments_hex']})
        expected.append({'type': 'response', 'name': row['name'], 'reply_hex': row['reply_hex']})
    require(report['path'] == 'tcp' or not report.get('transport'), 'embedded journal contains TCP setup')
    for row in report.get('transport', []):
        command(row)
    for phase in report['phases']:
        expected.append({'type': 'phase-start', 'name': phase['name']})
        for row in phase['rows']:
            command(row)
        expected.append({'type': 'phase-result', 'name': phase['name'], 'passed': True})
    expected.append({'type': 'complete'})
    pending = None; index = 0; requests = 0; chunks = bytearray()
    for sequence, record in enumerate(records):
        require(record.get('sequence') == sequence, 'missing/reordered journal sequence')
        event = record['event']; kind = event.get('type')
        if kind == 'tcp-chunk':
            require(pending is not None and report['path'] == 'tcp', 'TCP chunk outside active TCP request')
            chunk = bytes.fromhex(event['chunk_hex'])
            require(chunk, 'empty incoming TCP chunk')
            chunks.extend(chunk)
            require(event.get('received_bytes') == len(chunks), 'partial byte count differs')
            continue
        require(index < len(expected) and event == expected[index],
            'journal event differs from ordered transport/phase/request contract')
        index += 1
        if kind == 'request':
            require(pending is None, 'overlapping request journal')
            pending = event; chunks.clear()
        elif kind == 'response':
            require(pending is not None and event['name'] == pending['name'], 'response outside active request')
            if report['path'] == 'tcp':
                require(bytes(chunks) == bytes.fromhex(event['reply_hex']), 'journal TCP chunks differ from complete response')
            pending = None; requests += 1
    require(index == len(expected) and pending is None, 'journal phase/request/completion inventory differs')
    return {'valid': True, 'path': str(path), 'bytes': len(raw), 'sha256': hashlib.sha256(raw).hexdigest(),
        'events': len(records), 'requests_verified': requests, 'complete': True}
