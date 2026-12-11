#!/usr/bin/env python3
"""Offline independent audit of the frozen Session C framing artifact.

No imports from the experiment/analyzers; no service, compiler, network or Git.
All ratio inputs are rebuilt from retained driver results, CPU boundaries and
histograms. The original summaries are compared only after independent values
exist. Quality/AA failures are reported separately from evidence mismatches.
"""
import argparse
from collections import Counter, defaultdict
import hashlib
import json
import math
from pathlib import Path, PurePosixPath
import statistics
import traceback
import zipfile

BASE = '3207c15d75d926846fde6d3e368d4de81a4dca3d'
CANDIDATE = '63b30d939eba0785aacdc25cd98dbc58a2dced35'
TREES = {'baseline': 'c91a238e945668baa3a291efc6ee47609bcacc4b',
         'framing': '62fd3e91b93d263c03bdb7a80892e618d9a52e2c'}
BOUNDS = {'commands_per_second': [.95, 1.05], 'cpu_ns': [.95, 1.05],
          'p99_us': [.85, 1.15], 'client_cpu_ns_per_command': [.95, 1.05],
          'total_cpu_ns_per_command': [.95, 1.05]}
METRICS = list(BOUNDS) + ['rss_kib', 'pss_kib', 'client_rss_kib',
                         'client_pss_kib', 'total_rss_kib', 'total_pss_kib']
FIRST = [0, 1, 1, 0, 0, 1]
GEOMETRY_KEYS = ('label', 'workload', 'surface', 'pipeline', 'resp_version',
                 'mode', 'value_bytes', 'keys', 'mget_keys')


def frozen_cases():
    out = []
    def add(label, n=1, v=32, workload='mget', p=1, protocol=2,
            surface='tcp', mode='memory'):
        out.append(dict(zip(GEOMETRY_KEYS,
            (label, workload, surface, p, protocol, mode, v, 64, n))))
    for n, v in [(1, 32754), (4, 8182), (8, 4087), (16, 2039)]:
        add(f'mget-n{n}-wire32768-resp2', n, v)
    for n in (340, 341, 342, 511, 512):
        add(f'mget-n{n}-value128-resp2', n, 128)
    add('mget-n8-wire65536-resp3', 8, 8183, protocol=3)
    add('mget-n512-value128-resp3', 512, 128, protocol=3)
    add('mget-n8-p16-wire32768', 8, 4087, p=16)
    for n, v in [(8, 4087), (16, 2039)]:
        add(f'tcp4-mget-n{n}-wire32768', n, v, surface='tcp4')
    add('mget-n8-below-entry-32764', 8, 4086)
    add('get-p1-resp2', workload='get')
    add('get-p16-resp2', workload='get', p=16)
    add('set-p16-resp2', workload='set', p=16)
    add('mixed50-p16-resp3', workload='mixed50', p=16, protocol=3)
    for mode in ('write', 'sync'):
        add(f'{mode}-mget-n8-wire32768', 8, 4087, mode=mode)
    return out


def sha(data):
    return hashlib.sha256(data).hexdigest()


def file_sha(path):
    h = hashlib.sha256()
    with path.open('rb') as stream:
        for block in iter(lambda: stream.read(1 << 20), b''):
            h.update(block)
    return h.hexdigest()


class Audit:
    def __init__(self):
        self.checks = 0
        self.errors = []
        self.report = dict(scope='Offline original ZIP/raw observations only; no product or performance rerun',
            limits=['ELF and dependency bytes are not included by this workflow; identity linkage is not an independent binary rehash.',
                    'P16 P99 is whole closed-loop batch latency. Memory is endpoint process observation, not peak or attribution.',
                    'Timing/CPU barriers include retained serial sampling skew; no AA adjustment, trimming, pooling or imputation.',
                    'Benchmark final-state flags are linked to raw driver receipts; wire semantics are independently replayed only for the separate normal-flow fixture.'],
            quality_failures=[], aa_failed_metrics=[], panels={}, correctness={}, cases={})

    def check(self, value, where):
        self.checks += 1
        if not value:
            self.errors.append(where)

    def equal(self, got, wanted, where):
        if isinstance(got, (int, float)) and isinstance(wanted, (int, float)) and not isinstance(got, bool):
            self.check(math.isfinite(got) and math.isfinite(wanted) and
                       math.isclose(got, wanted, rel_tol=1e-10, abs_tol=1e-10), where)
        else:
            self.check(got == wanted, where)


