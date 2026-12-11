#!/usr/bin/env python3
"""Independent, read-only verifier for the frozen 713a2bc packed-TCP study.

Only stdlib + the hash-pinned inherited RESP reader are used. No product binary,
build, server, socket, benchmark, download, or source mutation is invoked.
Incomplete input exits 3 without claiming verification; integrity failures exit
1. Exit 0 means evidence integrity, never automatic performance adoption.
"""
import argparse
import collections
import datetime
import hashlib
import importlib.util
import io
import json
import math
import os
from pathlib import Path
import random
import statistics
import struct
import subprocess
import sys
import traceback

# Importing the inherited parser must not create files in the frozen harness.
sys.dont_write_bytecode = True

BASE = "6d3a294a5842630c5371b8abed2e6cbaa12bdd24"
CANDIDATE = "8c6b5d27d3cb7fa3b68932164bafcab8c4f77fe6"
LEGACY = "fd4f648f7c6a4225071186e6448045717e7799e8"
CONTRACT_SHA = "b1a5db3abb21cdd05c26dc72c628263ab1d2ab5c2c408ee3c121dbb02cca0d4c"
WIRE_SHA = "b8734218f9935f72aa74e4d88b181bea90fcbf1f14b5433b8dbd8da4339cb622"
DRIVER_SHA = "fa1f824b968a3b8d5efb48653a94bc46efae65f397bc9d36857a5410a845871a"
SHARED_DRIVER_SHA = "1068c4c3392a9737c6031b34d447265da477571333227a1b0c9080e6bca0ca15"
HARNESS_RECEIPT_SHA = "c3f48544c83d82cdcae202315a008715ce4d9d97f7807c617aa7f41b05e7c8cb"
CRITICAL_HARNESS = {
    'tools/redis_compat/pr158_native_ts/run.py': '5bc5e656489af6aa83c2f0eb11e326882f79d587b5eb8280e8c72c2c9ab2e770',
    'tools/redis_compat/pr158_native_ts/cloud.py': '4a3ac45c5ae71961a4dd3d69fd08c72afd601432bea720bd6728427ad32a1abb',
    'tools/redis_compat/pr158_native_ts/compatibility.py': '51f80da05aa417d2585275375306327c08160c1ae999f87ba674f6b56741feb7',
    'tools/redis_compat/pr158_native_ts/build_driver.py': '6c2d879202a951ed81a80bbd58b7c63f46703a6f9c5961f899d68166debfcda5',
    'tools/redis_compat/pr158_native_ts/preflight_checks.py': '592d8fa18b667e8cb91904da9f4c242af46f30c13197dc3f2783e20ed8e684af',
    'tools/redis_compat/pr158_session_g/build.py': 'c3577a8211c827d16c3d690f6cdce2ef0a1165a05efd6859e980fa1b4eca6e5b',
    'tools/redis_compat/pr158_session_g/cloud.py': '42be153f9a56d758e75d1898f87908a7df8afe81fdd869e413445654099794b9',
    'tools/redis_compat/pr158_performance/run.py': '47353f98fddb3335b6b968111ab6a198772384f19a33133f3782be4b2b3a8820',
    'tools/redis_compat/timeseries_cluster.py': '9baa9e78677f9451f64ebf89875bd25187d52e7c80b05c482e31c57cd147f7f0',
}
EMPTY_SHA = hashlib.sha256(b"").hexdigest()
CORE = set("fixed-clock json key-watch persistence probabilistic search timeseries vector".split())
SERVICE = set("default probabilistic sentinel timeseries vector".split())
PROFILE = "research-o3-lto-off-cgu128-debug0"
SOURCE_MANIFEST = "docs/convergence/source-manifest.json"
NATIVE = "tools/redis_compat/pr158_native_ts"
AA_BOUNDS = {k: (.85, 1.15) if k == 'p99_us' else (.95, 1.05) for k in (
    'requests_per_second', 'service_cpu_ns_per_op', 'client_cpu_ns_per_op',
    'p99_us', 'service_rss_kib', 'service_pss_kib')}
EXTRA_METRICS = ('response_bytes_per_op', 'shard_request_bytes_per_op',
                 'shard_response_bytes_per_op', 'shard_connections_per_op',
                 'client_rss_kib', 'client_pss_kib', 'total_cpu_ns_per_op',
                 'coordinator_cpu_ns_per_op', 'peer_cpu_ns_per_op',
                 'coordinator_rss_kib', 'peer_rss_kib',
                 'coordinator_pss_kib', 'peer_pss_kib')
CASES = {
    'kv-get': ['GET', 'g:kv'],
    'ts-range-local': ['TS.RANGE', 'g:regular:0', '-', '+'],
    'queryindex': ['TS.QUERYINDEX', 'kind=regular'],
    'mget': ['TS.MGET', 'WITHLABELS', 'FILTER', 'kind=regular'],
    'mrange-regular': ['TS.MRANGE', '-', '+', 'FILTER', 'kind=regular'],
    'mrange-aggregate': ['TS.MRANGE', '-', '+', 'AGGREGATION', 'sum', 64000, 'FILTER', 'kind=regular'],
    'mrange-latest': ['TS.MRANGE', '-', '+', 'LATEST', 'FILTER', 'kind=rollup'],
    'mrange-large-regular': ['TS.MRANGE', '-', '+', 'FILTER', 'kind=large'],
    'mrange-short-raw': ['TS.MRANGE', '-', '+', 'FILTER', 'kind=short'],
    'mrange-large-irregular': ['TS.MRANGE', '-', '+', 'FILTER', 'kind=irregular'],
}
LOCAL = {'kv-get', 'ts-range-local'}
NORMAL_T, LARGE_T = 1700000000000, 1700000000000000001


def sha(path):
    h = hashlib.sha256()
    with Path(path).open('rb') as f:
        for chunk in iter(lambda: f.read(1024 * 1024), b''):
            h.update(chunk)
    return h.hexdigest()


def load(path):
    return json.loads(Path(path).read_text())


def numeric(value):
    return isinstance(value, (float, int)) and not isinstance(value, bool) and math.isfinite(value)


def ratio(a, b):
    return a / b if numeric(a) and numeric(b) and min(a, b) > 0 else None


def median(values):
    return statistics.median(values) if values and all(numeric(v) for v in values) else None


def close(a, b):
    return numeric(a) and numeric(b) and math.isclose(a, b, rel_tol=1e-12, abs_tol=1e-10)


def token(node):
    return bytes.fromhex(node[1]) if node[0] in ('$', '=') and node[1] is not None else str(node[1]).encode()


def canonical(command, node):
    # The only unordered forms in this contract. No value, float, label, or
    # timestamp conversion; this is intentionally narrower than a normalizer.
    verb = str(command[0]).upper()
    if node[0] == '*' and isinstance(node[1], list):
        if verb in ('TS.QUERYINDEX', 'TS.QUERYLABELS'):
            return ['*', sorted(node[1], key=repr)]
        if verb in ('TS.MGET', 'TS.MRANGE', 'TS.MREVRANGE'):
            return ['*', sorted(node[1], key=lambda r: repr(r[1][0]))]
    return node


def argv_wire(command):
    words = [x if isinstance(x, bytes) else str(x).encode() for x in command]
    return b'*%d\r\n' % len(words) + b''.join(b'$%d\r\n' % len(x) + x + b'\r\n' for x in words)


