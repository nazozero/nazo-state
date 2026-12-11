"""Untimed real-service old-peer and TimeSeries-off transport compatibility.

This does not change the frozen timing controller. It requires three immutable
ELF/build receipts and starts at most two service processes at one time.
"""
import argparse
from contextlib import ExitStack, closing
import errno
import hashlib
import importlib.util
import io
import json
import os
from pathlib import Path
import select
import socket
import sys
import time
import traceback

sys.dont_write_bytecode = True
HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location('frozen_native_ts_controller', HERE / 'run.py')
shared = importlib.util.module_from_spec(spec)
spec.loader.exec_module(shared)
CLOSED = {errno.ECONNRESET, errno.EPIPE, errno.ENOTCONN}


class CompatibilityProxy(shared.ByteProxy):
    """Capture real accept boundaries, including the rejected connection's reset.

    A coordinator can close with unread queued/EXEC replies after identifying
    an unsupported RPC. Record that TCP close and continue observing the new
    fallback connection; a reset is never accepted as a correct public reply.
    """
    def relay(self, incoming):
        request, response = bytearray(), bytearray()
        error, events = None, []
        accepted = time.monotonic_ns()
        endpoint = incoming.getpeername()
        try:
            with incoming, socket.create_connection(('127.0.0.1', self.destination), timeout=5) as outgoing:
                for sock in (incoming, outgoing):
                    sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
                    sock.settimeout(5)
                readers, writable = {incoming, outgoing}, {incoming, outgoing}
                deadline = time.monotonic() + 10
                while readers:
                    if time.monotonic() >= deadline or self.stop.is_set():
                        raise TimeoutError('compatibility byte observer did not finish')
                    readable, _, _ = select.select(list(readers), [], [], 0.1)
                    for source in readable:
                        side = 'coordinator' if source is incoming else 'peer'
                        destination = outgoing if source is incoming else incoming
                        try:
                            data = source.recv(65536)
                        except OSError as failure:
                            if failure.errno not in CLOSED:
                                raise
                            events.append(dict(side=side, event='read_closed', errno=failure.errno))
                            writable.discard(source)
                            data = b''
                        if not data:
                            readers.remove(source)
                            try:
                                destination.shutdown(socket.SHUT_WR)
                            except OSError as failure:
                                if failure.errno not in CLOSED:
                                    raise
                                events.append(dict(side=side, event='shutdown_closed', errno=failure.errno))
                            continue
                        target = request if source is incoming else response
                        if len(target) + len(data) > 16 * 1024 * 1024:
                            raise ValueError('compatibility capture exceeded fixture byte budget')
                        target.extend(data)
                        if destination in writable:
                            try:
                                destination.sendall(data)
                            except OSError as failure:
                                if failure.errno not in CLOSED:
                                    raise
                                writable.discard(destination)
                                events.append(dict(side=side, event='destination_closed', errno=failure.errno))
        except Exception:
            error = traceback.format_exc()
        finally:
            with self.condition:
                self.records.append(dict(request=bytes(request), response=bytes(response), error=error,
                                         accepted_at_ns=accepted, completed_at_ns=time.monotonic_ns(),
                                         coordinator_endpoint=endpoint, close_events=events))
                self.active -= 1
                self.condition.notify_all()


def frames(wire, raw):
    decoder = wire.Connection.__new__(wire.Connection)
    decoder.reader = io.BytesIO(raw)
    result = []
    while decoder.reader.tell() < len(raw):
        frame = decoder.read()
        assert frame[0] == '*' and frame[1], frame
        result.append([shared.token(word) for word in frame[1]])
    return result


def first_reply(wire, raw):
    decoder = wire.Connection.__new__(wire.Connection)
    decoder.reader = io.BytesIO(raw)
    return decoder.read()


