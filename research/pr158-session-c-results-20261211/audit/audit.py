#!/usr/bin/env python3
"""Read-only, independent audit of C's published CI evidence; never run binaries."""
import argparse
from collections import Counter
import hashlib
import json
import math
from pathlib import Path, PurePosixPath
import statistics
import subprocess
import sys
import zipfile

PUBLISHED = 'a5f2d4a4d112bab4f4f2f9bc4e7e3f97eb2e1a19'
SOURCE = 'research/pr158-session-c-ci-20261211'
REFS = {
    'baseline': ('3207c15d75d926846fde6d3e368d4de81a4dca3d', 'c91a238e945668baa3a291efc6ee47609bcacc4b'),
    'tracking': ('9e426c48db70d85ffaf9a74dccb7d412cedb6b8c', '126590a1769ab9e477dcb1ccfdebd158a271ec61'),
    'header': ('f6b5e43d8d6f1500807c8bca7a4635d2a0c64f61', 'a0c2ff7d4ff168be55ae4562fb11d365b8742ac8'),
    'array': ('f8b1f20333d3e535996a6b93324d32ba67ac94cd', 'bb8282962e0d345349877ac49564f5705c6c5252'),
}
BOUNDS = {'commands_per_second': (.95, 1.05), 'cpu_ns': (.95, 1.05), 'p99_us': (.85, 1.15),
          'client_cpu_ns_per_command': (.95, 1.05), 'total_cpu_ns_per_command': (.95, 1.05)}
METRICS = (*BOUNDS, 'rss_kib', 'pss_kib', 'client_rss_kib', 'client_pss_kib', 'total_rss_kib', 'total_pss_kib')
FIRST = {'aa': ['A', 'B', 'B', 'A'], 'ab': ['A', 'B', 'B', 'A', 'A', 'B'], 'smoke': ['A']}
CORE_FEATURES = ['fixed-clock', 'json', 'key-watch', 'persistence', 'probabilistic', 'search', 'timeseries', 'vector']
SERVER_FEATURES = ['default', 'probabilistic', 'sentinel', 'timeseries', 'vector']
DRIVER = 'e2d42b83856e6f37f72d14ef033d10d10e4a98c1cece45b1d966e5ae7eadcb75'
BUILDER = '469d231948c815094460b7116e9f48c38700d04fd18f3b52fb01248bc56e99b1'
WIRE_TESTS = [
    'handshake_tests::hello_consumes_the_complete_map_and_nested_module_data',
    'handshake_tests::hello_rejects_array_wrong_or_repeated_proto_and_truncated_maps',
    'tracking_control_tests::disabled_sends_no_control_and_matched_states_check_their_own_mode',
]
RELEASE_ENV = {'CARGO_PROFILE_RELEASE_OPT_LEVEL': '3', 'CARGO_PROFILE_RELEASE_LTO': 'off',
               'CARGO_PROFILE_RELEASE_DEBUG': '0', 'CARGO_PROFILE_RELEASE_CODEGEN_UNITS': '128',
               'CARGO_BUILD_JOBS': '2', 'CARGO_INCREMENTAL': '0'}
MAX_READ = 32 * 1024 * 1024


def digest(data):
    return hashlib.sha256(data).hexdigest()


def close(a, b):
    return isinstance(a, (int, float)) and isinstance(b, (int, float)) and math.isfinite(a) and math.isfinite(b) and math.isclose(a, b, rel_tol=1e-9, abs_tol=1e-7)


def quantile(hist, percentage):
    rank = (sum(hist.values()) * percentage + 99) // 100
    for upper, count in sorted(hist.items()):
        rank -= count
        if rank <= 0:
            return upper / 1000
    raise ValueError('empty histogram')