def point_rows(cohort, index, points):
    if cohort != 'irregular':
        start, step = (NORMAL_T, 1000) if cohort == 'regular' else (LARGE_T, 1000000)
        return [(start + i * step, (index + 1) * 1.25) for i in range(min(points, 2) if cohort == 'short' else points)]
    state, timestamp, rows, mask = 0x39d10245acef7789 ^ index, LARGE_T, [], (1 << 64) - 1
    for _ in range(points):
        state ^= (state << 13) & mask
        state ^= state >> 7
        state ^= (state << 17) & mask
        timestamp += 1 + (state >> 40)
        bits = (state & 0x800fffffffffffff) | ((1 + ((state >> 52) % 2045)) << 52)
        rows.append((timestamp, struct.unpack('<d', struct.pack('<Q', bits))[0]))
    return rows


class Review:
    def __init__(self, root):
        self.root, self.original = root, root
        self.report = dict(schema='pr158.native-ts.packed-independent-review.v1', root=str(root),
                           status='incomplete', input_complete=False, data_integrity_passed=False,
                           checks=0, errors=[], panels={}, compatibility={}, builds={}, limitations=[
            'Evidence verification does not automatically adopt a candidate; retain every failed AA cell and every unfavorable AB metric.',
            'The packed-study KV control seeds all TS cohorts before GET. It measures a KV request on a TS-populated service, not a completely unused TS capability.',
            'Full-feature Memory TCP only; no Native/EmbeddedCommands throughput, persistence reopen/power-loss, or peak/open-loop/concurrency claim.',
            'All timed replies are compared by the pinned Rust driver; the artifact retains the expected response and counters, not every individual timed response.',
            'Final post-window public checks and large-LATEST counterexamples are controller receipts; their complete post-window raw byte stream is not retained.',
            'DUMP receipts retain size/hash but not DUMP bodies. No independent rehash of absent bodies is claimed.',
            'Shared-target rlib bodies may have been overwritten by later builds; copied executables are rehashed, library hash statements are receipt associations only.',
            'Compiler-artifact records and build commands bind feature/profile claims to executable hashes; ELF machine code alone does not disclose the complete Rust feature union.',
            'CPU uses process counters; RSS/PSS are aggregate before/after snapshots, not allocation attribution. VmHWM is process-lifetime peak.',
            'Wire captures count application bytes and negotiation connections, excluding IP/TCP overhead and retransmissions. Byte observations are separate from timed windows.',
            'Logical CPU affinity and sequential controller receipts do not prove physical-core exclusivity or absence of unrelated host work.',
            'The fixture checks finite f64 bits, large exact integer timestamps, regular/irregular and short cohorts; nonfinite payload correctness remains separate codec tests.',
        ])
        self.builds, self.oracles, self.snapshots, self.transports = {}, {}, [], []

    def ck(self, condition, message):
        self.report['checks'] += 1
        if not condition:
            self.report['errors'].append(message)
        return bool(condition)

    def section(self, name, fn):
        try:
            return fn()
        except Exception as exc:
            self.report['errors'].append(f'{name}: {type(exc).__name__}: {exc}')
            self.report.setdefault('exceptions', []).append(dict(section=name, traceback=traceback.format_exc()))

    def path(self, recorded):
        p = Path(recorded)
        if not p.is_absolute():
            return self.root / p
        return self.root / p.relative_to(self.original)

    def receipt(self, record, label):
        p = self.path(record['path'])
        self.ck(p.is_file(), f'{label}: missing {p}')
        if p.is_file():
            self.ck(sha(p) == record['sha256'], f'{label}: hash mismatch')
            if 'bytes' in record:
                self.ck(p.stat().st_size == record['bytes'], f'{label}: size mismatch')
        return p

    def git(self, repo, *args):
        env = dict(os.environ, GIT_NO_LAZY_FETCH='1', GIT_OPTIONAL_LOCKS='0')
        return subprocess.check_output(['git', '-C', str(repo), *args], env=env, timeout=30, stderr=subprocess.PIPE)

    def frames(self, raw):
        reader = self.wire.Connection.__new__(self.wire.Connection)
        reader.reader = io.BytesIO(raw)
        result = []
        while reader.reader.tell() < len(raw):
            result.append(reader.read())
        return result

    def reply(self, path):
        nodes = self.frames(Path(path).read_bytes())
        self.ck(len(nodes) == 1, f'{path}: expected one RESP reply')
        return nodes[0]

    def requests(self, raw):
        frames = self.frames(raw)
        self.ck(all(n[0] == '*' and n[1] for n in frames), 'request trace contains non-array/empty command')
        return [[token(word) for word in node[1]] for node in frames]

    def harness(self):
        receipt = load(self.root / 'harness-manifest.json')
        self.ck(sha(self.root / 'harness-manifest.json') == HARNESS_RECEIPT_SHA, 'original frozen harness receipt changed')
        for name, digest in CRITICAL_HARNESS.items():
            self.ck(sha(self.root / 'harness' / name) == digest, f'harness differs from audited 713a2bc: {name}')
        for name, data in receipt.items():
            self.ck(sha(self.root / 'harness' / name) == data['sha256'], f'harness hash: {name}')
            self.ck((self.root / 'harness' / name).stat().st_size == data['bytes'], f'harness size: {name}')
        path = self.root / 'harness' / NATIVE / 'contract.json'
        self.contract = load(path)
        self.ck(sha(path) == CONTRACT_SHA, 'frozen contract hash differs from audited 713a2bc')
        self.ck(self.top['contract'] == self.contract and self.top['contract_sha256'] == CONTRACT_SHA, 'root contract mismatch')
        self.ck([self.contract[k] for k in ('baseline_commit', 'candidate_commit', 'legacy_peer_commit')] == [BASE, CANDIDATE, LEGACY], 'contract source pins')
        path = self.root / 'harness/tools/redis_compat/wire.py'
        if not self.ck(sha(path) == WIRE_SHA, 'inherited RESP reader hash'):
            raise ValueError('refuse to import an unpinned RESP reader')
        spec = importlib.util.spec_from_file_location('packed_review_resp_only', path)
        self.wire = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(self.wire)
        self.ck(sha(self.root / 'harness' / NATIVE / 'driver.rs') == DRIVER_SHA, 'native wire driver source hash')
        self.report['provenance'] = dict(contract_sha256=CONTRACT_SHA, harness_manifest_sha256=sha(self.root / 'harness-manifest.json'),
                                         resp_parser_sha256=WIRE_SHA, root_result_sha256=sha(self.root / 'result.json'),
                                         verifier_sha256=sha(__file__))

    def commands(self):
        intervals, build_ends, study_starts = [], [], []
        for directory in sorted((self.root / 'commands').iterdir()):
            a, b = load(directory / 'command.json'), load(directory / 'result.json')
            label = directory.name
            self.ck(b.get('complete') is True and b.get('returncode') == 0 and 'error' not in b, f'{label}: failed/incomplete command retained')
            for key in ('argv', 'cwd', 'started', 'timeout_seconds'):
                self.ck(a[key] == b[key], f'{label}: original command changed: {key}')
            for stream in ('stdout', 'stderr'):
                self.receipt(b[stream], f'{label}/{stream}')
            start = datetime.datetime.fromisoformat(b['started']).timestamp()
            end = datetime.datetime.fromisoformat(b['finished']).timestamp()
            self.ck(end >= start and b['elapsed_seconds'] >= 0, f'{label}: inverted command time')
            intervals.append((label, start, end))
            if 'build-' in label:
                build_ends.append(end)
            if 'actual-legacy-' in label or 'paired-native-ts-' in label:
                study_starts.append(start)
            if 'original-source-manifest-' in label:
                gate = load(directory / 'stdout')
                role = label.split('original-source-manifest-', 1)[1]
                entries = load(self.root / 'source-evidence' / role / 'source-manifest.json')['files']
                self.ck(gate == {'passed': True, 'files': len(entries), 'failures': []}, f'{label}: original source gate failed/incomplete')
        self.ck(all(a[2] <= b[1] for a, b in zip(intervals, intervals[1:])), 'controller command execution overlaps')
        self.ck(bool(build_ends and study_starts) and max(build_ends) <= min(study_starts), 'a build overlaps/follows study execution')
        self.report['controller_commands'] = dict(count=len(intervals), all_serial=all(a[2] <= b[1] for a, b in zip(intervals, intervals[1:])),
                                                   builds_finished_before_study=bool(build_ends and study_starts) and max(build_ends) <= min(study_starts))

    def build(self, role, pin):
        rec = self.top['builds'][role]
        path = self.path(rec['manifest'])
        self.ck(sha(path) == rec['sha256'], f'{role}: unchanged raw manifest hash')
        m = load(path)
        self.builds[role] = m
        self.ck(m['complete'] and m['source']['head'] == pin, f'{role}: build complete/source pin')
        self.ck(m['source']['diff_sha256'] == EMPTY_SHA and not m['source']['untracked'], f'{role}: dirty build source')
        self.ck(m['profile'] == PROFILE, f'{role}: wrong build profile')
        self.ck(m['rustc'].startswith('rustc 1.100.0 ') and 'host: x86_64-unknown-linux-gnu\n' in m['rustc'], f'{role}: compiler/host')
        self.ck(m['cargo'].startswith('cargo 1.100.0 '), f'{role}: Cargo version')
        env = m['environment']
        for key, value in {'CARGO_PROFILE_RELEASE_OPT_LEVEL': '3', 'CARGO_PROFILE_RELEASE_LTO': 'off',
                           'CARGO_PROFILE_RELEASE_DEBUG': '0', 'CARGO_PROFILE_RELEASE_CODEGEN_UNITS': '128',
                           'CARGO_INCREMENTAL': '0', 'CARGO_BUILD_JOBS': '2'}.items():
            self.ck(env.get(key) == value, f'{role}: {key}')
        self.ck(not any(env.get(k) for k in ('RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS', 'RUSTC_WRAPPER', 'RUSTC_WORKSPACE_WRAPPER', 'RUSTC_BOOTSTRAP')), f'{role}: uncontrolled compiler override')
        cargo = []
        for line in (path.parent / 'cargo.jsonl').read_text().splitlines():
            try:
                obj = json.loads(line)
            except ValueError:
                continue
            if obj.get('reason') == 'compiler-artifact':
                cargo.append(obj)
        self.ck(cargo == m['artifacts'], f'{role}: raw Cargo compiler artifacts differ from manifest')
        sets = {}
        for name, wanted in [('nazo_state', CORE), ('nazo_state_server', SERVICE), ('nazo-state-server', SERVICE)]:
            if role == 'off-peer':
                wanted = CORE - {'timeseries'} if name == 'nazo_state' else {'sentinel', 'vector', 'probabilistic'}
            items = [a for a in cargo if a['target']['name'] == name]
            self.ck(bool(items), f'{role}: missing {name} artifact')
            for a in items:
                self.ck(set(a['features']) == wanted, f'{role}/{name}: actual features')
                p = a['profile']
                self.ck(p['opt_level'] == '3' and p['debuginfo'] == 0 and not p['debug_assertions'] and not p['test'], f'{role}/{name}: actual profile')
                self.ck(a['fresh'] is False, f'{role}/{name}: first-party cache reused')
            sets[name] = sorted(wanted)
        binaries = {}
        for name, binary in m['binaries'].items():
            p = self.receipt(binary, f'{role}/{name}')
            with p.open('rb') as f:
                header = f.read(64)
            self.ck(header[:6] == b'\x7fELF\x02\x01' and struct.unpack_from('<H', header, 18)[0] == 62, f'{role}/{name}: not x86_64 ELF64')
            binaries[name] = dict(sha256=binary['sha256'], bytes=p.stat().st_size)
        if role == 'off-peer':
            self.ck(m['not_performance'] is True, 'off peer classified as performance')
        else:
            self.ck(set(m['binaries']) == {'native-driver', 'commands-driver', 'wire-driver', 'server'}, f'{role}: missing full-feature drivers')
            self.ck(not m['native_only'] and m['reused_cargo_json'] is None, f'{role}: reduced/reused build')
            self.ck(m['driver_source_sha256'] == SHARED_DRIVER_SHA, f'{role}: shared full-feature driver hash')
            self.ck((path.parent / 'source.patch').read_bytes() == b'', f'{role}: source patch not empty')
            relocation = self.top['relocations'][role]
            self.ck(m['repository'] == relocation['original_build_repository'], f'{role}: raw build repository rewritten')
            repo = self.path(relocation['validation_source'])
            self.ck(self.git(repo, 'rev-parse', 'HEAD').decode().strip() == pin, f'{role}: relocated HEAD')
            self.ck(self.git(repo, 'rev-parse', 'HEAD^{tree}').decode().strip() == m['source']['tree'], f'{role}: relocated tree')
            self.ck(not self.git(repo, 'diff', '--binary', 'HEAD') and not self.git(repo, 'ls-files', '--others', '--exclude-standard'), f'{role}: relocated source changed')
            original = repo / SOURCE_MANIFEST
            copy = self.root / 'source-evidence' / role / 'source-manifest.json'
            committed = self.git(repo, 'show', f'{pin}:{SOURCE_MANIFEST}')
            self.ck(original.read_bytes() == committed == copy.read_bytes(), f'{role}: original complete source manifest changed')
            self.ck(sha(copy) == rec['original_source_manifest_sha256'], f'{role}: original source hash')
            entries = load(copy)['files']
            for name, data in entries.items():
                f = repo / name
                self.ck(f.is_file() and sha(f) == data['sha256'] and f.stat().st_size == data['bytes'], f'{role}: manifest source entry {name}')
            self.ck(sha(repo / 'Cargo.lock') == rec['cargo_lock_sha256'], f'{role}: Cargo.lock association')
            tracked = self.git(repo, 'ls-files', '-z').decode().split('\0')
            for name in filter(None, tracked):
                p = Path(name)
                if p.name in ('Cargo.toml', 'Cargo.lock', 'rust-toolchain', 'rust-toolchain.toml') or ('.cargo' in p.parts and p.name in ('config', 'config.toml')):
                    copy = self.root / 'source-evidence' / role / 'cargo-metadata' / p
                    self.ck(copy.read_bytes() == (repo / p).read_bytes(), f'{role}: retained Cargo metadata {name}')
        self.report['builds'][role] = dict(pin=pin, manifest_sha256=rec['sha256'], artifacts=len(cargo), features=sets, copied_elfs=binaries)

    def build_crosschecks(self):
        a, b = self.builds['baseline'], self.builds['candidate']
        self.ck(a['repository'] == b['repository'], 'causal build path differs')
        for k in ('profile', 'rustc', 'cargo', 'driver_source_sha256'):
            self.ck(a[k] == b[k], f'causal build {k} differs')
        self.ck(self.top['builds']['baseline']['cargo_lock_sha256'] == self.top['builds']['candidate']['cargo_lock_sha256'], 'causal dependency lock differs')
        self.ck(self.builds['off-peer']['source'] == b['source'], 'TS-off peer was not exact candidate source')
        self.driver = load(self.root / 'wire-build/manifest.json')
        self.ck(self.driver['complete'] and self.driver['source_sha256'] == DRIVER_SHA, 'common wire driver source/complete')
        self.ck(self.driver['rustc'] == b['rustc'], 'common wire compiler differs')
        self.receipt(self.driver['binary'], 'common wire binary')
        for flag in ('opt-level=3', 'lto=off', 'debuginfo=0', 'codegen-units=1'):
            self.ck(flag in self.driver['command'], f'common wire flag {flag}')

    def trace(self, detail, db=None):
        request = self.path(detail['request_file'])
        response = self.path(detail['response_file'])
        for name, path in [('request', request), ('response', response)]:
            self.ck(sha(path) == detail[name + '_sha256'] and path.stat().st_size == detail[name + '_bytes'], f'{path}: trace hash/length')
        commands = self.requests(request.read_bytes())
        names = [cmd[0].decode('ascii') for cmd in commands]
        self.ck(names == detail.get('command_names', detail.get('commands')), f'{request}: decoded command names differ')
        self.ck(detail['completed_at_ns'] >= detail['accepted_at_ns'], f'{request}: connection time inverted')
        self.ck(detail.get('error') is None, f'{request}: proxy error retained')
        if 'command_argv_hex' in detail:
            self.ck([[w.hex() for w in cmd] for cmd in commands] == detail['command_argv_hex'], f'{request}: decoded argv differ')
        if db is not None:
            self.ck(commands[0] == [b'SELECT', str(db).encode()], f'{request}: SELECT not first')
            reader = self.wire.Connection.__new__(self.wire.Connection)
            reader.reader = io.BytesIO(response.read_bytes())
            self.ck(reader.read() == ['+', 'OK'] == detail['first_response'], f'{response}: SELECT outside transaction failed')
        if 'MULTI' in names:
            self.ck(names.count('MULTI') == names.count('EXEC') == 1 and names.index('MULTI') < names.index('EXEC'), f'{request}: transaction framing')
        return commands

    def response_encoding(self, detail, expected_marker=None):
        path = self.path(detail['response_file'])
        observed = dict(response_file=str(path.relative_to(self.root)), response_sha256=detail['response_sha256'],
                        protocol_markers=[], packed_sample_containers=0, parse_status='complete')
        try:
            nodes = self.frames(path.read_bytes())
            def walk(node):
                if node[0] != '*' or not isinstance(node[1], list):
                    return
                fields = node[1]
                if len(fields) == 2 and fields[0][0] == '$':
                    first = token(fields[0])
                    if first in (b'nazo-ts:1', b'nazo-ts:2'):
                        observed['protocol_markers'].append(first.decode())
                    if first == b'dxr1' and fields[1][0] == '$':
                        observed['packed_sample_containers'] += 1
                for child in fields:
                    walk(child)
            for node in nodes:
                walk(node)
        except (EOFError, ValueError) as exc:
            observed.update(parse_status='partial-rejected-connection', parse_error=str(exc))
        if expected_marker is not None:
            self.ck(observed['parse_status'] == 'complete' and observed['protocol_markers'] == [expected_marker], f'{path}: actual successful native response marker')
        self.transports.append(observed)
        return observed

    def server(self, directory, build, affinity=None):
        receipt = load(directory / 'server-command.json')
        self.ck(receipt['argv'] == [build['binaries']['server']['path'], '127.0.0.1:0', '32'], f'{directory}: actual server selection/admission')
        self.ck(receipt['mode'] == 'memory' and receipt['connection_limit'] == 32, f'{directory}: service mode')
        if affinity is not None:
            self.ck(receipt['affinity_cpus'] == sorted(affinity), f'{directory}: CPU affinity')

    def sample_receipts(self, path, indices, points):
        rows = load(path)
        expected = {f'g:{c}:{i}' for i in indices for c in ('regular', 'large', 'short', 'irregular')}
        self.ck(len(rows) == len(expected) and {r['key'] for r in rows} == expected, f'{path}: sample cohort coverage')
        for r in rows:
            _, cohort, index = r['key'].split(':')
            values = point_rows(cohort, int(index), points)
            raw = b''.join(struct.pack('<Qd', t, v) for t, v in values)
            self.ck(r['cohort'] == cohort and r['points'] == len(values) and r['native_sample_payload_bytes'] == len(raw), f'{path}/{r["key"]}: sample dimensions')
            self.ck(hashlib.sha256(raw).hexdigest() == r['exact_timestamp_float_bits_sha256'], f'{path}/{r["key"]}: deterministic sample hash')
            self.ck(r['dump_bytes'] > 0 and len(r['dump_sha256']) == 64, f'{path}/{r["key"]}: missing DUMP receipt')

    def exact_points(self, nodes, expected, label):
        self.ck(nodes[0] == '*' and len(nodes[1]) == len(expected), f'{label}: sample count')
        for row, (stamp, value) in zip(nodes[1], expected):
            self.ck(row[0] == '*' and len(row[1]) == 2 and row[1][0] == [':', str(stamp)] and
                    struct.pack('<d', float(token(row[1][1]))) == struct.pack('<d', value), f'{label}: timestamp/f64 bits mismatch at {stamp}')

    def raw_oracle(self, name, reply, points=1024, indices=range(4)):
        self.ck(reply[0] not in ('-', '!'), f'{name}: error oracle')
        if name == 'kv-get':
            self.ck(reply == ['$', b'native-ts-ordinary-kv-control'.hex()], 'KV oracle payload')
        elif name == 'ts-range-local':
            self.exact_points(reply, point_rows('regular', 0, points), name)
        elif name in ('mrange-regular', 'mrange-large-regular', 'mrange-short-raw', 'mrange-large-irregular'):
            cohort = {'mrange-regular': 'regular', 'mrange-large-regular': 'large', 'mrange-short-raw': 'short', 'mrange-large-irregular': 'irregular'}[name]
            series = {token(row[1][0]).decode(): row[1][2] for row in reply[1]}
            self.ck(len(reply[1]) == len(list(indices)) and set(series) == {f'g:{cohort}:{i}' for i in indices}, f'{name}: series coverage')
            for i in indices:
                self.exact_points(series[f'g:{cohort}:{i}'], point_rows(cohort, i, points), f'{name}/{i}')
        elif name == 'queryindex':
            self.ck(sorted(token(k).decode() for k in reply[1]) == sorted(f'g:regular:{i}' for i in indices), 'QUERYINDEX exact fixture keys')
        elif name in ('mget', 'mrange-aggregate', 'mrange-latest', 'mrevrange-count'):
            cohort = 'rollup' if name == 'mrange-latest' else 'regular'
            series = {token(row[1][0]).decode(): row[1] for row in reply[1]}
            self.ck(len(reply[1]) == len(list(indices)) and set(series) == {f'g:{cohort}:{i}' for i in indices}, f'{name}: exact keyed fixture coverage')
            for i in indices:
                value = (i + 1) * 1.25
                data = series[f'g:{cohort}:{i}']
                if name == 'mget':
                    self.exact_points(['*', [data[2]]], [(NORMAL_T + (points - 1) * 1000, value)], f'{name}/{i}')
                    labels = {token(p[1][0]).decode(): token(p[1][1]).decode() for p in data[1][1]}
                    self.ck(labels == {'kind': 'regular', 'rack': str(i)}, f'{name}/{i}: WITHLABELS exact fixture')
                elif name == 'mrange-latest':
                    self.exact_points(data[2], [(NORMAL_T, 36.0)], f'{name}/{i}')
                elif name == 'mrevrange-count':
                    self.exact_points(data[2], list(reversed(point_rows('regular', i, points)))[:2], f'{name}/{i}')
                else:
                    expected = [(NORMAL_T + offset * 1000, min(64, points - offset) * value) for offset in range(0, points, 64)]
                    self.exact_points(data[2], expected, f'{name}/{i}')
        elif name in ('querylabels-labels', 'querylabels-values'):
            expected = ['kind', 'rack'] if name == 'querylabels-labels' else sorted(str(i) for i in indices)
            self.ck(sorted(token(v).decode() for v in reply[1]) == expected, f'{name}: exact fixture labels')

    def compatibility(self):
        root = self.root / 'compatibility'
        report = load(root / 'result.json')
        self.ck(report['complete'] and report['not_performance'] and report['database'] == 7 and report['points'] == 17, 'compatibility completion/scope')
        self.ck(report['completed_scenarios'] == ['v1', 'legacy', 'off'], 'compatibility scenario coverage')
        for k, role in [('baseline', 'baseline'), ('candidate', 'candidate'), ('legacy', 'legacy'), ('off', 'off-peer')]:
            self.ck(report['manifests'][k] == self.builds[role], f'compatibility {role} manifest association')
        extra = {
            'mrevrange-count': ['TS.MREVRANGE', '-', '+', 'COUNT', 2, 'FILTER', 'kind=regular'],
            'querylabels-labels': ['TS.QUERYLABELS', 'LABELS', 'FILTER', 'kind=regular'],
            'querylabels-values': ['TS.QUERYLABELS', 'VALUES', 'rack', 'FILTER', 'kind=regular'],
            'large-latest-mget': ['TS.MGET', 'LATEST', 'FILTER', 'kind=counter'],
            'large-latest-mrange': ['TS.MRANGE', '-', '+', 'LATEST', 'FILTER', 'kind=counter']}
        full = {k: v for k, v in CASES.items() if k not in LOCAL} | extra
        collected, connections, expected_errors = [], 0, []
        for kind, peer in [('v1', 'baseline'), ('legacy', 'legacy'), ('off', 'off-peer')]:
            self.server(root / kind / 'coordinator', self.builds['candidate'])
            self.server(root / kind / 'peer', self.builds[peer])
            if kind != 'off':
                self.sample_receipts(root / kind / 'exact-samples.json', [1], 17)
            cases = full if kind != 'off' else {k: CASES[k] for k in ('queryindex', 'mget')}
            found = {p.parent.name for p in (root / kind).glob('*/observation.json')}
            self.ck(found == set(cases), f'{kind}: exact compatibility case set')
            for name, command in cases.items():
                directory = root / kind / name
                row = load(directory / 'observation.json')
                collected.append(row)
                self.ck(row['passed'] and row['not_performance'] and not row['request_error'] and not row['transport_error'], f'{kind}/{name}: failed probe')
                self.ck(row['command'] == command and (directory / 'public.request.bin').read_bytes() == argv_wire(command), f'{kind}/{name}: actual public request')
                actual = self.reply(directory / 'public.response.bin')
                self.ck(actual == row['response'] and sha(directory / 'public.response.bin') == row['public_response_sha256'], f'{kind}/{name}: actual public response')
                decoded = [self.trace(d, db=7) for d in row['connections']]
                connections += len(decoded)
                versions = [[cmd[1] for cmd in req if cmd[0] == b'TS._LOCAL'] for req in decoded]
                for index, detail in enumerate(row['connections']):
                    marker = 'nazo-ts:1' if kind == 'v1' and index == len(decoded) - 1 else None
                    self.response_encoding(detail, marker)
                self.ck(len(decoded) == (1 if kind == 'off' else 2) and versions[0] == [b'2'], f'{kind}/{name}: rejected/terminal v2 connection')
                self.ck(all(cmd[0] not in (b'EVAL_RO', b'EVAL') for cmd in decoded[0]), f'{kind}/{name}: unexpected initial Lua')
                if kind == 'off':
                    self.ck(actual[0] == '-' and actual[1].startswith('NAZOTS_DISABLED ') and row['legacy_retry'] is False and row['terminal_disabled_error'], f'{kind}/{name}: terminal disabled result')
                    expected_errors.append(f'{kind}/{name}: {actual[1]}')
                else:
                    self.ck(row['fresh_fallback_connection'] is True, f'{kind}/{name}: fresh fallback receipt')
                    # Distinct observed accept events prove separate sockets;
                    # endpoint uniqueness is not required (ports can be reused).
                    self.ck(row['connections'][0]['accepted_at_ns'] < row['connections'][1]['accepted_at_ns'], f'{kind}/{name}: separate fallback accept event')
                    fallback = [cmd[0] for cmd in decoded[1]]
                    self.ck((versions[1] == [b'1'] and b'EVAL_RO' not in fallback) if kind == 'v1' else (b'EVAL_RO' in fallback and not versions[1]), f'{kind}/{name}: actual fallback protocol')
                    oracle = self.reply(directory / 'oracle.response.bin')
                    self.ck(sha(directory / 'oracle.response.bin') == row['oracle_sha256'], f'{kind}/{name}: standalone oracle hash')
                    if 'standalone_peer_response' in row:
                        self.ck(row['standalone_peer_response'] == oracle, f'{kind}/{name}: archived standalone counterexample association')
                    if kind == 'legacy' and name.startswith('large-latest-'):
                        self.ck(actual[0] == '-' and 'requires native protocol for exact LATEST compaction state' in actual[1] and row['explicit_unrepresentable_error'], f'{kind}/{name}: explicit unrepresentable LATEST')
                        expected_errors.append(f'{kind}/{name}: {actual[1]}')
                    else:
                        self.ck(canonical(command, actual) == canonical(command, oracle), f'{kind}/{name}: actual != standalone')
                        self.raw_oracle(name, oracle, 17, [1])
        as_set = lambda rows: collections.Counter(json.dumps(x, sort_keys=True) for x in rows)
        self.ck(len(collected) == 28 and as_set(collected) == as_set(report['observations']), '28 compatibility observations do not match raw case files')
        self.report['compatibility'] = dict(cases=len(collected), actual_connections=connections, expected_errors=expected_errors,
                                            report_sha256=sha(root / 'result.json'), database=7)

    def byte_audit(self, directory, role, kind, expected_names):
        transport = load(directory / 'bytes/transport.json')
        self.ck(set(transport) == set(expected_names), f'{directory}: byte audit workload coverage')
        for name, repeats in transport.items():
            self.ck([r['repeat'] for r in repeats] == [0, 1, 2], f'{directory}/{name}: three independent byte controls')
            for r in repeats:
                decoded = [self.trace(d) for d in r['connections_detail']]
                versions = []
                for commands, detail in zip(decoded, r['connections_detail']):
                    native = [cmd for cmd in commands if cmd[0] == b'TS._LOCAL']
                    self.ck(len(native) == 1 and not any(cmd[0] in (b'EVAL_RO', b'EVAL') for cmd in commands), f'{directory}/{name}: native transport request')
                    v = native[0][1].decode()
                    self.ck(v == detail['protocol_version'], f'{directory}/{name}: recorded version differs')
                    versions.append(v)
                want = ['1'] if role == 'baseline' else (['2', '1'] if kind == 'mixed-v1' else ['2'])
                self.ck(versions == want == r['protocol_versions'], f'{directory}/{name}: real negotiation differs')
                for index, detail in enumerate(r['connections_detail']):
                    self.response_encoding(detail, 'nazo-ts:' + versions[index] if index == len(versions) - 1 else None)
                self.ck(r['connections'] == len(decoded), f'{directory}/{name}: connection count')
                for direction in ('request', 'response'):
                    self.ck(r[direction + '_bytes'] == sum(d[direction + '_bytes'] for d in r['connections_detail']), f'{directory}/{name}: aggregate {direction} bytes')
                self.ck(r['client_response_bytes'] == (directory / f'sharded-oracle-{name}.bin').stat().st_size, f'{directory}/{name}: client response bytes')
        return transport

    def timed_row(self, row, directory, metadata):
        name, n, seconds = row['workload'], row['requests'], row['seconds']
        stored = load(directory / name / 'result.json')
        self.ck(all(row.get(k) == v for k, v in stored.items()), f'{directory}/{name}: raw line/result changed')
        self.ck(isinstance(n, int) and 0 < n <= 1000000 and numeric(seconds) and seconds > 0, f'{directory}/{name}: counts/duration')
        request, oracle = directory / name / 'request.bin', directory / name / 'oracle.bin'
        self.ck(request.read_bytes() == argv_wire(CASES[name]) and row['command'] == CASES[name], f'{directory}/{name}: actual command')
        self.ck(sha(request) == row['request_sha256'] and sha(oracle) == row['response_sha256'], f'{directory}/{name}: request/oracle hash')
        source_oracle = directory / (f'local-oracle-{name}.bin' if name in LOCAL else f'sharded-oracle-{name}.bin')
        self.ck(oracle.read_bytes() == source_oracle.read_bytes(), f'{directory}/{name}: timed oracle differs')
        cmd = row['command_line']
        ms = 1000 if row['phase'] == 'AA' else 1500
        self.ck(len(cmd) == 11 and cmd[0] == self.driver['binary']['path'] and cmd[4:9] == list(map(str, [ms, 200, 15000, 1000, 1000000])) and cmd[10] == '5000', f'{directory}/{name}: common actual driver/options')
        self.ck(self.path(cmd[2]) == request and self.path(cmd[3]) == oracle and self.path(cmd[9]) == directory / name / 'histogram.txt', f'{directory}/{name}: actual driver file arguments')
        self.ck(close(row['requests_per_second'], n / seconds), f'{directory}/{name}: throughput arithmetic')
        self.ck(row['verified_responses'] == n and row['final_response_verified'] is True and row['debug_assertions'] is False and row['warmup_requests'] >= 1, f'{directory}/{name}: timed exact-response receipts')
        checksum = 0xcbf29ce484222325
        for byte in oracle.read_bytes():
            checksum = ((checksum ^ byte) * 0x100000001b3) & ((1 << 64) - 1)
        self.ck(row['response_checksum_fnv1a64'] == f'{checksum:016x}', f'{directory}/{name}: final response checksum')
        for what, path in [('request', request), ('response', oracle)]:
            self.ck(row[what + '_bytes_per_op'] == path.stat().st_size and row[what + '_bytes'] == n * path.stat().st_size, f'{directory}/{name}: public {what} byte arithmetic')
        self.ck(row['minimum_samples_met'] == (n >= 1000) and row['time_target_met'] == (seconds >= ms / 1000), f'{directory}/{name}: sample/time validity flags')
        histpath = directory / name / 'histogram.txt'
        histogram = [tuple(map(int, line.split())) for line in histpath.read_text().splitlines()]
        self.ck(all(len(x) == 2 and x[0] > 0 and x[1] > 0 for x in histogram) and
                all(x[0] < y[0] for x, y in zip(histogram, histogram[1:])) and sum(x[1] for x in histogram) == n, f'{directory}/{name}: full unique histogram counts')
        for pct in (50, 99):
            target, count, answer = (n * pct + 99) // 100, 0, None
            for upper, freq in histogram:
                count += freq
                if count >= target:
                    answer = upper / 1000
                    break
            self.ck(close(row[f'p{pct}_us'], answer), f'{directory}/{name}: independent p{pct} from histogram')
        processes = {'coordinator', 'client'} | ({'peer'} if name not in LOCAL else set())
        self.ck(set(row['before']) == set(row['after']) == set(row['cpu_ns_by_process']) == processes, f'{directory}/{name}: all service/client processes present')
        self.ck(row['active_services'] == len(processes) - 1, f'{directory}/{name}: service count')
        for process in processes:
            before, after = row['before'][process], row['after'][process]
            self.ck(before['pid'] == after['pid'] and before['pid'] > 0, f'{directory}/{name}/{process}: process identity')
            self.ck(before['sample_begin_ns'] <= before['sample_end_ns'] <= row['release_ns'] < row['measured_barrier_ns'] <= after['sample_begin_ns'] <= after['sample_end_ns'], f'{directory}/{name}/{process}: exact sampling barriers')
            cpu = after['cpu_ns'] - before['cpu_ns']
            self.ck(cpu >= 0 and cpu == row['cpu_ns_by_process'][process], f'{directory}/{name}/{process}: CPU delta')
            for sample in (before, after):
                self.ck(all(numeric(sample[k]) and sample[k] >= 0 for k in ('cpu_ns', 'rss_kib', 'peak_rss_kib', 'pss_kib')), f'{directory}/{name}/{process}: resource counters')
            row[process + '_cpu_ns_per_op'] = cpu / n
            row[process + '_rss_kib'] = after['rss_kib']
            row[process + '_pss_kib'] = after['pss_kib']
        for metric in ('rss_kib', 'pss_kib'):
            self.ck(row['service_' + metric] == sum(row['after'][p][metric] for p in processes - {'client'}), f'{directory}/{name}: service {metric} total')
        service_cpu = sum(row['cpu_ns_by_process'][p] for p in processes - {'client'}) / n
        self.ck(close(row['service_cpu_ns_per_op'], service_cpu) and close(stored['client_cpu_ns_per_op'], row['cpu_ns_by_process']['client'] / n), f'{directory}/{name}: aggregate CPU arithmetic')
        row['total_cpu_ns_per_op'] = service_cpu + row['client_cpu_ns_per_op']
        self.ck(close(row['barrier_wall_seconds'], (row['measured_barrier_ns'] - row['release_ns']) / 1e9) and row['barrier_wall_seconds'] >= seconds, f'{directory}/{name}: barrier wall timing')
        self.snapshots.append(dict(panel=metadata['arguments']['panel_kind'], phase=row['phase'], block=row['block'], label=row['label'], workload=name,
                                   raw_result=str((directory / name / 'result.json').relative_to(self.root)), histogram_sha256=sha(histpath),
                                   before=row['before'], after=row['after']))

    def pairs(self, rows, phase, name):
        labels = ('baseline_a', 'baseline_b') if phase == 'AA' else ('baseline', 'candidate')
        pairs = []
        for block in range(4):
            group = [r for r in rows if r['phase'] == phase and r['workload'] == name and r['block'] == block]
            found = {r['label']: r for r in group}
            if len(group) != 2 or set(found) != set(labels):
                pairs.append(dict(block=block, valid=False, reason='missing or duplicate fixed pair', observed_labels=[r['label'] for r in group]))
                continue
            before, after = [found[k] for k in labels]
            metrics = [k for k in (*AA_BOUNDS, *EXTRA_METRICS) if k in before and k in after]
            ratios = {k: ratio(after[k], before[k]) for k in metrics}
            valid = all(r['minimum_samples_met'] and r['time_target_met'] and r['requests'] >= 1000 for r in group) and all(ratios[k] is not None for k in AA_BOUNDS)
            pairs.append(dict(block=block, valid=valid, ratios=ratios, samples={k: found[k]['requests'] for k in labels},
                              denominator={k: before[k] for k in metrics}, numerator={k: after[k] for k in metrics}))
        keys = sorted({k for p in pairs for k in p.get('ratios', {})})
        medians = {k: median([p.get('ratios', {}).get(k) for p in pairs]) for k in keys}
        return dict(pairs=pairs, valid=all(p['valid'] for p in pairs), paired_medians=medians,
                    absolute_medians={label: {k: median([p.get(side, {}).get(k) for p in pairs]) for k in keys}
                                      for label, side in zip(labels, ('denominator', 'numerator'))})

    def panel(self, kind):
        root = self.root / ('panel-' + kind)
        metadata = load(root / 'metadata.json')
        workloads = self.contract['panels'][kind]['workloads']
        self.ck(metadata['schema'] == 'pr158.native-ts.packed-tcp-panel.v1' and metadata['complete'] and not metadata['not_performance'], f'{kind}: completion/schema')
        self.ck(metadata['contract'] == self.contract and metadata['contract_sha256'] == CONTRACT_SHA, f'{kind}: original contract')
        self.ck(metadata['manifests'] == {k: self.builds[k] for k in ('baseline', 'candidate')} and metadata['driver_manifest'] == self.driver, f'{kind}: actual build/driver associations')
        self.ck(metadata['peer_manifest'] == (self.builds['baseline'] if kind == 'mixed-v1' else None), f'{kind}: exact fixed v1 peer')
        a = metadata['arguments']
        self.ck(a['workloads'] == workloads and a['series'] == 4 and a['points'] == 1024 and a['seed'] == 15807, f'{kind}: exact fixture/panel')
        for name, digest in metadata['harness_sha256'].items():
            self.ck(sha(self.root / 'harness' / NATIVE / name) == digest, f'{kind}: panel harness {name}')
        for name, digest in metadata['inherited_sha256'].items():
            self.ck(sha(self.root / 'harness' / name) == digest, f'{kind}: inherited source {name}')
        for role in ('baseline', 'candidate'):
            source = metadata['source_validation'][role]
            self.ck(source['build_manifest_modified'] is False and source['original_build_repository'] == self.builds[role]['repository'] and source['validation_source'] == self.top['relocations'][role]['validation_source'], f'{kind}/{role}: immutable source relocation association')
        masks = [set(a[k + '_cpus']) for k in ('coordinator', 'peer', 'client')]
        self.ck(all(masks) and all(not masks[i] & masks[j] for i in range(3) for j in range(i)), f'{kind}: three disjoint logical CPU masks')
        rng, plan = random.Random(15807), []
        for phase, block, labels in [('preflight', 0, ['baseline', 'candidate'])] + [
                (phase, block, labels[::-1] if block in (1, 2) else labels)
                for phase, labels in [('AA', ['baseline_a', 'baseline_b']), ('AB', ['baseline', 'candidate'])]
                for block in range(4)]:
            plan.append(dict(phase=phase, block=block, labels=labels, order=rng.sample(workloads, len(workloads))))
        self.ck(metadata['plan'] == plan, f'{kind}: deterministic original AB/BA plan')
        rows = [json.loads(line) for line in (root / 'runs.jsonl').read_text().splitlines() if line]
        self.ck(all(r['phase'] in ('AA', 'AB') and r['workload'] in workloads for r in rows), f'{kind}: unexpected timed row')
        by_suite = collections.defaultdict(list)
        for row in rows:
            key = f'{row["phase"]}-{row["block"]}-{row["label"]}'
            by_suite[key].append(row)
            self.section(f'{kind}/{key}/{row["workload"]}', lambda r=row, d=root / key: self.timed_row(r, d, metadata))
        aa, ab = {}, {}
        for name in workloads:
            result = self.pairs(rows, 'AA', name)
            failed = [k for k, (lo, hi) in AA_BOUNDS.items() if not numeric(result['paired_medians'].get(k)) or not lo <= result['paired_medians'][k] <= hi]
            result.update(passed=result['valid'] and not failed, failed_metrics=failed)
            aa[name] = result
            actual = metadata['aa_gates']['workloads'][name]
            self.ck(actual['passed'] == result['passed'] and actual['valid'] == result['valid'] and actual['failed_metrics'] == failed, f'{kind}/{name}: independent AA gate differs')
            for metric in AA_BOUNDS:
                x, y = actual['paired_medians'].get(metric), result['paired_medians'].get(metric)
                self.ck((x is None and y is None) or close(x, y), f'{kind}/{name}: independent AA {metric} median')
            if result['passed']:
                ab[name] = self.pairs(rows, 'AB', name)
        skipped = [name for name in workloads if not aa[name]['passed']]
        self.ck(metadata['skipped_ab_workloads'] == skipped and metadata['all_workloads_reached_ab'] == (not skipped), f'{kind}: failed-AA retention and AB gate')
        self.ck(load(root / 'aa-gates.json') == metadata['aa_gates'], f'{kind}: gate receipt was changed')
        expected_order, expected_dirs = [], []
        global_oracles = {}
        for item in plan:
            selected = [n for n in item['order'] if item['phase'] != 'AB' or aa[n]['passed']]
            if not selected:
                continue
            for label in item['labels']:
                key = f'{item["phase"]}-{item["block"]}-{label}'
                expected_dirs.append(key)
                directory = root / key
                role = 'baseline' if label.startswith('baseline') else 'candidate'
                self.server(directory / 'coordinator', self.builds[role], a['coordinator_cpus'])
                peer = 'baseline' if kind == 'mixed-v1' else role
                self.server(directory / 'peer', self.builds[peer], a['peer_cpus'])
                self.sample_receipts(directory / 'initial-samples.json', range(4), 1024)
                self.sample_receipts(directory / 'remote-samples.json', [1, 3], 1024)
                hashes = load(directory / 'local-oracle-hashes.json')
                self.ck(set(hashes) == set(workloads), f'{kind}/{key}: all local oracle receipts')
                for name in workloads:
                    path = directory / f'local-oracle-{name}.bin'
                    reply = self.reply(path)
                    self.raw_oracle(name, reply)
                    canon = canonical(CASES[name], reply)
                    self.ck(sha(path) == hashes[name]['raw_sha256'] and hashlib.sha256(json.dumps(canon, separators=(',', ':')).encode()).hexdigest() == hashes[name]['canonical_sha256'], f'{kind}/{key}/{name}: local oracle hashes')
                    global_oracles.setdefault(name, canon)
                    self.ck(canon == global_oracles[name], f'{kind}/{key}/{name}: cross-arm standalone semantics')
                remote_names = [n for n in selected if n not in LOCAL]
                for name in remote_names:
                    self.ck(canonical(CASES[name], self.reply(directory / f'sharded-oracle-{name}.bin')) == global_oracles[name], f'{kind}/{key}/{name}: sharded exact oracle')
                transport = self.byte_audit(directory, role, kind, remote_names)
                for row in by_suite.get(key, []):
                    name = row['workload']
                    self.ck(row['role'] == role, f'{kind}/{key}/{name}: role')
                    if name not in LOCAL:
                        self.ck(row['transport_audit'] == transport[name] and row['peer_source_commit'] == self.builds[peer]['source']['head'] and row['panel_kind'] == kind, f'{kind}/{key}/{name}: fixed peer/transport association')
                        for field, raw in [('shard_request_bytes_per_op', 'request_bytes'), ('shard_response_bytes_per_op', 'response_bytes'), ('shard_connections_per_op', 'connections')]:
                            self.ck(row[field] == median([r[raw] for r in transport[name]]), f'{kind}/{key}/{name}: three-repeat {field} median')
                counters = load(directory / 'large-latest-counterexample.json')
                self.ck(len(counters) == 2 and all(r['equal'] and canonical(r['command'], r['actual']) == canonical(r['command'], r['expected']) for r in counters), f'{kind}/{key}: exact LATEST counterexamples')
                if item['phase'] != 'preflight':
                    expected_order.extend((item['phase'], item['block'], label, n) for n in selected if n in LOCAL)
                    expected_order.extend((item['phase'], item['block'], label, n) for n in selected if n not in LOCAL)
        self.ck([(r['phase'], r['block'], r['label'], r['workload']) for r in rows] == expected_order, f'{kind}: complete raw schedule, no repeats/deletion')
        found_dirs = {p.name for p in root.iterdir() if p.is_dir()}
        self.ck(found_dirs == set(expected_dirs), f'{kind}: unexpected/missing suite directory')
        self.ck(all(a['after'][p]['sample_end_ns'] <= b['before'][q]['sample_begin_ns'] for a, b in zip(rows, rows[1:]) for p in a['after'] for q in b['before']), f'{kind}: overlapping timed process windows')
        original_summary = load(root / 'paired-summary.json')
        expected_summaries = []
        summary_metrics = [*AA_BOUNDS, 'response_bytes_per_op', 'shard_request_bytes_per_op', 'shard_response_bytes_per_op']
        for phase, groups, labels in [('AA', aa, ('baseline_a', 'baseline_b')), ('AB', ab, ('baseline', 'candidate'))]:
            for name, result in groups.items():
                for pair in result['pairs']:
                    expected_summaries.append((phase, name, pair['block']))
                    found = [r for r in original_summary if (r['phase'], r['workload'], r['block']) == (phase, name, pair['block'])]
                    if not self.ck(len(found) == 1, f'{kind}/{phase}/{name}/{pair["block"]}: original summary pair coverage'):
                        continue
                    entry = found[0]
                    self.ck(entry['complete_pair'] and entry['numerator'] == labels[1] and entry['denominator'] == labels[0], f'{kind}/{phase}/{name}: original pair orientation')
                    expected_ratios = {m: pair.get('ratios', {}).get(m) for m in summary_metrics if m in pair.get('ratios', {})}
                    self.ck(entry['ratios'] == expected_ratios and entry['samples'] == pair['samples'], f'{kind}/{phase}/{name}: raw-derived ratios/samples differ from original summary')
                    actual_pair = [r for r in rows if r['phase'] == phase and r['workload'] == name and r['block'] == pair['block']]
                    for flag, expected in [('minimum_samples_met', all(r['minimum_samples_met'] for r in actual_pair)),
                                           ('time_target_met', all(r['time_target_met'] for r in actual_pair)),
                                           ('p99_reportable', all(r['requests'] >= 1000 for r in actual_pair)),
                                           ('metric_ratios_valid', all(v is not None for v in expected_ratios.values()))]:
                        self.ck(entry[flag] == expected, f'{kind}/{phase}/{name}: original summary {flag}')
        self.ck(collections.Counter((r['phase'], r['workload'], r['block']) for r in original_summary) == collections.Counter(expected_summaries), f'{kind}: original summary no deletion/repetition')
        nonimprovements = []
        for name, result in ab.items():
            for metric, value in result['paired_medians'].items():
                if numeric(value) and ((metric == 'requests_per_second' and value < 1) or (metric != 'requests_per_second' and value > 1)):
                    nonimprovements.append(dict(workload=name, metric=metric, candidate_over_baseline=value,
                                                pair_ratios=[p.get('ratios', {}).get(metric) for p in result['pairs']]))
        self.report['panels'][kind] = dict(raw_rows=len(rows), aa_cells=len(aa), ab_cells=len(ab), skipped_ab_workloads=skipped,
            independent_aa=aa, independent_ab=ab, all_unfavorable_median_directions=nonimprovements,
            invalid_ab_cells=[n for n, p in ab.items() if not p['valid']], runs_sha256=sha(root / 'runs.jsonl'),
            metadata_sha256=sha(root / 'metadata.json'), note='Median of the four paired ratios, never ratio of pooled medians. Extra per-process metrics are derived directly from raw snapshots.')

    def run(self):
        self.top = load(self.root / 'result.json')
        self.report['input_complete'] = self.top.get('complete') is True
        self.report['input_failure'] = self.top.get('failure')
        failures = [self.root / prefix / 'failure.txt' for prefix in ('', 'compatibility', 'panel-full', 'panel-mixed-v1')]
        self.report['retained_failure_files'] = [dict(path=str(p.relative_to(self.root)), sha256=sha(p), bytes=p.stat().st_size)
                                                 for p in failures if p.is_file()]
        if not self.report['input_complete']:
            self.report['available_build_roles'] = sorted(self.top.get('builds', {}))
            self.report['next_action'] = 'Run this same verifier after the controller finishes. No unfinished row/build is treated as verified.'
            return 3
        self.ck(self.top.get('schema') == 'pr158.session-g.native-ts.packed-cloud.v1', 'root schema')
        self.ck(not self.report['input_failure'] and not self.report['retained_failure_files'], 'root reported failure or retained exception logs')
        wire = load(self.root / 'wire-build/manifest.json')
        self.original = Path(wire['binary']['path']).parent.parent
        self.section('frozen-harness', self.harness)
        self.section('serial-controller-receipts', self.commands)
        for role, pin in [('baseline', BASE), ('candidate', CANDIDATE), ('legacy', LEGACY), ('off-peer', CANDIDATE)]:
            self.section('build-' + role, lambda r=role, p=pin: self.build(r, p))
        self.section('build-crosschecks', self.build_crosschecks)
        self.section('actual-compatibility-28', self.compatibility)
        for kind in ('full', 'mixed-v1'):
            self.section('panel-' + kind, lambda k=kind: self.panel(k))
        self.report['process_snapshots'] = self.snapshots
        self.report['observed_response_encodings'] = self.transports
        self.report['data_integrity_passed'] = not self.report['errors']
        self.report['status'] = 'integrity-verified' if not self.report['errors'] else 'integrity-failed'
        self.report['automatic_adoption'] = False
        self.report['unresolved_cells'] = [{"panel": k, "workload": n, "reason": "AA validity gate failed"}
             for k, p in self.report['panels'].items() for n in p['skipped_ab_workloads']] + [
             {"panel": k, "workload": n, "reason": "AB minimum samples/time or positive metric requirements failed"}
             for k, p in self.report['panels'].items() for n in p['invalid_ab_cells']]
        return 0 if not self.report['errors'] else 1


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--root', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    root, output = args.root.resolve(), args.output.resolve()
    if output == root or root in output.parents:
        parser.error('Write the review outside the immutable input study directory')
    review = Review(root)
    try:
        code = review.run()
    except Exception as exc:
        review.report['errors'].append(f'top-level: {type(exc).__name__}: {exc}')
        review.report['exception'] = traceback.format_exc()
        review.report['status'] = 'integrity-failed' if review.report['input_complete'] else 'incomplete'
        code = 1 if review.report['input_complete'] else 3
    output.parent.mkdir(parents=True, exist_ok=True)
    output.write_text(json.dumps(review.report, indent=2, sort_keys=True, allow_nan=False) + '\n')
    print(json.dumps(dict(status=review.report['status'], input_complete=review.report['input_complete'],
                          data_integrity_passed=review.report['data_integrity_passed'], checks=review.report['checks'],
                          errors=len(review.report['errors']), output=str(output))))
    return code


if __name__ == '__main__':
    sys.exit(main())