def probe(a, client, proxy, command, directory, label):
    directory.mkdir()
    marker = len(proxy.records)
    started = time.monotonic_ns()
    reply, raw, request_error, transport_error = None, b'', None, None
    try:
        reply, raw = shared.capture(client, command)
    except Exception:
        request_error = traceback.format_exc()
        raw = bytes(client.reader.data)
    try:
        connections = proxy.completed(marker)
    except Exception:
        transport_error = traceback.format_exc()
        connections = proxy.records[marker:]
    connections = sorted(connections, key=lambda row: row['accepted_at_ns'])
    (directory / 'public.request.bin').write_bytes(shared.argv_wire(command))
    (directory / 'public.response.bin').write_bytes(raw)
    decoded, details = [], []
    for index, connection in enumerate(connections):
        request_path = directory / f'connection-{index}.request.bin'
        response_path = directory / f'connection-{index}.response.bin'
        request_path.write_bytes(connection['request'])
        response_path.write_bytes(connection['response'])
        argv = frames(a.wire, connection['request'])
        decoded.append(argv)
        details.append(dict(index=index, accepted_at_ns=connection['accepted_at_ns'],
                            completed_at_ns=connection['completed_at_ns'],
                            coordinator_endpoint=connection['coordinator_endpoint'],
                            close_events=connection['close_events'], error=connection['error'],
                            command_names=[words[0].decode('ascii') for words in argv],
                            command_argv_hex=[[word.hex() for word in words] for words in argv],
                            first_response=first_reply(a.wire, connection['response']),
                            request_file=str(request_path), response_file=str(response_path),
                            request_sha256=shared.digest(request_path), response_sha256=shared.digest(response_path),
                            request_bytes=len(connection['request']), response_bytes=len(connection['response'])))
    row = dict(label=label, command=command, response=reply, not_performance=True,
               elapsed_ns=time.monotonic_ns() - started,
               public_response_sha256=hashlib.sha256(raw).hexdigest(),
               request_error=request_error, transport_error=transport_error, connections=details)
    shared.save_json(directory / 'observation.json', row)
    a.report['observations'].append(row)
    shared.save_json(a.output / 'result.json', a.report)
    if request_error or transport_error:
        raise RuntimeError('real compatibility probe failed; original errors and bytes are retained')
    for argv, detail in zip(decoded, details, strict=True):
        assert argv[0] == [b'SELECT', b'7'], ('each fresh connection must select DB7 first', detail)
        assert detail['first_response'] == ['+', 'OK'], ('SELECT must execute outside a dirty MULTI', detail)
        names = [words[0] for words in argv]
        if b'MULTI' in names:
            assert names.count(b'MULTI') == names.count(b'EXEC') == 1
            assert names.index(b'MULTI') < names.index(b'EXEC')
    return reply, raw, decoded, row


def assert_fallback(decoded, kind):
    assert len(decoded) == 2, ('one rejected native connection and one fresh fallback are required', decoded)
    native, fallback = ([words[0] for words in connection] for connection in decoded)
    assert b'TS._LOCAL' in native and b'EVAL_RO' not in native
    assert [words[1] for words in decoded[0] if words[0] == b'TS._LOCAL'] == [b'2']
    if kind == 'legacy':
        assert b'EVAL_RO' in fallback and b'TS._LOCAL' not in fallback
    else:
        assert kind == 'v1' and b'TS._LOCAL' in fallback and b'EVAL_RO' not in fallback
        assert [words[1] for words in decoded[1] if words[0] == b'TS._LOCAL'] == [b'1']


def legacy_queries():
    names = ['queryindex', 'mget', 'mrange-regular', 'mrange-aggregate', 'mrange-latest',
             'mrange-large-regular', 'mrange-short-raw', 'mrange-large-irregular']
    result = [(name, shared.cases()[name]['command']) for name in names]
    result += [('mrevrange-count', ['TS.MREVRANGE', '-', '+', 'COUNT', 2, 'FILTER', 'kind=regular']),
               ('querylabels-labels', ['TS.QUERYLABELS', 'LABELS', 'FILTER', 'kind=regular']),
               ('querylabels-values', ['TS.QUERYLABELS', 'VALUES', 'rack', 'FILTER', 'kind=regular'])]
    return result


def seed_counter(peer):
    source, destination = 'g:compat:counter-source', 'g:compat:counter-rollup'
    shared.require(peer, 'TS.CREATE', source, 'ENCODING', 'UNCOMPRESSED', 'CHUNK_SIZE', 48, 'RETENTION', 1)
    shared.require(peer, 'TS.CREATE', destination, 'LABELS', 'kind', 'counter')
    shared.require(peer, 'TS.CREATERULE', source, destination, 'AGGREGATION', 'sum', 1000, shared.LARGE_T)
    for position in range(8):
        shared.require(peer, 'TS.ADD', source, shared.LARGE_T + position * 10, position + 1)


