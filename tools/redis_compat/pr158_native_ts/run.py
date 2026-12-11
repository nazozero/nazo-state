"""Finite, paired full-service Native TS fanout experiment; no build is implicit."""
import argparse
from contextlib import ExitStack, closing, contextmanager
import hashlib
import importlib.util
import io
import json
import math
import os
from pathlib import Path
import random
import select
import selectors
import socket
import statistics
import struct
import subprocess
import sys
import threading
import time
import traceback

HERE = Path(__file__).resolve().parent
sys.dont_write_bytecode = True
BASE = '6d3a294a5842630c5371b8abed2e6cbaa12bdd24'
CANDIDATE = '8c6b5d27d3cb7fa3b68932164bafcab8c4f77fe6'
LEGACY = 'fd4f648f7c6a4225071186e6448045717e7799e8'
NORMAL_T = 1_700_000_000_000
LARGE_T = 1_700_000_000_000_000_001
SOURCE_MANIFEST = 'docs/convergence/source-manifest.json'
SERVER_CONNECTION_LIMIT = 32
AA_BOUNDS = {'requests_per_second': [0.95, 1.05], 'service_cpu_ns_per_op': [0.95, 1.05],
             'client_cpu_ns_per_op': [0.95, 1.05], 'p99_us': [0.85, 1.15],
             'service_rss_kib': [0.95, 1.05], 'service_pss_kib': [0.95, 1.05]}