def quantile(histogram, percentile):
    target = (sum(histogram.values()) * percentile + 99) // 100
    total = 0
    for upper, count in sorted(histogram.items()):
        total += count
        if total >= target:
            return upper / 1000
    raise ValueError('empty histogram')


def raw_stat(text):
    left, right = text.index('('), text.rindex(')')
    fields = text[right + 1:].split()
    return dict(tid=int(text[:left]), comm=text[left + 1:right], state=fields[0],
                utime_ticks=int(fields[11]), stime_ticks=int(fields[12]),
                starttime_ticks=int(fields[19]))


def check_smaps(audit, sample, context):
    parsed = {}
    for line in sample['smaps_rollup_raw'].splitlines():
        parts = line.split()
        if len(parts) == 3 and parts[0].endswith(':') and parts[2] == 'kB':
            parsed[parts[0][:-1]] = int(parts[1])
    audit.equal(sample['smaps_rollup_kib'], parsed, context + ' raw smaps')
    audit.equal(sample['pss_kib'], parsed['Pss'], context + ' Pss')
    return parsed


class Archive:
    def __init__(self, path, audit):
        self.zip = zipfile.ZipFile(path)
        names = self.zip.namelist()
        audit.check(len(names) == len(set(names)), 'ZIP duplicate member names')
        for name in names:
            p = PurePosixPath(name)
            audit.check(not p.is_absolute() and '..' not in p.parts, 'ZIP path ' + name)
        audit.equal(self.zip.testzip(), None, 'ZIP CRC')
        candidates = []
        for name in names:
            if name.endswith('declaration.json'):
                data = json.loads(self.zip.read(name))
                if data.get('schema') == 'pr158-session-c-framing-v1':
                    candidates.append(name[:-len('declaration.json')])
        if len(candidates) != 1:
            raise ValueError('Expected exactly one framing declaration, found ' + repr(candidates))
        self.prefix = candidates[0]
        self.names = set(name[len(self.prefix):] for name in names if name.startswith(self.prefix))
        audit.report['archive_members'] = len(names)
        audit.report['archive_uncompressed_bytes'] = sum(x.file_size for x in self.zip.infolist())
        audit.report['archive_root'] = self.prefix

    def read(self, name):
        return self.zip.read(self.prefix + name)

    def obj(self, name):
        return json.loads(self.read(name))

    def lines(self, name):
        return [json.loads(line) for line in self.read(name).splitlines() if line.strip()]


def parse_resp(data, pos=0):
    """Offline bounded parsing of fixture bytes only; no network input."""
    end = data.index(b'\r\n', pos)
    tag, token, next_pos = data[pos:pos + 1], data[pos + 1:end], end + 2
    if tag == b'$':
        size = int(token)
        if size == -1:
            return (tag, None), next_pos
        if size < 0 or data[next_pos + size:next_pos + size + 2] != b'\r\n':
            raise ValueError('invalid fixture bulk')
        return (tag, data[next_pos:next_pos + size]), next_pos + size + 2
    if tag in (b'*', b'%'):
        size = int(token)
        if not 0 <= size <= 1024:
            raise ValueError('invalid fixture aggregate')
        out = []
        for _ in range(size * (2 if tag == b'%' else 1)):
            value, next_pos = parse_resp(data, next_pos)
            out.append(value)
        return (tag, out), next_pos
    if tag == b':':
        return (tag, int(token)), next_pos
    if tag in (b'+', b'-', b'_', b'#', b','):
        return (tag, token), next_pos
    raise ValueError('unexpected fixture RESP marker')