def scenario(a, kind, peer_manifest):
    directory = a.output / kind
    directory.mkdir()
    local_dir, peer_dir = directory / 'coordinator', directory / 'peer'
    local_dir.mkdir(); peer_dir.mkdir()
    with ExitStack() as stack:
        local_port, _, _ = stack.enter_context(shared.server(
            Path(a.candidate['binaries']['server']['path']), a.service_cpus, local_dir))
        peer_port, _, _ = stack.enter_context(shared.server(
            Path(peer_manifest['binaries']['server']['path']), a.service_cpus, peer_dir))
        client = stack.enter_context(closing(shared.connect(a.wire, local_port)))
        peer = stack.enter_context(closing(shared.connect(a.wire, peer_port)))
        assert shared.require(client, 'SELECT', 7) == ['+', 'OK']
        if kind in ('legacy', 'v1'):
            # A DB0 decoy makes a missing SELECT observably wrong, independently
            # of the captured transport command list.
            shared.require(peer, 'TS.ADD', 'g:regular:1', 42, 999, 'LABELS', 'kind', 'regular')
        assert shared.require(peer, 'SELECT', 7) == ['+', 'OK']
        assert shared.require(peer, 'SET', 'g:compat:db7', 'selected-seven') == ['+', 'OK']
        assert shared.require(peer, 'GET', 'g:compat:db7') == ['$', b'selected-seven'.hex()]
        if kind in ('legacy', 'v1'):
            shared.seed(peer, [1], 17)
            shared.save_json(directory / 'exact-samples.json', shared.verify_samples(peer, [1], 17))
        with CompatibilityProxy(peer_port) as proxy:
            shared.configure(client, local_port, proxy.port)
            if kind in ('legacy', 'v1'):
                for name, command in legacy_queries():
                    expected, expected_raw = shared.capture(peer, command)
                    assert expected[0] not in ('-', '!'), expected
                    actual, _, decoded, row = probe(a, client, proxy, command, directory / name, name)
                    (directory / name / 'oracle.response.bin').write_bytes(expected_raw)
                    assert_fallback(decoded, kind)
                    assert a.canonical(command, actual) == a.canonical(command, expected), (command, expected, actual)
                    row.update(passed=True, equal_to_standalone_peer=True, fresh_fallback_connection=True,
                               oracle_sha256=hashlib.sha256(expected_raw).hexdigest())
                    shared.save_json(directory / name / 'observation.json', row)
                seed_counter(peer)
                for name, command in [('large-latest-mget', ['TS.MGET', 'LATEST', 'FILTER', 'kind=counter']),
                                      ('large-latest-mrange', ['TS.MRANGE', '-', '+', 'LATEST', 'FILTER', 'kind=counter'])]:
                    expected, expected_raw = shared.capture(peer, command)
                    assert expected[0] == '*', expected
                    actual, _, decoded, row = probe(a, client, proxy, command, directory / name, name)
                    (directory / name / 'oracle.response.bin').write_bytes(expected_raw)
                    assert_fallback(decoded, kind)
                    if kind == 'legacy':
                        assert actual[0] == '-' and 'requires native protocol for exact LATEST compaction state' in actual[1], actual
                    else:
                        assert a.canonical(command, actual) == a.canonical(command, expected), (expected, actual)
                    row.update(passed=True, explicit_unrepresentable_error=kind == 'legacy', standalone_peer_response=expected,
                               oracle_sha256=hashlib.sha256(expected_raw).hexdigest(),
                               fresh_fallback_connection=True, classification='correctness-only counterexample')
                    shared.save_json(directory / name / 'observation.json', row)
            else:
                for name in ('queryindex', 'mget'):
                    command = shared.cases()[name]['command']
                    actual, _, decoded, row = probe(a, client, proxy, command, directory / name, name)
                    assert actual[0] == '-' and actual[1].startswith('NAZOTS_DISABLED '), actual
                    assert len(decoded) == 1, decoded
                    verbs = [words[0] for words in decoded[0]]
                    assert b'TS._LOCAL' in verbs and b'EVAL_RO' not in verbs and b'EVAL' not in verbs
                    row.update(passed=True, terminal_disabled_error=True, legacy_retry=False)
                    shared.save_json(directory / name / 'observation.json', row)
        a.report.setdefault('completed_scenarios', []).append(kind)
        shared.save_json(a.output / 'result.json', a.report)