class Evidence:
    """Use artifact-relative names only, optionally falling back to its original ZIP."""
    def __init__(self, root):
        self.root = root.resolve()
        inventory = self.root / 'artifact-inventory.json'
        self.inventory = json.loads(inventory.read_text()) if inventory.exists() else None
        self.members = {v['path']: v for v in self.inventory['members']} if self.inventory else {
            str(p.relative_to(self.root)): {} for p in self.root.rglob('*') if p.is_file()}
        for name in self.members:
            p = PurePosixPath(name)
            if p.is_absolute() or '..' in p.parts or '\\' in name:
                raise ValueError('unsafe member path: ' + name)
        candidates = [n for n in self.members if n == 'declaration.json' or n.endswith('/declaration.json')]
        if len(candidates) != 1:
            raise ValueError('expected one declaration.json in one job artifact')
        self.prefix = candidates[0][:-len('declaration.json')]
        self.archive = None
        if self.inventory and Path(self.inventory['archive']).is_file():
            self.archive = zipfile.ZipFile(self.inventory['archive'])
        declaration = self.json('declaration.json')
        self.remote_root = PurePosixPath(declaration['absolute_source_path']).parents[1]

    def names(self, prefix=''):
        return [n[len(self.prefix):] for n in self.members if n.startswith(self.prefix + prefix)]

    def exists(self, relative):
        return self.prefix + relative in self.members

    def read(self, relative):
        name = self.prefix + relative
        metadata = self.members[name]
        local = self.root.joinpath(*PurePosixPath(name).parts)
        if local.is_file():
            if local.stat().st_size > MAX_READ:
                raise ValueError('bounded evidence reader rejects large file: ' + relative)
            data = local.read_bytes()
        elif self.archive:
            info = self.archive.getinfo(name)
            if info.file_size > MAX_READ:
                raise ValueError('bounded ZIP reader rejects large file: ' + relative)
            data = self.archive.read(name)
        else:
            raise FileNotFoundError('not extracted and original ZIP unavailable: ' + relative)
        if metadata and (len(data) != metadata['bytes'] or digest(data) != metadata['sha256']):
            raise ValueError('member differs from the original ZIP inventory: ' + relative)
        return data

    def json(self, relative):
        return json.loads(self.read(relative))

    def receipt_relative(self, receipt):
        # Never open a path from the remote JSON as a local absolute path.
        return str(PurePosixPath(receipt['path']).relative_to(self.remote_root))

    def metadata(self, relative):
        value = self.members[self.prefix + relative]
        if value:
            return value
        data = self.read(relative)
        return {'bytes': len(data), 'sha256': digest(data)}