def audit_wire(audit, arc, root, protocol):
    tx = arc.read(root + '/attempted-tx.bin')
    rx = arc.read(root + '/received-rx.bin')
    expected = arc.read(root + '/expected-fixed-replies.bin')
    receipts = arc.lines(root + '/exchanges.jsonl')
    tx_pos = rx_pos = expected_pos = 0
    for index, item in enumerate(receipts):
        ctx = root + '/exchange/' + str(index)
        audit.equal(item['tx_offset'], tx_pos, ctx + ' tx continuity')
        audit.equal(item['rx_offset'], rx_pos, ctx + ' rx continuity')
        tx_pos += item['tx_bytes']
        actual = rx[rx_pos:rx_pos + item['rx_bytes']]
        audit.equal(len(actual), item['rx_bytes'], ctx + ' retained rx length')
        rx_pos += item['rx_bytes']
        if item['fixed_expected']:
            audit.equal(item['expected_offset'], expected_pos, ctx + ' expected continuity')
            wanted = expected[expected_pos:expected_pos + item['expected_bytes']]
            expected_pos += item['expected_bytes']
            audit.equal(actual, wanted, ctx + ' fixed raw reply')
            audit.equal(sha(actual), item['actual_sha256'], ctx + ' actual hash')
            audit.equal(sha(wanted), item['expected_sha256'], ctx + ' expected hash')
            audit.equal(item['equal'], actual == wanted, ctx + ' equality flag')
    audit.equal(tx_pos, len(tx), root + ' entire tx covered')
    audit.equal(rx_pos, len(rx), root + ' entire rx covered')
    audit.equal(expected_pos, len(expected), root + ' entire expected covered')
    state = {}
    tx_pos = rx_pos = count = 0
    while tx_pos < len(tx):
        request, tx_pos = parse_resp(tx, tx_pos)
        reply, rx_pos = parse_resp(rx, rx_pos)
        audit.equal(request[0], b'*', root + ' command array')
        audit.check(all(x[0] == b'$' and x[1] is not None for x in request[1]), root + ' command arguments')
        args = [x[1] for x in request[1]]
        op = args[0].upper()
        if op == b'HELLO':
            audit.equal(reply[0], b'%' if protocol == 3 else b'*', root + ' HELLO type')
            fields = reply[1]
            proto = [v for k, v in zip(fields[::2], fields[1::2]) if k == (b'$', b'proto')]
            audit.equal(proto, [(b':', protocol)], root + ' HELLO protocol')
        else:
            nil = (b'_', b'') if protocol == 3 else (b'$', None)
            def bulk(value):
                return nil if value is None else (b'$', value)
            if op == b'SET':
                state[args[1]] = args[2]
                wanted = (b'+', b'OK')
            elif op == b'DEL':
                wanted = (b':', int(args[1] in state))
                state.pop(args[1], None)
            elif op == b'GET':
                wanted = bulk(state.get(args[1]))
            elif op == b'MGET':
                wanted = (b'*', [bulk(state.get(key)) for key in args[1:]])
            elif op == b'PING':
                wanted = (b'+', b'PONG')
            elif op == b'QUIT':
                wanted = (b'+', b'OK')
            else:
                raise ValueError('unexpected fixture command ' + repr(op))
            audit.equal(reply, wanted, root + '/command/' + str(count) + ' independent state reply')
        count += 1
    audit.equal(rx_pos, len(rx), root + ' independent full response parse')
    return count, len(receipts)