def load_manifest(path, role, validation_source):
    manifest = json.loads(path.read_text())
    assert manifest['complete']
    binary = manifest['binaries']['server']
    assert shared.digest(binary['path']) == binary['sha256']
    commit = {'baseline': shared.BASE, 'legacy': shared.LEGACY,
              'candidate': shared.CANDIDATE, 'off': shared.CANDIDATE}[role]
    shared.verify_source(manifest, commit, validation_source)
    if role != 'off':
        shared.features(manifest)
    else:
        artifacts = manifest['artifacts']
        if isinstance(artifacts, dict):
            artifacts = artifacts['server']
        server = [set(item['features']) for item in artifacts if item.get('target', {}).get('name')
                  in ('nazo-state-server', 'nazo_state_server')]
        core = [set(item['features']) for item in artifacts if item.get('target', {}).get('name') == 'nazo_state']
        assert server and all(row == {'sentinel', 'vector', 'probabilistic'} for row in server), server
        expected = set('fixed-clock json key-watch persistence probabilistic search vector'.split())
        assert core and all(row == expected for row in core), core
    return manifest


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ('repo', 'baseline-manifest', 'candidate-manifest', 'legacy-manifest', 'off-manifest', 'output'):
        parser.add_argument('--' + name, required=True, type=lambda value: Path(value).resolve())
    for role in ('baseline', 'candidate', 'legacy', 'off'):
        parser.add_argument('--' + role + '-validation-source', type=lambda value: Path(value).resolve())
    parser.add_argument('--service-cpus', required=True)
    parser.add_argument('--client-cpus', required=True)
    a = parser.parse_args()
    a.wire, a.canonical, a.common = shared.inherit(a.repo)
    a.service_cpus = a.common.cpu_set(a.service_cpus)
    a.client_cpus = a.common.cpu_set(a.client_cpus)
    assert not set(a.service_cpus) & set(a.client_cpus)
    a.baseline = load_manifest(a.baseline_manifest, 'baseline', a.baseline_validation_source)
    a.candidate = load_manifest(a.candidate_manifest, 'candidate', a.candidate_validation_source)
    a.legacy = load_manifest(a.legacy_manifest, 'legacy', a.legacy_validation_source)
    a.off = load_manifest(a.off_manifest, 'off', a.off_validation_source)
    for key in ('profile', 'rustc'):
        assert a.baseline[key] == a.candidate[key] == a.legacy[key] == a.off[key], ('different compilation contract', key)
    a.output.mkdir(parents=True, exist_ok=False)
    a.report = dict(schema='pr158.native-ts.packed-real-peer-compatibility.v1', complete=False,
                    not_performance=True, database=7, points=17, observations=[],
                    manifests={'baseline': a.baseline, 'candidate': a.candidate, 'legacy': a.legacy, 'off': a.off},
                    source_policy='original immutable build/ELF/feature receipts here; explicit relocated source validation is in the separate paired controller',
                    source_sha256={name: shared.digest(HERE / name) for name in ('compatibility.py', 'run.py')},
                    cpus={'service': a.service_cpus, 'client': a.client_cpus},
                    server_connection_limit=shared.SERVER_CONNECTION_LIMIT,
                    deadline_scope='No controlled latency is injected here. Common absolute deadline behavior remains a separate product unit oracle, not a claim from this transcript.',
                    storage_scope='Memory services for compatibility; Write/Sync reopen guarantees are separate product tests.')
    shared.save_json(a.output / 'result.json', a.report)
    previous = os.sched_getaffinity(0)
    try:
        os.sched_setaffinity(0, a.client_cpus)
        scenario(a, 'v1', a.baseline)
        scenario(a, 'legacy', a.legacy)
        scenario(a, 'off', a.off)
        assert len(a.report['observations']) == 2 * (len(legacy_queries()) + 2) + 2
        assert all(row.get('passed') for row in a.report['observations'])
        a.report['complete'] = True
    except Exception:
        (a.output / 'failure.txt').write_text(traceback.format_exc())
        raise
    finally:
        os.sched_setaffinity(0, previous)
        shared.save_json(a.output / 'result.json', a.report)


if __name__ == '__main__':
    main()