class Audit:
    def __init__(self, evidence, repo):
        self.e = evidence
        self.repo = repo
        self.findings = []
        self.check_count = 0
        self.source_cache = {}
        self.panel_reports = {}
        self.builds = {}
        self.wire = None

    def check(self, condition, message, path, category='integrity'):
        self.check_count += 1
        if not condition:
            self.findings.append({'category': category, 'message': message, 'evidence': path})
        return bool(condition)

    def note(self, category, message, path=''):
        self.findings.append({'category': category, 'message': message, 'evidence': path})

    def receipt(self, receipt, required=True):
        relative = self.e.receipt_relative(receipt)
        if not self.e.exists(relative):
            if required:
                self.check(False, 'referenced evidence was not uploaded', relative)
            return False
        meta = self.e.metadata(relative)
        return self.check(meta['sha256'] == receipt['sha256'] and ('bytes' not in receipt or meta['bytes'] == receipt['bytes']),
                          'receipt hash/size mismatch', relative)

    def git(self, *args, data=None):
        return subprocess.check_output(['git', '-C', str(self.repo), *args], input=data, stderr=subprocess.PIPE)

    def source_hashes(self, commit):
        if commit in self.source_cache:
            return self.source_cache[commit]
        entries = {}
        for row in self.git('ls-tree', '-rz', '--full-tree', commit).split(b'\0'):
            if not row:
                continue
            meta, name = row.split(b'\t', 1)
            name = name.decode()
            if name in ('Cargo.toml', 'Cargo.lock') or name.startswith(('src/', 'crates/')):
                mode, kind, oid = meta.split()
                if kind != b'blob' or mode not in (b'100644', b'100755'):
                    raise ValueError('unsupported production entry: ' + name)
                entries[name] = oid.decode()
        names = sorted(entries)
        raw = self.git('cat-file', '--batch', data=('\n'.join(entries[n] for n in names) + '\n').encode())
        offset, result = 0, {}
        for name in names:
            end = raw.index(b'\n', offset)
            oid, kind, size = raw[offset:end].split()
            size = int(size)
            start, offset = end + 1, end + 1 + size
            if oid.decode() != entries[name] or kind != b'blob' or raw[offset:offset+1] != b'\n':
                raise ValueError('invalid git batch output')
            result[name] = digest(raw[start:offset])
            offset += 1
        if offset != len(raw):
            raise ValueError('unconsumed git batch output')
        self.source_cache[commit] = result
        return result

    def provenance(self, declaration, result):
        study = declaration['study']
        self.check(study in REFS and study != 'baseline', 'unexpected study', 'declaration.json')
        self.check(len(declaration['cases']) == {'tracking': 11, 'header': 12, 'array': 13}[study], 'case panel size differs', 'declaration.json')
        self.check(declaration['timed_ms'] == 1000 and declaration['min_batches_per_client'] == 1000, 'time/sample contract changed', 'declaration.json')
        self.check(declaration['aa_first_roles'] == FIRST['aa'] and declaration['ab_first_roles'] == FIRST['ab'], 'pair order changed', 'declaration.json')
        self.check(declaration['aa_bounds'] == {k: list(v) for k, v in BOUNDS.items()}, 'AA thresholds changed', 'declaration.json')
        for name in ('baseline', study):
            self.check((declaration['refs'][name]['commit'], declaration['refs'][name]['tree']) == REFS[name], 'source identity changed', 'declaration.json')
        resource = declaration['resources']
        self.check(set(resource['server_cpus']).isdisjoint(resource['client_cpus']) and resource['server_cpus'] and resource['client_cpus'], 'overlapping or empty CPU masks', 'declaration.json')
        self.check(resource['server_maxclients'] >= 5, 'maxclients cannot cover TCP4 plus spectator', 'declaration.json')
        if resource['less_than_eight_independent_cpus'] or resource['shared_physical_core'] or resource['tcp4_client_processes_share_cpu']:
            self.note('limitation', 'Runner has fewer than 8 independent cores and/or shared client CPU; no 4+4-core scaling claim', 'declaration.json')
        if self.e.exists('fixture-prerequisite.json'):
            fixture = self.e.json('fixture-prerequisite.json')
            capacity = int(fixture['tcp_wmem'].split()[2]) + fixture['observed_receive_capacity'] + 65536
            payload = sum(768 * 1024 + i * 37 for i in range(6))
            self.check(fixture['capacity_guard'] == capacity and fixture['payload_bytes_min'] == payload and fixture['passed'] == (payload > capacity), 'backpressure prerequisite arithmetic differs', 'fixture-prerequisite.json')
            if not fixture['passed']:
                self.note('execution', 'Fixed fixture capacity prerequisite failed; not a product or performance verdict', 'fixture-prerequisite.json')
        harness = self.e.json('harness-manifest.json')
        for relative, item in harness.items():
            self.receipt(item)
            if self.repo:
                expected = digest(self.git('show', PUBLISHED + ':' + SOURCE + '/' + relative))
                self.check(item['sha256'] == expected, 'harness differs from published commit', 'harness/' + relative)
        self.check(harness['runtime/driver.rs']['sha256'] == DRIVER and harness['runtime/session-b-build-reviewed-v1.py']['sha256'] == BUILDER, 'frozen Rust driver or builder changed', 'harness-manifest.json')
        for name in ('baseline', study):
            path = f'builds/{name}/manifest.json'
            if not self.e.exists(path):
                continue
            manifest = self.e.json(path)
            self.builds[name] = manifest
            if not manifest.get('complete'):
                self.note('execution', 'Incomplete build; no performance eligibility for this role', path)
                continue
            self.check(manifest['head'] == REFS[name][0] and manifest['head_tree'] == REFS[name][1], 'build Git identity differs', path)
            self.check(manifest['exit_code'] == 0 and manifest['sources_unchanged'] and manifest['source_diff_sha256'] == digest(b''), 'dirty or failed build', path)
            self.check(all(manifest['environment'].get(k) == v for k, v in RELEASE_ENV.items()), 'compiler environment differs', path)
            self.check('release: 1.100.0' in manifest['rustc'].splitlines(), 'unexpected rustc version', path)
            if self.repo:
                self.check(self.git('rev-parse', manifest['head'] + '^{tree}').decode().strip() == manifest['head_tree'], 'Git tree verification failed', path)
                self.check(manifest['source_sha256'] == self.source_hashes(manifest['head']), 'production source snapshot differs from committed blobs', path)
            artifacts = manifest['artifacts']
            self.check(len(artifacts) == 3 and all(v['fresh'] is False for v in artifacts), 'first-party freshness gate failed', path)
            for item in artifacts:
                expected = CORE_FEATURES if item['target']['name'] == 'nazo_state' else SERVER_FEATURES
                self.check(sorted(item['features']) == expected, 'full feature closure differs', path)
                profile = item['profile']
                self.check(profile == {'debug_assertions': False, 'debuginfo': 0, 'opt_level': '3', 'overflow_checks': False, 'test': False}, 'release artifact profile differs', path)
            frozen_path = f'builds/{name}/freeze.json'
            frozen = self.e.json(frozen_path)
            self.check(frozen['complete'] and frozen['sources_unchanged'] and frozen['recorded_cargo_dependency_closure_verified'], 'incomplete frozen closure', frozen_path)
            self.receipt(frozen['manifest'])
            self.receipt(frozen['builder'])
            self.receipt(frozen['command_receipt'])
            self.check(frozen['builder']['sha256'] == BUILDER and frozen['source_path'] == declaration['absolute_source_path'], 'builder or fixed source directory differs', frozen_path)
            before = self.e.json(f'builds/{name}/source-before.json')
            after = self.e.json(f'builds/{name}/source-after.json')
            self.check(before['tracked_files'] == after['tracked_files'] and not before['dirty_status'] and not after['dirty_status'], 'source drift across build', frozen_path)
            origins = {}
            for line in self.e.read(f'builds/{name}/build.jsonl').splitlines():
                try:
                    item = json.loads(line)
                except ValueError:
                    continue
                if item.get('reason') == 'compiler-artifact':
                    origins.update({PurePosixPath(v).name: v for v in item['filenames'] if v.endswith(('.rlib', '.so'))})
            self.check(set(origins) == set(manifest['frozen_dependencies']), 'Cargo-recorded closure name set differs', path)
            copies = {PurePosixPath(v['path']).name: v['sha256'] for v in frozen['immutable_artifacts']}
            self.check(all(copies.get(k) == v for k, v in manifest['frozen_dependencies'].items()), 'closure digest receipt mismatch', frozen_path)
            self.check(copies.get(PurePosixPath(manifest['server']['path']).name) == manifest['server']['sha256'], 'server freeze digest mismatch', frozen_path)
        if len(self.builds) == 2 and all(v.get('complete') for v in self.builds.values()):
            contracts = [self.e.json(f'builds/{name}/freeze.json')['validated_contract'] for name in ('baseline', study)]
            self.check(contracts[0] == contracts[1], 'baseline/candidate build contracts differ', 'builds/*/freeze.json')
        if self.e.exists('wire-build/wire-manifest.json'):
            self.wire = self.e.json('wire-build/wire-manifest.json')
            self.check(self.wire['complete'] and self.wire['profile'] == 'o3-off-128' and self.wire['source']['sha256'] == DRIVER, 'wire attachment identity/profile differs', 'wire-build/wire-manifest.json')
            self.receipt(self.wire['source'])
            self.receipt(self.wire['build_log'])
        for role in ('baseline', 'candidate'):
            for suite, count in (('network_semantics', 101), ('tracking_tcp', 45)):
                path = f'correctness/{role}-{suite}/report.json'
                if self.e.exists(path):
                    report = self.e.json(path)
                    self.check(report.get('complete') and report.get('counts') == {'passed': count, 'failed': 0, 'running': 0}, 'TCP correctness gate did not complete successfully', path, 'execution')
        commands = []
        for path in sorted(self.e.names('commands/')):
            if not path.endswith('/result.json'):
                continue
            command = self.e.json(path)
            commands.append(command)
            for stream in ('stdout', 'stderr'):
                if stream in command:
                    self.receipt(command[stream])
            if not command.get('complete') or ('error' in command):
                self.note('execution', f"Command {command['label']} failed/incomplete: {command.get('error', command.get('returncode'))}", path)
            if command['label'].startswith('wire-test-') and command['label'] != 'wire-test-build':
                stdout = self.e.read(str(PurePosixPath(path).parent / 'stdout')).decode(errors='replace')
                self.check('1 passed; 0 failed' in stdout and command['returncode'] == 0, 'wire test did not pass exactly once', path, 'execution')
        named_tests = [c['argv'][2] for c in commands if c['label'].startswith('wire-test-') and c['label'] != 'wire-test-build']
        if result.get('wire'):
            self.check(named_tests == WIRE_TESTS, 'wire named-test set/order differs', 'commands/')
        self.note('limitation', 'Uploaded artifact excludes frozen ELF/dependency bytes; closure/source receipts verified, no independent recompilation or local ELF rehash', 'builds/')
        if not self.repo:
            self.note('limitation', 'No --repo supplied: published source and committed production blobs were not independently checked')

    def row(self, row, config, path):
        functional = config['kind'] == 'smoke'
        case = row['case']
        clients = 4 if case['surface'] == 'tcp4' else 1
        self.check(row['clients'] == clients and len(row['samples']) == clients, 'client count differs', path)
        for field in ('surface', 'mode', 'workload', 'pipeline', 'resp_version', 'tracking_state', 'value_bytes'):
            self.check(row[field] == case[field], 'scenario geometry changed: ' + field, path)
        self.check(row['keys_per_client'] == case['keys'] and row['server_maxclients'] == config['resources']['server_maxclients'], 'key count/maxclients differs', path)
        self.check(row['functional_only'] == functional, 'smoke/performance classification differs', path)
        self.check(row['commands'] == sum(v['commands'] for v in row['samples']) and row['batches'] == sum(v['batches'] for v in row['samples']), 'aggregate command/batch counts differ', path)
        quality = all(v['batches'] >= 1000 and v['seconds'] >= config['milliseconds'] / 1000 and v['minimum_batches_met'] for v in row['samples'])
        self.check(row['reporting_gates_passed'] == (True if functional else quality), 'reporting gate does not match each client', path)
        if not functional and not quality:
            self.note('quality', 'At least one measured client missed the time/sample gate', path)
        self.check(row['minimum_batches_met'] == all(v['minimum_batches_met'] for v in row['samples']), 'minimum batch flag differs', path)
        self.check(row['time_target_met'] == all(v['seconds'] >= (0.001 if functional else config['milliseconds'] / 1000) for v in row['samples']), 'time target flag differs', path)
        self.check(close(row['commands_per_second'], row['commands'] / row['seconds']), 'throughput arithmetic differs', path)
        if clients == 1:
            self.check(close(row['seconds'], row['samples'][0]['seconds']), 'TCP1 duration is not driver duration', path)
        self.check(row['final_state_verified'] and (case['mode'] == 'memory' or row['reopen_verified']), 'final state/reopen gate failed', path)
        self.check(row['wire_sha256'] == self.wire['binary']['sha256'], 'wire ELF differs across rows', path)
        self.receipt(row['server_manifest'])
        raw = self.e.receipt_relative({'path': row['raw_evidence']})
        manifests = [v for v in self.e.names(raw + '/') if v.endswith('/storage-manifest.json')]
        self.check(len(manifests) == 1, 'completed row needs exactly one successful retained attempt', path)
        combined = Counter()
        if len(manifests) == 1:
            retained = str(PurePosixPath(manifests[0]).parent)
            for item in self.e.json(manifests[0])['files']:
                relative = retained + '/' + item['path']
                if item['retained']:
                    self.check(self.e.exists(relative), 'retained small evidence missing', relative)
                    if self.e.exists(relative):
                        metadata = self.e.metadata(relative)
                        self.check(metadata['sha256'] == item['sha256'] and metadata['bytes'] == item['bytes'], 'retained evidence digest mismatch', relative)
            for i, sample in enumerate(row['samples']):
                hist = Counter()
                for line in self.e.read(retained + f'/hist/{i}').splitlines():
                    upper, count = map(int, line.split())
                    self.check(upper >= 0 and count > 0, 'invalid histogram bin/count', path)
                    hist[upper] += count
                self.check(sum(hist.values()) == sample['batches'], 'per-client histogram count differs', path)
                combined.update(hist)
                self.check(self.e.json(retained + f'/driver-{i}-result.json') == sample, 'raw driver result differs from row', path)
                for percentile in (50, 99):
                    self.check(close(sample[f'p{percentile}_us'], quantile(hist, percentile)), 'per-client histogram percentile differs', path)
            self.check(sum(combined.values()) == row['batches'], 'pooled histogram count differs', path)
            for percentile in (50, 99):
                self.check(close(row[f'p{percentile}_us'], quantile(combined, percentile)), 'pooled histogram percentile differs', path)
            self.check(self.e.json(retained + '/client-boundaries.json') == row['client_boundary_samples'], 'raw client boundaries differ', path)
        for sample in row['samples']:
            self.check(sample['commands'] == sample['batches'] * case['pipeline'], 'command count multiplies wrong unit; MGET remains one command', path)
            self.check(sample['final_state_verified'] and not sample['debug_assertions'], 'driver correctness/release flag differs', path)
            self.check(close(sample['commands_per_second'], sample['commands'] / sample['seconds']), 'per-client throughput arithmetic differs', path)
            if case['tracking_state'] != 'disabled':
                self.check(sample['tracking_state'] == case['tracking_state'] and sample['tracking_state_verified'], 'tracking client state differs', path)
        boundaries = row['client_boundary_samples']
        self.check(len(boundaries) == clients and len({v['pid'] for v in boundaries}) == clients, 'client counter/PID count differs', path)
        cpu = 0
        for client in boundaries:
            delta = client['after']['cpu_ns'] - client['before']['cpu_ns']
            self.check(delta >= 0 and delta == client['cpu_ns'], 'client CPU counter delta differs', path)
            cpu += delta
        self.check(close(row['client_cpu_ns_per_command'], cpu / row['commands']), 'client CPU per command differs', path)
        self.check(close(row['total_cpu_ns_per_command'], row['cpu_ns'] + cpu / row['commands']), 'recorded server plus client CPU identity differs', path)
        for measure in ('rss_kib', 'pss_kib'):
            client_sum = sum(v['after'][measure] for v in boundaries)
            self.check(row['client_' + measure] == client_sum and row['total_' + measure] == row[measure] + client_sum, 'memory summation differs', path)
        self.check(all(isinstance(row[m], (int, float)) and math.isfinite(row[m]) and row[m] > 0 for m in METRICS), 'nonpositive/nonfinite metric', path)
        if case['workload'] == 'mget':
            plan = row['mget_driver_memory_plan']
            self.check(row['mget_keys'] == case['mget_keys'] and plan['total_bytes'] == plan['bytes_per_client'] * clients and plan['total_bytes'] <= plan['budget_bytes_total'], 'MGET width or allocation bound differs', path)
            width, size = case['mget_keys'], case['value_bytes']
            wire_bytes = len(str(width)) + 3 + width * (size + len(str(size)) + 5)
            self.check(case['reply_wire_bytes'] == wire_bytes and case['large_array_entry_eligible'] == (wire_bytes >= 32768), 'array entry control differs', path)
        self.check(row['host_before']['boot_id'] == row['host_after']['boot_id'], 'host changed inside run', path)
        if case['tracking_state'] != 'disabled':
            phases = {'measured': ['connected', 'before_measurement', 'after_measurement', 'after_postchecks']}
            if case['mode'] != 'memory':
                phases['reopen'] = ['connected', 'before_reopen_checks', 'after_reopen_checks']
            for stage, expected in phases.items():
                observations = row['tracking_observations'][stage]
                self.check([v['phase'] for v in observations] == expected and len({v['client_id'] for v in observations}) == 1, 'spectator identity/phases differ', path)
        return quality if not functional else None

    def panel(self, name, declaration, aa):
        base = 'runs/' + name
        if not self.e.exists(base + '/identity.json'):
            return {'present': False, 'eligible_cases': [], 'cases': []}
        identity = self.e.json(base + '/identity.json')
        config = identity['config']
        kind = config['kind']
        roles = list(config['roles'])
        self.check(config['cases'] == (declaration['smokes'] if kind == 'smoke' else declaration['cases']), 'case list differs from declaration', base)
        self.check(config['resources'] == declaration['resources'] and config['first_roles'] == FIRST[kind], 'resource/order contract differs', base)
        self.receipt(identity['config_file'])
        expected = []
        for case in config['cases']:
            for pair, first in enumerate(FIRST[kind]):
                for index in ((0, 1) if first == 'A' else (1, 0)):
                    expected.append({'ordinal': len(expected), 'pair': pair, 'case': case, 'role': roles[index]})
        self.check(identity['schedule'] == expected, 'identity schedule differs from declared pairing', base)
        if kind == 'aa':
            self.check(config['roles'][roles[0]] == config['roles'][roles[1]] and identity['manifests'][roles[0]]['server']['sha256'] == identity['manifests'][roles[1]]['server']['sha256'], 'A/A is not the same frozen server ELF', base)
        self.check(identity['wire_driver_attachment']['manifest']['binary']['sha256'] == self.wire['binary']['sha256'], 'panel wire attachment differs', base)
        rows, qualities = [], {}
        if self.e.exists(base + '/runs.jsonl'):
            for index, line in enumerate(self.e.read(base + '/runs.jsonl').splitlines()):
                try:
                    row = json.loads(line)
                except ValueError:
                    self.note('execution', 'Partial/unparseable row; retained as incomplete, never imputed', f'{base}/runs.jsonl:{index+1}')
                    break
                path = f'{base}/runs.jsonl:{index+1}'
                self.check(index < len(expected) and all(row.get(k) == expected[index][k] for k in ('ordinal', 'pair', 'case', 'role')), 'row order/identity differs', path)
                qualities[index] = self.row(row, config, path)
                rows.append(row)
        complete = self.e.exists(base + '/completion.json')
        if complete:
            completion = self.e.json(base + '/completion.json')
            complete = completion.get('complete') and completion.get('rows') == len(rows) == len(expected)
            self.check(complete, 'completion receipt does not match complete declared schedule', base)
        else:
            self.note('execution', f'Panel incomplete: {len(rows)}/{len(expected)} rows retained', base)
        boot_ids = {row[edge]['boot_id'] for row in rows for edge in ('host_before', 'host_after')}
        self.check(len(boot_ids) <= 1, 'rows span different boots/hosts', base)
        result = {'present': True, 'kind': kind, 'complete': bool(complete), 'rows': len(rows), 'expected_rows': len(expected), 'cases': [], 'eligible_cases': []}
        if kind == 'smoke':
            result['classification'] = 'functional_only_never_performance'
            return result
        stored = self.e.json(base + '/paired-summary.json') if self.e.exists(base + '/paired-summary.json') else None
        if stored:
            self.check(stored['aa_bias_adjustment'] is None and not stored['automatic_performance_acceptance'], 'summary enables unplanned bias correction/acceptance', base)
        for case in config['cases']:
            observed = [row for row in rows if row['case']['label'] == case['label']]
            pairs = []
            for pair in range(len(FIRST[kind])):
                group = [row for row in observed if row['pair'] == pair]
                if len(group) != 2 or {row['role'] for row in group} != set(roles):
                    continue
                values = {row['role']: row for row in group}
                ratios = {metric: values[roles[1]][metric] / values[roles[0]][metric] for metric in METRICS}
                pairs.append({'pair': pair, 'order': [row['role'] for row in group], 'ratios': ratios,
                              'quality_passed': all(qualities[row['ordinal']] for row in group)})
            quality = len(pairs) == len(FIRST[kind]) and all(p['quality_passed'] for p in pairs)
            medians = {metric: statistics.median(p['ratios'][metric] for p in pairs) for metric in METRICS} if pairs else {}
            gates = {metric: low <= medians.get(metric, math.inf) <= high for metric, (low, high) in BOUNDS.items()} if kind == 'aa' else {}
            aa_valid = quality and all(gates.values()) if kind == 'aa' else bool(aa.get(case['label'], {}).get('passed'))
            passed = quality and aa_valid
            item = {'label': case['label'], 'pairs': pairs, 'median_ratios': medians, 'gates': gates,
                    'reporting_gates_passed': quality, 'aa_valid': aa_valid, 'passed': passed,
                    'range_ratios': {m: [min(p['ratios'][m] for p in pairs), max(p['ratios'][m] for p in pairs)] for m in METRICS} if pairs else {},
                    'improved_pairs': {m: sum(p['ratios'][m] > 1 if m == 'commands_per_second' else p['ratios'][m] < 1 for p in pairs) for m in METRICS},
                    'classification': 'eligible_for_review_not_automatic_acceptance' if passed and complete else 'diagnostic_invalid_for_positive_claims'}
            result['cases'].append(item)
            if passed and complete:
                result['eligible_cases'].append(case['label'])
            if stored:
                existing = next((v for v in stored['cases'] if v['label'] == case['label']), {})
                self.check(existing.get('passed') == passed and existing.get('aa_valid') == aa_valid and existing.get('reporting_gates_passed') == quality, 'summary gate differs from independent recomputation', base + '/paired-summary.json')
                self.check(all(close(existing.get('median_ratios', {}).get(m), v) for m, v in medians.items()), 'summary paired median differs', base + '/paired-summary.json')
            if kind == 'aa' and quality and not all(gates.values()):
                self.note('quality', 'Same-ELF AA median outside predefined bounds: ' + ', '.join(k for k, passed in gates.items() if not passed), base + '/' + case['label'])
        if stored:
            self.check(stored['passed'] == all(v['passed'] for v in result['cases']), 'summary aggregate pass differs', base + '/paired-summary.json')
        return result

    def run(self):
        declaration = self.e.json('declaration.json')
        result = self.e.json('result.json')
        self.provenance(declaration, result)
        aa = {}
        for name in ('baseline-smoke', 'candidate-smoke', 'all-cases-aa', 'all-cases-ab'):
            try:
                panel = self.panel(name, declaration, aa)
                self.panel_reports[name] = panel
                if name == 'all-cases-aa':
                    aa = {case['label']: case for case in panel['cases']}
            except (KeyError, ValueError, OSError, ZeroDivisionError) as error:
                self.note('integrity', type(error).__name__ + ': ' + str(error), 'runs/' + name)
                self.panel_reports[name] = {'audit_incomplete': True}
        errors = [v for v in self.findings if v['category'] == 'integrity']
        self.note('limitation', 'No raw server CPU boundary counters or TCP4 wall endpoints were persisted; only client counters, reported rates and CPU sum identities can be recomputed')
        self.note('limitation', 'Total CPU covers service plus measured Rust clients, not Python orchestrator/spectator or total host CPU; P99 is whole-batch closed-loop latency')
        self.note('limitation', 'Normal successful WAL is hashed then deleted; a hard timeout/archive failure may leave perf-storage outside uploaded paths')
        return {'schema': 'session-c-independent-artifact-audit-v1', 'published_commit': PUBLISHED,
                'study': declaration['study'], 'recorded_status': result.get('status'), 'recorded_failure': result.get('failure'),
                'artifact_root': str(self.e.root), 'archive': self.e.inventory and {k: self.e.inventory[k] for k in ('archive', 'sha256', 'bytes')},
                'checks': self.check_count, 'audit_status': 'integrity_errors' if errors else 'available_evidence_consistent',
                'automatic_performance_acceptance': False, 'findings': self.findings, 'panels': self.panel_reports}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('artifact', type=Path)
    parser.add_argument('--repo', type=Path, help='local Git object store for independent commit/blob verification')
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    output = args.output.resolve()
    if output.is_relative_to(args.artifact.resolve()):
        raise ValueError('audit output must be outside immutable input evidence')
    audit = Audit(Evidence(args.artifact), args.repo)
    try:
        result = audit.run()
    except (KeyError, ValueError, OSError, subprocess.CalledProcessError) as error:
        result = {'schema': 'session-c-independent-artifact-audit-v1', 'audit_status': 'audit_incomplete',
                  'error': type(error).__name__ + ': ' + str(error), 'checks': audit.check_count,
                  'findings': audit.findings, 'automatic_performance_acceptance': False}
    output.parent.mkdir(parents=True, exist_ok=True)
    output.write_text(json.dumps(result, indent=2, allow_nan=False) + '\n')
    print(json.dumps({k: result.get(k) for k in ('study', 'recorded_status', 'audit_status', 'checks', 'automatic_performance_acceptance')}))
    return 1 if result['audit_status'] in ('integrity_errors', 'audit_incomplete') else 0


if __name__ == '__main__':
    sys.dont_write_bytecode = True
    raise SystemExit(main())