def audit_row(audit, arc, panel, row, case, resource, functional):
    ctx = panel + '/' + str(row['ordinal'])
    directory = f"runs/{panel}/samples/{row['ordinal']:04d}-{row['role']}-{case['label']}"
    audit.equal(arc.obj(directory + '/row.json'), row, ctx + ' serialized row')
    suffixes = [name for name in arc.names if name.startswith(directory + '/') and name.endswith('/storage-manifest.json')]
    audit.equal(len(suffixes), 1, ctx + ' retained attempt count')
    if len(suffixes) != 1:
        raise ValueError(ctx + ' missing or ambiguous attempt')
    raw = suffixes[0][:-len('/storage-manifest.json')]
    manifest = arc.obj(suffixes[0])
    for item in manifest['files']:
        if item['retained']:
            data = arc.read(raw + '/' + item['path'])
            audit.equal(len(data), item['bytes'], ctx + ' retained bytes ' + item['path'])
            audit.equal(sha(data), item['sha256'], ctx + ' retained hash ' + item['path'])
    boundaries = arc.obj(raw + '/server-boundaries.json')
    clients = arc.obj(raw + '/client-boundaries.json')
    threads = arc.obj(raw + '/server-threads.json')
    audit.equal(row['server_boundary_samples'], boundaries, ctx + ' raw server boundaries')
    audit.equal(row['client_boundary_samples'], clients, ctx + ' raw client boundaries')
    audit.equal(row['server_thread_observations'], threads, ctx + ' raw threads')
    nclients = 4 if case['surface'] == 'tcp4' else 1
    audit.equal(row['clients'], nclients, ctx + ' client count')
    audit.equal(len(clients), nclients, ctx + ' client boundary count')
    samples, pooled = [], Counter()
    for i in range(nclients):
        sample = arc.obj(raw + f'/driver-{i}-result.json')
        audit.equal(row['samples'][i], sample, ctx + ' raw driver result')
        audit.check(sample['final_state_verified'] and not sample['debug_assertions'], ctx + ' driver state/profile')
        audit.equal(sample['commands'], sample['batches'] * case['pipeline'], ctx + ' raw commands/batch')
        audit.equal(sample['minimum_batches_met'], sample['batches'] >= (1 if functional else 1000), ctx + ' driver sample gate')
        audit.equal(sample['commands_per_second'], sample['commands'] / sample['seconds'], ctx + ' driver throughput')
        hist = Counter()
        for line in arc.read(raw + f'/hist/{i}').splitlines():
            upper, count = map(int, line.split())
            audit.check(upper >= 0 and count > 0, ctx + ' histogram bin')
            hist[upper] += count
        audit.equal(sum(hist.values()), sample['batches'], ctx + ' driver histogram count')
        for p in (50, 99):
            audit.equal(sample[f'p{p}_us'], quantile(hist, p), ctx + ' driver quantile')
        pooled.update(hist)
        samples.append(sample)
    commands = sum(s['commands'] for s in samples)
    batches = sum(s['batches'] for s in samples)
    wall = (boundaries['wall_end_monotonic_ns'] - boundaries['wall_start_monotonic_ns']) / 1e9
    seconds = samples[0]['seconds'] if nclients == 1 else wall
    server_cpu = boundaries['after']['cpu_ns'] - boundaries['before']['cpu_ns']
    client_cpu = 0
    audit.equal(boundaries['wall_seconds'], wall, ctx + ' raw wall')
    audit.equal(boundaries['server_cpu_ns'], server_cpu, ctx + ' raw server CPU')
    for client in clients:
        cpu = client['after']['cpu_ns'] - client['before']['cpu_ns']
        audit.equal(client['cpu_ns'], cpu, ctx + ' client CPU difference')
        client_cpu += cpu
        for endpoint in ('before', 'after'):
            check_smaps(audit, client[endpoint], ctx + ' client ' + endpoint)
    memory = {}
    for endpoint in ('before', 'after'):
        memory[endpoint] = check_smaps(audit, boundaries[endpoint], ctx + ' server ' + endpoint)
    values = dict(commands_per_second=commands / seconds, cpu_ns=server_cpu / commands,
        p99_us=quantile(pooled, 99), client_cpu_ns_per_command=client_cpu / commands,
        total_cpu_ns_per_command=(server_cpu + client_cpu) / commands)
    for field in ('rss_kib', 'pss_kib'):
        values[field] = boundaries['after'][field]
        values['client_' + field] = sum(c['after'][field] for c in clients)
        values['total_' + field] = values[field] + values['client_' + field]
    for key, value in values.items():
        audit.equal(row[key], value, ctx + ' recomputed ' + key)
        if not functional:
            audit.check(math.isfinite(value) and value > 0, ctx + ' positive measured ' + key)
    for field, value in [('commands', commands), ('batches', batches), ('seconds', seconds), ('p50_us', quantile(pooled, 50))]:
        audit.equal(row[field], value, ctx + ' raw total ' + field)
    audit.equal(sum(pooled.values()), batches, ctx + ' pooled count')
    time_met = all(s['seconds'] >= (.001 if functional else 3) for s in samples)
    sample_met = all(s['batches'] >= (1 if functional else 1000) for s in samples)
    audit.equal(row['time_target_met'], time_met, ctx + ' time flag')
    audit.equal(row['minimum_batches_met'], sample_met, ctx + ' sample flag')
    quality = time_met and sample_met
    audit.equal(row['reporting_gates_passed'], True if functional else quality, ctx + ' reporting gate')
    if not functional and not quality:
        audit.report['quality_failures'].append(dict(panel=panel, ordinal=row['ordinal'], label=case['label'], role=row['role'],
            sample_seconds=[s['seconds'] for s in samples], sample_batches=[s['batches'] for s in samples]))
    audit.equal(row['final_state_verified'], all(s['final_state_verified'] for s in samples), ctx + ' final-state linkage')
    durable = case['mode'] != 'memory'
    audit.equal(row['reopen_verified'], durable, ctx + ' durable reopen flag')
    if durable:
        audit.equal(row['reopen_kind'], 'service SIGKILL then open', ctx + ' reopen scope')
        for i in range(nclients):
            audit.equal(json.loads(arc.read(raw + f'/driver-reopen-{i}.log')), {'reopen_verified': True}, ctx + ' raw reopen')
            receipt = arc.obj(raw + f'/driver-reopen-{i}.json')
            audit.equal(receipt['resp_version'], case['resp_version'], ctx + ' reopen protocol')
            audit.equal(receipt['mget_keys'], case['mget_keys'], ctx + ' reopen width')
    audit.equal(row['observed_topology'], 'isolated', ctx + ' topology')
    audit.check(threads['before']['finished_monotonic_ns'] <= boundaries['wall_start_monotonic_ns'] and
                threads['after']['started_monotonic_ns'] >= boundaries['wall_end_monotonic_ns'], ctx + ' untimed thread sampling')
    thread_counts = {}
    for endpoint in ('before', 'after'):
        snap = threads[endpoint]
        audit.equal(snap['read_errors'], [], ctx + ' thread read errors')
        audit.equal(snap['server_cpus'], resource['server_cpus'], ctx + ' declared affinity')
        audit.equal(snap['validation']['valid'], True, ctx + ' existing thread validation')
        audit.equal([t['comm'] for t in snap['threads'] if t['comm'].startswith('nazo-io-')], [], ctx + ' single-reactor workers')
        main = [t for t in snap['threads'] if t['tid'] == snap['pid']]
        audit.equal(len(main), 1, ctx + ' main thread count')
        audit.equal(main[0]['affinity'], resource['server_cpus'], ctx + ' main affinity')
        for t in snap['threads']:
            audit.equal(t['stat'], raw_stat(t['stat_raw']), ctx + ' raw thread stat')
        thread_counts[endpoint] = len(snap['threads'])
    return dict(values=values, quality=quality, row_ordinal=row['ordinal'],
                commands=commands, batches=batches, seconds=seconds,
                minimum_client_seconds=min(s['seconds'] for s in samples),
                minimum_client_batches=min(s['batches'] for s in samples),
                memory=memory, thread_counts=thread_counts,
                durable_reopen=durable, wire_sha256=row['wire_sha256'])