def digest(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def save_json(path, value):
    path.write_text(json.dumps(value, indent=2, sort_keys=True) + '\n')


@contextmanager
def server(binary, cores, directory):
    """Start a Memory service with admission capacity independent of CPU affinity."""
    command = [str(binary), '127.0.0.1:0', str(SERVER_CONNECTION_LIMIT)]
    save_json(directory / 'server-command.json', dict(
        argv=command, cwd=str(directory), affinity_cpus=sorted(cores),
        connection_limit=SERVER_CONNECTION_LIMIT, mode='memory'))
    with (directory / 'server.log').open('w') as log:
        child = subprocess.Popen(command, cwd=directory, stdout=subprocess.PIPE, stderr=log,
                                 text=True, preexec_fn=lambda: os.sched_setaffinity(0, cores))
        try:
            with selectors.DefaultSelector() as selector:
                selector.register(child.stdout, selectors.EVENT_READ)
                if not selector.select(90):
                    raise TimeoutError('server startup')
            line = child.stdout.readline().strip()
            if child.poll() is not None:
                raise RuntimeError('server failed: ' + (directory / 'server.log').read_text()[-2000:])
            port = int(line.rsplit(':', 1)[1])
            with socket.create_connection(('127.0.0.1', port), timeout=5):
                pass
            yield port, child.pid, 'memory'
        finally:
            if child.poll() is None:
                child.kill()
            child.wait()
            child.stdout.close()


def argv_wire(command):
    words = [word if isinstance(word, bytes) else str(word).encode() for word in command]
    return b'*%d\r\n' % len(words) + b''.join(
        b'$%d\r\n' % len(word) + word + b'\r\n' for word in words)


def inherit(repo):
    directory = repo / 'tools/redis_compat'
    sys.path.insert(0, str(directory))
    import wire
    from timeseries_cluster import canonical
    spec = importlib.util.spec_from_file_location('inherited_pr158_run', directory / 'pr158_performance/run.py')
    inherited = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(inherited)
    return wire, canonical, inherited


class Tap:
    def __init__(self, reader):
        self.reader = reader
        self.data = bytearray()

    def read(self, size=-1):
        data = self.reader.read(size)
        self.data.extend(data)
        return data

    def readline(self):
        data = self.reader.readline()
        self.data.extend(data)
        return data

    def close(self):
        self.reader.close()


def connect(wire, port):
    client = wire.Connection(port)
    client.sock.settimeout(10)
    client.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
    client.reader = Tap(client.reader)
    return client


def capture(client, command):
    client.reader.data.clear()
    reply = client.request(*command)
    return reply, bytes(client.reader.data)


def require(client, *command):
    reply = client.request(*command)
    if reply[0] in ('-', '!'):
        raise AssertionError((command, reply))
    return reply


def token(node):
    if node[0] in ('$', '=') and node[1] is not None:
        return bytes.fromhex(node[1])
    return str(node[1]).encode()


def regular_value(index):
    # Exactly representable binary fractions, independent of approximate TS estimators.
    return (index + 1) * 1.25


def names(index):
    return [f'g:{cohort}:{index}' for cohort in ('regular', 'large', 'short', 'irregular', 'source', 'rollup')]


def point_rows(cohort, index, points):
    """Identical deterministic input, including finite float bit patterns.

    Non-finite payload preservation belongs to the codec's bit-level tests:
    a public TS.ADD fixture must not pretend storage preserves every NaN form.
    """
    if cohort in ('regular', 'large', 'short'):
        base, step = (NORMAL_T, 1000) if cohort == 'regular' else (LARGE_T, 1_000_000)
        return [(base + p * step, regular_value(index))
                for p in range(min(points, 2) if cohort == 'short' else points)]
    assert cohort == 'irregular'
    state = (0x39d10245acef7789 ^ index) & ((1 << 64) - 1)
    timestamp, rows = LARGE_T, []
    for _ in range(points):
        state ^= (state << 13) & ((1 << 64) - 1)
        state ^= state >> 7
        state ^= (state << 17) & ((1 << 64) - 1)
        timestamp += 1 + (state >> 40)
        # Broad finite exponents, arbitrary mantissa/sign. repr(float) is the
        # public roundtrip input; verify_samples checks exact resulting bits.
        bits = (state & 0x800fffffffffffff) | ((1 + ((state >> 52) % 2045)) << 52)
        value = struct.unpack('<d', struct.pack('<Q', bits))[0]
        assert math.isfinite(value) and timestamp < 2**63
        rows.append((timestamp, value))
    return rows


def seed(client, indices, points):
    for index in indices:
        for cohort in ('regular', 'large', 'short', 'irregular'):
            key = f'g:{cohort}:{index}'
            assert require(client, 'TS.CREATE', key, 'ENCODING', 'COMPRESSED', 'CHUNK_SIZE', 4096,
                           'LABELS', 'kind', cohort, 'rack', index) == ['+', 'OK']
            rows = point_rows(cohort, index, points)
            for offset in range(0, len(rows), 96):
                batch = rows[offset:offset + 96]
                command = ['TS.MADD']
                for timestamp, value in batch:
                    command.extend([key, timestamp, repr(value)])
                result = require(client, *command)
                assert result == ['*', [[':', str(timestamp)] for timestamp, _ in batch]], result
        source, destination = f'g:source:{index}', f'g:rollup:{index}'
        assert require(client, 'TS.CREATE', source, 'ENCODING', 'UNCOMPRESSED', 'CHUNK_SIZE', 48,
                       'RETENTION', 1, 'LABELS', 'kind', 'source', 'rack', index) == ['+', 'OK']
        assert require(client, 'TS.CREATE', destination, 'LABELS', 'kind', 'rollup',
                       'rack', index) == ['+', 'OK']
        assert require(client, 'TS.CREATERULE', source, destination, 'AGGREGATION', 'sum',
                       1000, NORMAL_T) == ['+', 'OK']
        for position in range(8):
            assert require(client, 'TS.ADD', source, NORMAL_T + position * 10, position + 1) == [
                ':', str(NORMAL_T + position * 10)]


def verify_samples(client, indices, points):
    receipts = []
    for index in indices:
        for cohort in ('regular', 'large', 'short', 'irregular'):
            key = f'g:{cohort}:{index}'
            expected = point_rows(cohort, index, points)
            response = require(client, 'TS.RANGE', key, '-', '+')
            assert response[0] == '*' and len(response[1]) == len(expected)
            for row, (timestamp, sample) in zip(response[1], expected, strict=True):
                assert row[0] == '*' and len(row[1]) == 2
                stamp, value = row[1]
                assert stamp == [':', str(timestamp)]
                assert struct.pack('<d', float(token(value))) == struct.pack('<d', sample)
            raw_dump = require(client, 'DUMP', key)
            assert raw_dump[0] == '$' and raw_dump[1] is not None
            raw = bytes.fromhex(raw_dump[1])
            exact = b''.join(struct.pack('<Qd', stamp, value) for stamp, value in expected)
            receipts.append(dict(key=key, points=len(expected), cohort=cohort,
                                 exact_timestamp_float_bits_sha256=hashlib.sha256(exact).hexdigest(),
                                 dump_bytes=len(raw), dump_sha256=hashlib.sha256(raw).hexdigest(),
                                 native_sample_payload_bytes=len(exact)))
    return receipts


def cases():
    return {
        'kv-get': dict(phase='local', command=['GET', 'g:kv']),
        'ts-range-local': dict(phase='local', command=['TS.RANGE', 'g:regular:0', '-', '+']),
        'queryindex': dict(phase='sharded', command=['TS.QUERYINDEX', 'kind=regular']),
        'mget': dict(phase='sharded', command=['TS.MGET', 'WITHLABELS', 'FILTER', 'kind=regular']),
        'mrange-regular': dict(phase='sharded', command=['TS.MRANGE', '-', '+', 'FILTER', 'kind=regular']),
        'mrange-aggregate': dict(phase='sharded', command=[
            'TS.MRANGE', '-', '+', 'AGGREGATION', 'sum', 64_000, 'FILTER', 'kind=regular']),
        'mrange-latest': dict(phase='sharded', command=['TS.MRANGE', '-', '+', 'LATEST', 'FILTER', 'kind=rollup']),
        'mrange-large-regular': dict(phase='sharded', command=[
            'TS.MRANGE', '-', '+', 'FILTER', 'kind=large']),
        'mrange-short-raw': dict(phase='sharded', command=[
            'TS.MRANGE', '-', '+', 'FILTER', 'kind=short']),
        'mrange-large-irregular': dict(phase='sharded', command=[
            'TS.MRANGE', '-', '+', 'FILTER', 'kind=irregular']),
    }


def configure(client, local_port, remote_port):
    assert require(client, 'TIMESERIES.CLUSTERSET', 'HASHFUNC', 'CRC16', 'NUMSLOTS', 16384,
                   'MYID', 'a', 'RANGES', 2,
                   'SHARD', 'a', 'ADDR', f'@127.0.0.1:{local_port}', 'MASTER',
                   'SHARD', 'b', 'ADDR', f'@127.0.0.1:{remote_port}', 'MASTER') == ['+', 'OK']


class ByteProxy:
    """Untimed, transparent application-byte observation; absent during measurement."""
    def __init__(self, destination):
        self.destination = destination
        self.listener = socket.socket()
        self.listener.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        self.listener.bind(('127.0.0.1', 0))
        self.listener.listen()
        self.listener.settimeout(0.1)
        self.port = self.listener.getsockname()[1]
        self.stop = threading.Event()
        self.condition = threading.Condition()
        self.records = []
        self.active = 0
        self.workers = []
        self.thread = threading.Thread(target=self.accept, name='untimed-byte-observer')

    def __enter__(self):
        self.thread.start()
        return self

    def accept(self):
        while not self.stop.is_set():
            try:
                incoming, _ = self.listener.accept()
            except socket.timeout:
                continue
            except OSError:
                if self.stop.is_set():
                    break
                raise
            with self.condition:
                self.active += 1
            worker = threading.Thread(target=self.relay, args=(incoming,))
            self.workers.append(worker)
            worker.start()

    def relay(self, incoming):
        request, response = bytearray(), bytearray()
        error = None
        try:
            with incoming, socket.create_connection(('127.0.0.1', self.destination), timeout=5) as outgoing:
                for sock in (incoming, outgoing):
                    sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
                    sock.settimeout(5)
                readers = {incoming, outgoing}
                deadline = time.monotonic() + 10
                while readers:
                    if time.monotonic() >= deadline or self.stop.is_set():
                        raise TimeoutError('untimed byte observer did not finish')
                    readable, _, _ = select.select(list(readers), [], [], 0.1)
                    for source in readable:
                        data = source.recv(65536)
                        destination = outgoing if source is incoming else incoming
                        if not data:
                            readers.remove(source)
                            destination.shutdown(socket.SHUT_WR)
                            continue
                        target = request if source is incoming else response
                        if len(target) + len(data) > 16 * 1024 * 1024:
                            raise ValueError('untimed audit capture exceeds its bounded fixture budget')
                        target.extend(data)
                        destination.sendall(data)
        except Exception:
            error = traceback.format_exc()
        finally:
            with self.condition:
                self.records.append(dict(request=bytes(request), response=bytes(response), error=error))
                self.active -= 1
                self.condition.notify_all()

    def completed(self, start):
        with self.condition:
            if not self.condition.wait_for(lambda: self.active == 0 and len(self.records) > start, timeout=12):
                raise TimeoutError('missing complete shard transport observation')
            rows = self.records[start:]
        if any(row['error'] for row in rows):
            raise RuntimeError(rows)
        return rows

    def __exit__(self, *unused):
        self.stop.set()
        self.listener.close()
        self.thread.join(1)
        for worker in self.workers:
            worker.join(6)
        if self.thread.is_alive() or any(worker.is_alive() for worker in self.workers):
            raise RuntimeError('byte observer failed to terminate before direct measurement')


def stream_commands(wire, raw):
    decoder = wire.Connection.__new__(wire.Connection)
    decoder.reader = io.BytesIO(raw)
    result = []
    while decoder.reader.tell() < len(raw):
        frame = decoder.read()
        assert frame[0] == '*' and frame[1]
        result.append(token(frame[1][0]).decode('ascii'))
    return result


def byte_audit(a, client, local_port, peer_port, selected, expected, directory, role):
    result = {}
    spec = importlib.util.spec_from_file_location('native_ts_byte_transport', HERE / 'compatibility.py')
    compatibility = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(compatibility)
    # Reuse the established reset-aware real connection observer. A rejected
    # v2 attempt closes its socket before v1 opens; raw bytes of both remain.
    with compatibility.CompatibilityProxy(peer_port) as proxy:
        configure(client, local_port, proxy.port)
        for name in selected:
            rows = []
            command = cases()[name]['command']
            for repeat in range(3):
                marker = len(proxy.records)
                reply, raw = capture(client, command)
                assert a.canonical(command, reply) == expected[name]
                transports = sorted(proxy.completed(marker), key=lambda row: row['accepted_at_ns'])
                record = dict(repeat=repeat, connections=len(transports),
                              client_response_bytes=len(raw), request_bytes=0, response_bytes=0,
                              connections_detail=[])
                versions = []
                for index, transport in enumerate(transports):
                    prefix = directory / f'{name}-{repeat}-{index}'
                    request_path = prefix.with_suffix('.request.bin')
                    response_path = prefix.with_suffix('.response.bin')
                    request_path.write_bytes(transport['request'])
                    response_path.write_bytes(transport['response'])
                    frames = compatibility.frames(a.wire, transport['request'])
                    commands = [words[0].decode('ascii') for words in frames]
                    native = [words for words in frames if words[0] == b'TS._LOCAL']
                    assert len(native) == 1 and 'EVAL_RO' not in commands, (role, commands)
                    versions.append(native[0][1].decode('ascii'))
                    detail = dict(commands=commands, request_bytes=len(transport['request']),
                                  response_bytes=len(transport['response']),
                                  protocol_version=versions[-1], close_events=transport['close_events'],
                                  accepted_at_ns=transport['accepted_at_ns'], completed_at_ns=transport['completed_at_ns'],
                                  request_file=str(request_path), response_file=str(response_path),
                                  request_sha256=digest(request_path), response_sha256=digest(response_path))
                    record['connections_detail'].append(detail)
                    record['request_bytes'] += detail['request_bytes']
                    record['response_bytes'] += detail['response_bytes']
                wanted = ['1'] if role == 'baseline' else (['2', '1'] if a.panel_kind == 'mixed-v1' else ['2'])
                assert versions == wanted, ('unexpected real peer negotiation', role, versions, wanted)
                record['protocol_versions'] = versions
                rows.append(record)
            result[name] = rows
    configure(client, local_port, peer_port)
    save_json(directory / 'transport.json', result)
    return result


def process_sample(common, processes):
    rows = {}
    for name, pid in processes.items():
        start = time.monotonic_ns()
        rows[name] = dict(pid=pid, sample_begin_ns=start, **common.sample(pid),
                          sample_end_ns=time.monotonic_ns())
    return rows


def measure(a, port, processes, command, expected_raw, directory, milliseconds):
    directory.mkdir()
    request_path, response_path = directory / 'request.bin', directory / 'oracle.bin'
    request_path.write_bytes(argv_wire(command))
    response_path.write_bytes(expected_raw)
    remaining_ms = int((a.deadline - time.monotonic()) * 1000)
    if remaining_ms < a.max_ms + a.warmup_ms + 2000:
        raise TimeoutError('global runtime budget cannot fit another complete measurement window')
    command_line = [str(a.driver), str(port), str(request_path), str(response_path),
                    str(milliseconds), str(a.warmup_ms), str(a.max_ms), str(a.min_samples),
                    str(a.max_samples), str(directory / 'histogram.txt'), '5000']
    with (directory / 'driver.stderr').open('w') as stderr:
        child = subprocess.Popen(command_line, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                 stderr=stderr, text=True, close_fds=True,
                                 preexec_fn=lambda: os.sched_setaffinity(0, a.client_cpus))
        try:
            assert a.common.read_result(child, a.warmup_ms / 1000 + 15) == {'phase': 'ready'}
            observed = dict(processes, client=child.pid)
            before = process_sample(a.common, observed)
            released = time.monotonic_ns()
            child.stdin.write('\n'); child.stdin.flush()
            assert a.common.read_result(child, a.max_ms / 1000 + 8) == {'phase': 'measured'}
            barrier_arrived = time.monotonic_ns()
            after = process_sample(a.common, observed)
            child.stdin.write('\n'); child.stdin.flush()
            result = a.common.read_result(child, 8)
            assert child.wait(timeout=8) == 0
        finally:
            if child.poll() is None:
                child.kill()
            child.wait()
            child.stdin.close()
            child.stdout.close()
    counts = {}
    for line in (directory / 'histogram.txt').read_text().splitlines():
        ns, number = map(int, line.split())
        counts[ns] = number
    assert sum(counts.values()) == result['requests']
    assert result['verified_responses'] == result['requests'] and result['final_response_verified']
    assert not result['debug_assertions'], 'debug client is outside this performance contract'
    assert result['request_bytes_per_op'] == request_path.stat().st_size
    assert result['response_bytes_per_op'] == response_path.stat().st_size
    cpu = {name: after[name]['cpu_ns'] - before[name]['cpu_ns'] for name in observed}
    server_cpu = sum(cpu[name] for name in processes)
    result.update(command=command, command_line=command_line, request_sha256=digest(request_path),
                  response_sha256=digest(response_path), before=before, after=after,
                  cpu_ns_by_process=cpu, service_cpu_ns_per_op=server_cpu / result['requests'],
                  client_cpu_ns_per_op=cpu['client'] / result['requests'],
                  service_rss_kib=sum(after[name]['rss_kib'] for name in processes),
                  service_pss_kib=sum(after[name]['pss_kib'] for name in processes),
                  release_ns=released, measured_barrier_ns=barrier_arrived,
                  barrier_wall_seconds=(barrier_arrived - released) / 1e9,
                  latency_scope='one public query, socket write/read and exact response comparison; pipeline=1',
                  memory_scope='barrier RSS/PSS and process-lifetime VmHWM; not an allocation peak per query')
    save_json(directory / 'result.json', result)
    return result


def counterexample(a, coordinator, peer, directory, role):
    source, destination = 'g:counter:source', 'g:counter:rollup'
    require(peer, 'TS.CREATE', source, 'ENCODING', 'UNCOMPRESSED', 'CHUNK_SIZE', 48, 'RETENTION', 1)
    require(peer, 'TS.CREATE', destination, 'LABELS', 'kind', 'counter')
    require(peer, 'TS.CREATERULE', source, destination, 'AGGREGATION', 'sum', 1000, LARGE_T)
    for position in range(8):
        require(peer, 'TS.ADD', source, LARGE_T + position * 10, position + 1)
    rows = []
    for command in [['TS.MGET', 'LATEST', 'FILTER', 'kind=counter'],
                    ['TS.MRANGE', '-', '+', 'LATEST', 'FILTER', 'kind=counter']]:
        expected, expected_raw = capture(peer, command)
        actual, actual_raw = capture(coordinator, command)
        equal = a.canonical(command, actual) == a.canonical(command, expected)
        rows.append(dict(command=command, expected=expected, actual=actual, equal=equal,
                         expected_sha256=hashlib.sha256(expected_raw).hexdigest(),
                         actual_sha256=hashlib.sha256(actual_raw).hexdigest(),
                         classification='correctness-only; never timed or included in a speed ratio'))
        # Both current causal arms have the exact Native LATEST repair. The
        # historical legacy failure is retained by the separate legacy panel.
        assert equal, rows[-1]
    save_json(directory / 'large-latest-counterexample.json', rows)


def features(manifest):
    artifacts = manifest['artifacts']
    if isinstance(artifacts, dict):
        # The historical builder also builds a smaller standalone Native arm.
        # Only the actual service build establishes this TCP core feature union.
        artifacts = artifacts['server']
    result = {}
    for name in ('nazo_state', 'nazo-state-server', 'nazo_state_server'):
        result[name] = sorted({tuple(sorted(item['features'])) for item in artifacts
                               if item.get('target', {}).get('name') == name})
    service = result['nazo-state-server'] + result['nazo_state_server']
    expected = {'default', 'sentinel', 'vector', 'timeseries', 'probabilistic'}
    assert service and all(set(row) == expected for row in service), service
    core = {'fixed-clock', 'persistence', 'key-watch', 'json', 'search', 'vector', 'timeseries', 'probabilistic'}
    assert result['nazo_state'] and all(core == set(row) for row in result['nazo_state']), result
    return result


def verify_source(manifest, expected_commit, validation_source):
    """Validate the exact clean source without amending its original manifest."""
    repository = validation_source or Path(manifest['repository'])
    source = manifest['source']
    head = subprocess.check_output(['git', '-C', str(repository), 'rev-parse', 'HEAD'], text=True).strip()
    tree = subprocess.check_output(['git', '-C', str(repository), 'rev-parse', 'HEAD^{tree}'], text=True).strip()
    patch = subprocess.check_output(['git', '-C', str(repository), 'diff', '--binary', 'HEAD'])
    assert head == source['head'] == expected_commit
    assert tree == source['tree'], 'source tree differs from its build receipt'
    assert not patch and source['diff_sha256'] == hashlib.sha256(b'').hexdigest(), 'source must be clean'
    untracked = subprocess.check_output([
        'git', '-C', str(repository), 'ls-files', '--others', '--exclude-standard', '-z']).decode().split('\0')
    assert not any(untracked) and not source.get('untracked', {}), 'untracked source is not an exact arm'
    original = subprocess.check_output(['git', '-C', str(repository), 'show', 'HEAD:' + SOURCE_MANIFEST])
    assert digest(repository / SOURCE_MANIFEST) == hashlib.sha256(original).hexdigest(), 'source manifest was rewritten'
    return repository


def verify_manifest(path, role, candidate_commit, validation_source):
    manifest = json.loads(path.read_text())
    assert manifest['complete']
    binary = manifest['binaries']['server']
    assert digest(binary['path']) == binary['sha256'], 'server bytes differ from build receipt'
    verify_source(manifest, BASE if role == 'baseline' else candidate_commit, validation_source)
    return manifest


def suite(a, manifest, role, label, phase, block, order, canonical_oracles, log):
    directory = a.output / f'{phase}-{block}-{label}'
    directory.mkdir()
    local_dir = directory / 'coordinator'; local_dir.mkdir()
    binary = Path(manifest['binaries']['server']['path'])
    with ExitStack() as stack:
        port, pid, _ = stack.enter_context(server(binary, a.coordinator_cpus, local_dir))
        client = stack.enter_context(closing(connect(a.wire, port)))
        assert require(client, 'SET', 'g:kv', 'native-ts-ordinary-kv-control') == ['+', 'OK']
        seed(client, range(a.series), a.points)
        save_json(directory / 'initial-samples.json', verify_samples(client, range(a.series), a.points))
        expected, raw = {}, {}
        for name in a.workloads:
            command = cases()[name]['command']
            reply, raw[name] = capture(client, command)
            assert reply[0] not in ('-', '!'), reply
            expected[name] = a.canonical(command, reply)
            if name in canonical_oracles:
                assert expected[name] == canonical_oracles[name], ('different standalone business result', role, name)
            else:
                canonical_oracles[name] = expected[name]
            (directory / f'local-oracle-{name}.bin').write_bytes(raw[name])
        save_json(directory / 'local-oracle-hashes.json', {
            name: dict(raw_sha256=hashlib.sha256(raw[name]).hexdigest(),
                       canonical_sha256=hashlib.sha256(json.dumps(expected[name], separators=(',', ':')).encode()).hexdigest())
            for name in a.workloads})
        durations = a.aa_ms if phase == 'AA' else a.ms
        for name in order:
            if phase == 'preflight' or cases()[name]['phase'] != 'local':
                continue
            row = measure(a, port, {'coordinator': pid}, cases()[name]['command'], raw[name],
                          directory / name, durations)
            row.update(phase=phase, block=block, role=role, label=label, workload=name, active_services=1)
            log.write(json.dumps(row) + '\n'); log.flush()
        peer_dir = directory / 'peer'; peer_dir.mkdir()
        peer_binary = Path(a.peer_manifest['binaries']['server']['path']) if a.peer_manifest else binary
        peer_port, peer_pid, _ = stack.enter_context(server(peer_binary, a.peer_cpus, peer_dir))
        peer = stack.enter_context(closing(connect(a.wire, peer_port)))
        indices = list(range(1, a.series, 2))
        seed(peer, indices, a.points)
        save_json(directory / 'remote-samples.json', verify_samples(peer, indices, a.points))
        for index in indices:
            for key in names(index):
                assert require(client, 'DEL', key) == [':', '1']
        configure(client, port, peer_port)
        selected = [name for name in order if cases()[name]['phase'] == 'sharded']
        for name in selected:
            command = cases()[name]['command']
            reply, raw[name] = capture(client, command)
            assert a.canonical(command, reply) == expected[name], ('fanout differs from standalone oracle', role, name, reply)
            (directory / f'sharded-oracle-{name}.bin').write_bytes(raw[name])
        byte_dir = directory / 'bytes'; byte_dir.mkdir()
        transport = byte_audit(a, client, port, peer_port, selected, expected, byte_dir, role)
        for name in selected:
            if phase == 'preflight':
                continue
            row = measure(a, port, {'coordinator': pid, 'peer': peer_pid}, cases()[name]['command'],
                          raw[name], directory / name, durations)
            byte_rows = transport[name]
            row.update(phase=phase, block=block, role=role, label=label, workload=name, active_services=2,
                       transport_audit=byte_rows,
                       shard_request_bytes_per_op=statistics.median(r['request_bytes'] for r in byte_rows),
                       shard_response_bytes_per_op=statistics.median(r['response_bytes'] for r in byte_rows),
                       shard_connections_per_op=statistics.median(r['connections'] for r in byte_rows),
                       peer_source_commit=(a.peer_manifest or manifest)['source']['head'],
                       panel_kind=a.panel_kind,
                       shard_bytes_scope='three separate untimed transparent observations; timed route is direct')
            log.write(json.dumps(row) + '\n'); log.flush()
        # Exact public replies after the run must still match the same data oracle.
        for name in selected:
            reply, _ = capture(client, cases()[name]['command'])
            assert a.canonical(cases()[name]['command'], reply) == expected[name]
        counterexample(a, client, peer, directory, role)


def ratio(after, before):
    if not (isinstance(before, (int, float)) and isinstance(after, (int, float))):
        return None
    if not (math.isfinite(before) and math.isfinite(after)) or min(before, after) <= 0:
        return None
    value = after / before
    return value if math.isfinite(value) and value > 0 else None


def aa_gates(output, workloads):
    rows = [json.loads(line) for line in (output / 'runs.jsonl').read_text().splitlines()]
    gates = {}
    for name in workloads:
        cohort = [row for row in rows if row['phase'] == 'AA' and row['workload'] == name]
        pairs = []
        for block in range(4):
            group = [row for row in cohort if row['block'] == block]
            found = {row['label']: row for row in group}
            if len(group) != 2 or set(found) != {'baseline_a', 'baseline_b'}:
                pairs.append(dict(block=block, valid=False, reason='missing or repeated fixed AA arm'))
                continue
            before, after = found['baseline_a'], found['baseline_b']
            ratios = {metric: ratio(after[metric], before[metric]) for metric in AA_BOUNDS}
            valid = all(row['minimum_samples_met'] and row['time_target_met'] and row['requests'] >= 1000
                        for row in group) and all(value is not None for value in ratios.values())
            pairs.append(dict(block=block, valid=valid, ratios=ratios,
                              samples={label: found[label]['requests'] for label in found}))
        valid = len(cohort) == 8 and all(pair['valid'] for pair in pairs)
        medians = {metric: statistics.median(pair['ratios'][metric] for pair in pairs)
                   if all(pair.get('ratios', {}).get(metric) is not None for pair in pairs)
                   else None for metric in AA_BOUNDS}
        failed = [metric for metric, (low, high) in AA_BOUNDS.items()
                  if medians[metric] is None or not low <= medians[metric] <= high]
        gates[name] = dict(passed=valid and not failed, valid=valid, pairs=pairs,
                           paired_medians=medians, failed_metrics=failed,
                           invalid_pair_blocks=[pair['block'] for pair in pairs if not pair['valid']])
    result = dict(bounds_inclusive=AA_BOUNDS, fixed_pairs=4, purpose='validity only; no bias subtraction',
                  failure_policy='retain every AA row; skip only the affected workload AB; no retries',
                  workloads=gates)
    save_json(output / 'aa-gates.json', result)
    return result


def summarize(output):
    rows = [json.loads(line) for line in (output / 'runs.jsonl').read_text().splitlines()]
    summary = []
    metrics = ['requests_per_second', 'p99_us', 'service_cpu_ns_per_op', 'client_cpu_ns_per_op',
               'service_rss_kib', 'service_pss_kib', 'response_bytes_per_op',
               'shard_request_bytes_per_op', 'shard_response_bytes_per_op']
    for phase in ('AA', 'AB'):
        for name in sorted({r['workload'] for r in rows if r['phase'] == phase}):
            cohort = [r for r in rows if r['phase'] == phase and r['workload'] == name]
            for block in sorted({r['block'] for r in cohort}):
                pair = [r for r in cohort if r['block'] == block]
                labels = ('baseline_a', 'baseline_b') if phase == 'AA' else ('baseline', 'candidate')
                found = {r['label']: r for r in pair}
                if len(pair) != 2 or set(found) != set(labels):
                    summary.append(dict(phase=phase, workload=name, block=block, complete_pair=False))
                    continue
                before, after = (found[label] for label in labels)
                ratios = {metric: ratio(after[metric], before[metric]) for metric in metrics
                          if metric in before and metric in after}
                summary.append(dict(phase=phase, workload=name, block=block, complete_pair=True,
                                    numerator=labels[1], denominator=labels[0], ratios=ratios,
                                    samples={label: found[label]['requests'] for label in labels},
                                    minimum_samples_met=all(r['minimum_samples_met'] for r in pair),
                                    time_target_met=all(r['time_target_met'] for r in pair),
                                    p99_reportable=all(r['requests'] >= 1000 for r in pair),
                                    metric_ratios_valid=all(v is not None for v in ratios.values())))
    save_json(output / 'paired-summary.json', summary)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ('repo', 'baseline-manifest', 'candidate-manifest', 'driver-manifest', 'output'):
        parser.add_argument('--' + name, required=True, type=lambda v: Path(v).resolve())
    parser.add_argument('--coordinator-cpus')
    parser.add_argument('--peer-cpus')
    parser.add_argument('--client-cpus')
    for role in ('baseline', 'candidate'):
        parser.add_argument('--' + role + '-validation-source', type=lambda v: Path(v).resolve(),
                            help='explicit relocated frozen worktree; build receipt remains unchanged')
    parser.add_argument('--panel-kind', choices=('full', 'mixed-v1'), default='full')
    parser.add_argument('--peer-manifest', type=lambda v: Path(v).resolve(),
                        help='mixed-v1 only: the same frozen baseline v1 peer for both coordinators')
    parser.add_argument('--peer-validation-source', type=lambda v: Path(v).resolve())
    parser.add_argument('--workloads', nargs='+', choices=list(cases()), default=list(cases()))
    parser.add_argument('--series', type=int, default=4)
    parser.add_argument('--points', type=int, default=1024)
    parser.add_argument('--ms', type=int, default=1500)
    parser.add_argument('--aa-ms', type=int, default=1000)
    parser.add_argument('--max-ms', type=int, default=15000)
    parser.add_argument('--min-samples', type=int, default=1000)
    parser.add_argument('--max-samples', type=int, default=1_000_000)
    parser.add_argument('--warmup-ms', type=int, default=200)
    parser.add_argument('--runtime-seconds', type=int, default=900)
    parser.add_argument('--seed', type=int, default=15807)
    parser.add_argument('--candidate-commit', default=CANDIDATE,
                        help='must equal the immutable packed-candidate SHA in contract.json')
    parser.add_argument('--preflight-only', action='store_true',
                        help='verify both full-service fixtures and byte routes without timing or CPU ratios')
    a = parser.parse_args()
    assert a.series >= 2 and a.series % 2 == 0 and 1 <= a.points <= 65536
    assert 0 < a.aa_ms <= a.max_ms and 0 < a.ms <= a.max_ms
    assert a.min_samples > 0 and a.max_samples >= a.min_samples and a.warmup_ms >= 0
    assert len(set(a.workloads)) == len(a.workloads)
    contract = json.loads((HERE / 'contract.json').read_text())
    assert a.candidate_commit == CANDIDATE == contract['candidate_commit']
    assert BASE == contract['baseline_commit']
    assert AA_BOUNDS == contract['aa_bounds_inclusive']
    assert (a.series, a.points, a.seed) == (contract['series'], contract['points'], contract['seed'])
    assert (a.aa_ms, a.ms, a.max_ms, a.min_samples, a.max_samples, a.warmup_ms) == (
        contract['aa_ms'], contract['ab_ms'], contract['max_window_ms'], contract['minimum_samples'],
        contract['maximum_samples'], contract['warmup_ms'])
    assert a.workloads == contract['panels'][a.panel_kind]['workloads'], 'panel cannot silently omit predeclared cells'
    assert a.runtime_seconds == contract['panels'][a.panel_kind]['runtime_seconds']
    assert bool(a.peer_manifest) == (a.panel_kind == 'mixed-v1')
    a.wire, a.canonical, a.common = inherit(a.repo)
    cpus = sorted(os.sched_getaffinity(0))
    if not all([a.coordinator_cpus, a.peer_cpus, a.client_cpus]) and len(cpus) < 3:
        parser.error('three disjoint allowed CPUs or explicit service/client masks are required')
    a.coordinator_cpus = a.common.cpu_set(a.coordinator_cpus or str(cpus[0]))
    a.peer_cpus = a.common.cpu_set(a.peer_cpus or str(cpus[1]))
    a.client_cpus = a.common.cpu_set(a.client_cpus or str(cpus[2]))
    assert not set(a.client_cpus) & (set(a.coordinator_cpus) | set(a.peer_cpus))
    manifests = {role: verify_manifest(getattr(a, role + '_manifest'), role, a.candidate_commit,
                                       getattr(a, role + '_validation_source'))
                 for role in ('baseline', 'candidate')}
    for key in ('profile', 'rustc', 'checked_in_release_profile', 'service_codegen_units', 'wrapper_sha256'):
        assert manifests['baseline'].get(key) == manifests['candidate'].get(key), ('build contract differs', key)
    assert features(manifests['baseline']) == features(manifests['candidate'])
    compiler_env = lambda m: {k: v for k, v in m.get('environment', {}).items()
                             if k.startswith('CARGO_PROFILE_RELEASE_') or k in (
                                 'RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS', 'RUSTC_BOOTSTRAP', 'CARGO_BUILD_TARGET')}
    assert compiler_env(manifests['baseline']) == compiler_env(manifests['candidate'])
    if a.peer_manifest:
        a.peer_manifest = verify_manifest(a.peer_manifest, 'baseline', a.candidate_commit, a.peer_validation_source)
        assert features(a.peer_manifest) == features(manifests['baseline'])
        assert a.peer_manifest['binaries']['server'] == manifests['baseline']['binaries']['server']
    driver = json.loads(a.driver_manifest.read_text())
    assert driver['complete'] and driver['source_sha256'] == digest(HERE / 'driver.rs')
    assert driver['rustc'].strip() == manifests['candidate']['rustc'].strip()
    a.driver = Path(driver['binary']['path'])
    assert digest(a.driver) == driver['binary']['sha256']
    a.output.mkdir(parents=True, exist_ok=False)
    plan = [('preflight', 0, ['baseline', 'candidate'])]
    if not a.preflight_only:
        for phase, labels in [('AA', ['baseline_a', 'baseline_b']), ('AB', ['baseline', 'candidate'])]:
            for block, reverse in enumerate([False, True, True, False]):
                plan.append((phase, block, list(reversed(labels)) if reverse else labels))
    rng = random.Random(a.seed)
    plan = [dict(phase=phase, block=block, labels=labels, order=rng.sample(a.workloads, len(a.workloads)))
            for phase, block, labels in plan]
    metadata = dict(schema='pr158.native-ts.packed-tcp-panel.v1', complete=False,
                    manifests=manifests, driver_manifest=driver, contract=contract,
                    contract_sha256=digest(HERE / 'contract.json'), plan=plan, peer_manifest=a.peer_manifest,
                    source_validation={role: dict(original_build_repository=m['repository'],
                        validation_source=str(getattr(a, role + '_validation_source') or m['repository']),
                        build_manifest_modified=False) for role, m in manifests.items()},
                    aa_bounds_inclusive=AA_BOUNDS, fixed_aa_pairs=4, fixed_ab_pairs=4,
                    not_performance=a.preflight_only, skipped_ab_workloads=[],
                    arguments={k: str(v) if isinstance(v, Path) else v for k, v in vars(a).items()
                               if k not in ('wire', 'canonical', 'common')},
                    harness_sha256={p.name: digest(p) for p in HERE.iterdir() if p.is_file()},
                    inherited_sha256={p: digest(a.repo / p) for p in [
                        'tools/redis_compat/wire.py', 'tools/redis_compat/timeseries_cluster.py',
                        'tools/redis_compat/pr158_performance/run.py']},
                    actual_feature_sets=features(manifests['candidate']),
                    server_connection_limit=SERVER_CONNECTION_LIMIT,
                    platform=dict(zip(('sysname', 'nodename', 'release', 'version', 'machine'), os.uname())),
                    affinity=cpus, dataset=dict(series_per_raw_cohort=a.series, points_per_series=a.points,
                    placement='even indices on coordinating node; odd on the one remote node; no third service',
                    regular_timestamp_base=NORMAL_T, large_timestamp_base=LARGE_T),
                    p99_note='nearest-rank histogram upper bounds (<0.1% bin error); 1000 is a reporting minimum, not a confidence guarantee',
                    scope='full default production service features; Memory TCP, one closed-loop client; no peak-throughput or persistence-performance claim')
    save_json(a.output / 'metadata.json', metadata)
    a.deadline = time.monotonic() + a.runtime_seconds
    started = time.time_ns()
    try:
        oracles = {}
        gates = None
        with (a.output / 'runs.jsonl').open('w') as log:
            for item in plan:
                order = item['order']
                if item['phase'] == 'AB':
                    if gates is None:
                        gates = aa_gates(a.output, a.workloads)
                        metadata['aa_gates'] = gates
                        metadata['skipped_ab_workloads'] = [name for name, gate in gates['workloads'].items()
                                                             if not gate['passed']]
                        save_json(a.output / 'metadata.json', metadata)
                    order = [name for name in order if gates['workloads'][name]['passed']]
                    if not order:
                        continue
                for label in item['labels']:
                    role = 'baseline' if label.startswith('baseline') else 'candidate'
                    suite(a, manifests[role], role, label, item['phase'], item['block'], order, oracles, log)
        metadata['complete'] = True
        metadata['all_workloads_reached_ab'] = not a.preflight_only and not metadata['skipped_ab_workloads']
    except Exception:
        (a.output / 'failure.txt').write_text(traceback.format_exc())
        raise
    finally:
        metadata.update(started_unix_ns=started, ended_unix_ns=time.time_ns())
        save_json(a.output / 'metadata.json', metadata)
        summarize(a.output)


if __name__ == '__main__':
    main()