def main(args, audit):
    actual_sha = file_sha(args.archive)
    audit.report['archive'] = dict(name=args.archive.name, bytes=args.archive.stat().st_size, sha256=actual_sha)
    if args.sha256:
        audit.equal(actual_sha, args.sha256, 'expected archive SHA256')
    arc = Archive(args.archive, audit)
    declaration, result = arc.obj('declaration.json'), arc.obj('result.json')
    audit.report['result_status'] = result['status']
    audit.report['result_failure'] = result.get('failure')
    audit.equal(declaration['timed_ms'], 3000, 'frozen measured time')
    audit.equal(declaration['min_batches_per_client'], 1000, 'frozen minimum batches')
    audit.equal(declaration['aa_bounds'], BOUNDS, 'frozen AA bounds')
    audit.equal(declaration['aa_first_roles'], list('ABBAAB'), 'frozen AA order')
    audit.equal(declaration['ab_first_roles'], list('ABBAAB'), 'frozen AB order')
    audit.equal(declaration['refs']['baseline']['commit'], BASE, 'frozen baseline')
    audit.equal(declaration['refs']['framing']['commit'], CANDIDATE, 'frozen candidate')
    for role in ('baseline', 'framing'):
        audit.equal(declaration['refs'][role]['tree'], TREES[role], 'frozen tree ' + role)
    cases = frozen_cases()
    declared_geometry = [{k: c[k] for k in GEOMETRY_KEYS} for c in declaration['cases']]
    audit.equal(declared_geometry, cases, 'independently reconstructed 21-case geometry')
    resources = declaration['resources']
    audit.report['resources'] = resources
    audit.equal(resources['topology'], 'isolated', 'declared isolated topology')
    audit.check(set(resources['server_cpus']).isdisjoint(resources['client_cpus']), 'disjoint CPU masks')
    audit.equal(len(resources['server_cpus']), 1, 'one server CPU')
    audit.equal(len(resources['client_cpus']), 1, 'one shared client CPU')
    groups = resources['selected_physical_groups']
    audit.check(len(groups) == 2 and set(groups[0]['observed_siblings']).isdisjoint(groups[1]['observed_siblings']), 'observed physical isolation')
    all_metrics = {}
    wire_shas = set()
    for panel in ('baseline-smoke', 'candidate-smoke', 'all-cases-aa', 'all-cases-ab'):
        functional = panel.endswith('smoke')
        config = arc.obj('configs/' + panel + '.json')
        identity = arc.obj('runs/' + panel + '/identity.json')
        audit.equal(identity['config'], config, panel + ' config identity')
        audit.equal(config['aa_bounds'], BOUNDS, panel + ' AA bounds')
        audit.equal(config['milliseconds'], 3000, panel + ' configured measured target')
        selected = [cases[2], cases[6], cases[8]] if functional else cases
        roles = (('baseline_a', 'baseline_b') if panel in ('baseline-smoke', 'all-cases-aa') else
                 ('candidate_a', 'candidate_b') if panel == 'candidate-smoke' else ('baseline', 'candidate'))
        audit.equal(list(config['roles']), list(roles), panel + ' roles')
        if panel == 'all-cases-aa':
            audit.equal(config['roles'][roles[0]], config['roles'][roles[1]], panel + ' identical source manifest')
        rows = arc.lines('runs/' + panel + '/runs.jsonl')
        order = []
        for case in selected:
            for pair, first in enumerate([0] if functional else FIRST):
                for slot in (first, 1 - first):
                    order.append((case, pair, roles[slot]))
        audit.equal(len(rows), len(order), panel + ' complete rows')
        done = arc.obj('runs/' + panel + '/completion.json')
        audit.equal(done['complete'], True, panel + ' completion')
        audit.equal(done['rows'], len(order), panel + ' completion row count')
        reconstructed = {}
        for ordinal, row in enumerate(rows):
            if ordinal >= len(order):
                audit.check(False, panel + ' unexpected row')
                continue
            case, pair, role = order[ordinal]
            audit.equal(row['ordinal'], ordinal, panel + ' ordinal')
            audit.equal(row['pair'], pair, panel + ' pair')
            audit.equal(row['role'], role, panel + ' balanced order')
            audit.equal({k: row['case'][k] for k in GEOMETRY_KEYS}, case, panel + ' row geometry')
            audit.equal(row['functional_only'], functional, panel + ' functional flag')
            audit.equal(row['server_manifest'], config['roles'][role], panel + ' row source identity')
            for key in ('surface', 'mode', 'workload', 'pipeline', 'resp_version', 'value_bytes'):
                audit.equal(row[key], case[key], panel + ' concrete ' + key)
            audit.equal(row['keys_per_client'], 64, panel + ' actual 64 keys')
            audit.equal(row['mget_keys'], case['mget_keys'] if case['workload'] == 'mget' else None, panel + ' actual width')
            data = audit_row(audit, arc, panel, row, case, resources, functional)
            reconstructed[(case['label'], pair, role)] = data
            wire_shas.add(data['wire_sha256'])
        audit.report['panels'][panel] = dict(rows=len(rows), expected_rows=len(order), functional_only=functional,
            durable_reopen=sum(d['durable_reopen'] for d in reconstructed.values()),
            minimum_client_seconds=min(d['minimum_client_seconds'] for d in reconstructed.values()),
            minimum_client_batches=min(d['minimum_client_batches'] for d in reconstructed.values()),
            row_details=[dict(label=label, pair=pair, role=role, **value) for (label, pair, role), value in reconstructed.items()])
        if functional:
            continue
        saved = arc.obj('runs/' + panel + '/paired-summary.json')
        saved_cases = {c['label']: c for c in saved['cases']}
        audit.equal(list(saved_cases), [c['label'] for c in cases], panel + ' saved case completeness')
        overall = True
        for case in cases:
            label = case['label']
            pairs = []
            absolute = {role: defaultdict(list) for role in roles}
            for pair in range(6):
                arms = [reconstructed[(label, pair, role)] for role in roles]
                ratios = {metric: arms[1]['values'][metric] / arms[0]['values'][metric] for metric in METRICS}
                quality = all(arm['quality'] for arm in arms)
                observed_order = [roles[index] for index in (FIRST[pair], 1 - FIRST[pair])]
                saved_pair = saved_cases[label]['pairs'][pair]
                audit.equal(saved_pair['pair'], pair, panel + label + ' saved pair')
                audit.equal(saved_pair['order'], observed_order, panel + label + ' saved order')
                audit.equal(saved_pair['quality_passed'], quality, panel + label + ' saved quality')
                for metric, value in ratios.items():
                    audit.equal(saved_pair['ratios'][metric], value, panel + label + ' pair ratio ' + metric)
                    for index, role in enumerate(roles):
                        absolute[role][metric].append(arms[index]['values'][metric])
                pairs.append(dict(pair=pair, ratios=ratios, quality=quality))
            medians = {metric: statistics.median(p['ratios'][metric] for p in pairs) for metric in METRICS}
            quality = all(p['quality'] for p in pairs)
            gates = {metric: bounds[0] <= medians[metric] <= bounds[1] for metric, bounds in BOUNDS.items()} if panel.endswith('aa') else {}
            aa_valid = quality and all(gates.values()) if panel.endswith('aa') else all_metrics[label]['all-cases-aa']['passed']
            passed = quality and aa_valid
            overall &= passed
            direction = {metric: sum((p['ratios'][metric] > 1 if metric == 'commands_per_second' else p['ratios'][metric] < 1) for p in pairs) for metric in METRICS}
            for metric, value in medians.items():
                audit.equal(saved_cases[label]['median_ratios'][metric], value, panel + label + ' median ' + metric)
                audit.equal(saved_cases[label]['repeat_direction'][metric], {'improved_pairs': direction[metric], 'pairs': 6}, panel + label + ' direction ' + metric)
            for metric, passed_gate in gates.items():
                gate = saved_cases[label]['gates'][metric]
                audit.equal(gate['passed'], passed_gate, label + ' AA result ' + metric)
                audit.equal(gate['inclusive_bounds'], BOUNDS[metric], label + ' AA unchanged bound ' + metric)
                if not passed_gate:
                    audit.report['aa_failed_metrics'].append(dict(label=label, metric=metric, median_ratio=medians[metric], bounds=BOUNDS[metric]))
            audit.equal(saved_cases[label]['reporting_gates_passed'], quality, panel + label + ' summary quality')
            audit.equal(saved_cases[label]['aa_valid'], aa_valid, panel + label + ' summary AA')
            audit.equal(saved_cases[label]['passed'], passed, panel + label + ' summary eligibility')
            computed = dict(median_ratios=medians, pairs=pairs, quality=quality, passed=passed,
                improved_pairs=direction, gates=gates,
                absolute_medians={role: {m: statistics.median(v) for m, v in metrics.items()} for role, metrics in absolute.items()})
            all_metrics.setdefault(label, {})[panel] = computed
        audit.equal(saved['passed'], overall, panel + ' overall summary')
    audit.equal(len(wire_shas), 1, 'one unchanged wire ELF identity across every row')
    audit.report['cases'] = all_metrics
    audit.report['measured_rows'] = sum(p['rows'] for p in audit.report['panels'].values() if not p['functional_only'])
    audit.report['functional_rows'] = sum(p['rows'] for p in audit.report['panels'].values() if p['functional_only'])
    audit.equal(audit.report['measured_rows'], 504, 'all 504 measured rows')
    audit.equal(audit.report['functional_rows'], 12, 'all 12 functional rows')
    audit.equal(result['status'], 'completed_valid_pairs' if all(c['all-cases-ab']['passed'] for c in all_metrics.values()) else 'completed_diagnostic_aa', 'result status reflects independent quality')
    for arm in ('baseline', 'candidate'):
        for suite, expected_count in [('network_semantics', 101), ('tracking_tcp', 45), ('framing_wire_cases', 36)]:
            root = 'correctness/' + arm + '-' + suite
            data = arc.obj(root + '/report.json')
            cases_seen = data['cases']
            audit.equal(data['complete'], True, root + ' complete')
            audit.equal(len(cases_seen), expected_count, root + ' count')
            audit.check(all(c['status'] == 'passed' for c in cases_seen), root + ' all cases passed')
            audit.report['correctness'][arm + '-' + suite] = dict(cases=len(cases_seen), complete=data['complete'], counts=data['counts'])
            if suite == 'framing_wire_cases':
                commands = exchanges = 0
                for mode in ('memory', 'write', 'sync'):
                    for protocol in (2, 3):
                        ncommands, nexchanges = audit_wire(audit, arc, root + '/' + mode + '-resp' + str(protocol), protocol)
                        commands += ncommands
                        exchanges += nexchanges
                audit.equal(commands, 786, root + ' independently replayed commands')
                audit.equal(exchanges, 276, root + ' independently checked exchanges')
                audit.equal(data['commands'], commands, root + ' report commands')
                audit.equal(data['exchanges'], exchanges, root + ' report exchanges')
    return audit


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--archive', required=True, type=Path)
    parser.add_argument('--sha256', help='Expected SHA256 from the download receipt, if supplied')
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    audit = Audit()
    try:
        main(args, audit)
    except Exception as error:
        audit.errors.append(dict(unhandled_type=type(error).__name__, message=str(error), traceback=traceback.format_exc()))
    audit.report['checks'] = audit.checks
    audit.report['integrity_errors'] = audit.errors
    audit.report['integrity_passed'] = not audit.errors
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(audit.report, indent=2, ensure_ascii=False) + '\n')
    print(json.dumps(dict(checks=audit.checks, integrity_errors=len(audit.errors), first_errors=audit.errors[:5],
        measured_rows=audit.report.get('measured_rows'), functional_rows=audit.report.get('functional_rows'),
        aa_failed_metrics=audit.report['aa_failed_metrics'], quality_failures=len(audit.report['quality_failures'])), ensure_ascii=False))
    raise SystemExit(1 if audit.errors else 0)
