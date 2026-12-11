#!/usr/bin/env python3
"""Independent numerical audit of the frozen PR158 script-cache experiment.

Only Python's standard library is used. No producer analyzer, validator, or
product is imported or executed. A verified receipt means that the retained
evidence follows its original protocol; it does not mean that A/A passed or
that the candidate improved performance. Source/ELF/actual-command/reopen
binding is the complementary cache_source.py audit's separate responsibility.
"""
import argparse
from collections import Counter
import csv
import datetime as dt
import hashlib
import json
import math
from pathlib import Path
import random
import re
import subprocess
import sys

STUDY_COMMIT = '8296a96a765ca69299c813faebf34803cc509bbe'
PROTOCOL_FILE = 'tools/redis_compat/cache_protocol.json'
PROTOCOL_RAW_SHA256 = 'b233b4a923d263b7ea4cd76dfae865511a322bb02fb7e9cf2129d95b3ae97641'
PROTOCOL_CANONICAL_SHA256 = '8214cb5551c39f599a509ff8abdbb11defad5a13ac0396c9b6cb8a5fe4b4db76'
NS = 1_000_000_000
CASE = ('path', 'mode', 'workload')
PLAN = ('cell', 'path', 'mode', 'workload', 'block', 'role')
PRIMARY = ('commands_per_second', 'cpu_ns_per_public_command',
           'target_cpu_ns_per_public_command', 'p99_us')
HISTORY = ('history_fill', 'history_pin', 'history_refill', 'history_evict',
           'history_flush', 'history_idle', 'history_reseed')
EXPECTED_CPU = {'driver_before_ns', 'driver_after_ns', 'driver_ns',
                'server_before_ns', 'server_after_ns', 'server_ns', 'total_ns'}


class EvidenceError(ValueError):
    pass


class Audit:
    def __init__(self):
        self.checks = 0
        self.findings = []

    def check(self, condition, message):
        self.checks += 1
        if not condition:
            raise EvidenceError(message)

    def uint(self, value, label, minimum=0):
        self.check(type(value) is int and value >= minimum, label + ': expected nonnegative integer')
        return value

    def number(self, value, label):
        self.check(type(value) in (int, float) and math.isfinite(value) and value >= 0,
                   label + ': expected finite nonnegative number')
        return value

    def failure(self, where, error):
        self.findings.append({'where': where, 'error': str(error)})


def canonical(value):
    return json.dumps(value, sort_keys=True, separators=(',', ':'), ensure_ascii=True).encode()


def digest(path):
    result = hashlib.sha256()
    with Path(path).open('rb') as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b''):
            result.update(block)
    return result.hexdigest()


def parse(text):
    def pairs(items):
        value = {}
        for key, item in items:
            if key in value:
                raise EvidenceError('duplicate JSON key: ' + key)
            value[key] = item
        return value

    def constant(value):
        raise EvidenceError('nonfinite JSON token: ' + value)
    return json.loads(text, object_pairs_hook=pairs, parse_constant=constant)


def read(path):
    return parse(Path(path).read_text())


def write(path, value):
    Path(path).write_text(json.dumps(value, sort_keys=True, indent=2, allow_nan=False) + '\n')


def load_protocol(evidence, repository, audit):
    result = subprocess.run(['git', '-C', str(repository), 'show', STUDY_COMMIT + ':' + PROTOCOL_FILE],
                            stdout=subprocess.PIPE, stderr=subprocess.PIPE, check=False, timeout=30)
    audit.check(result.returncode == 0, 'native Git cannot read the frozen study protocol')
    raw = result.stdout
    audit.check(len(raw) == 8987 and hashlib.sha256(raw).hexdigest() == PROTOCOL_RAW_SHA256,
                'frozen native-Git protocol bytes differ')
    retained = Path(evidence) / 'common/cache_protocol.json'
    audit.check(retained.read_bytes() == raw, 'retained protocol differs from the frozen native-Git input')
    protocol = parse(raw)
    audit.check(hashlib.sha256(canonical(protocol)).hexdigest() == PROTOCOL_CANONICAL_SHA256,
                'frozen canonical protocol fingerprint differs')
    return protocol


def inventory(protocol):
    cases = []
    for path in protocol['paths']:
        cases.extend({'path': path, 'mode': 'memory', 'workload': workload}
                     for workload in protocol['memory_workloads'])
    for mode in ('write', 'sync'):
        for path in protocol['paths']:
            cases.extend({'path': path, 'mode': mode, 'workload': workload}
                         for workload in protocol['durable_workloads'])
    return cases


def schedule(protocol):
    # Reconstruct the original public randomization. This does not import the
    # producer's plan() or introduce the newer demand study's order-stratum gate.
    cases = inventory(protocol)
    generator = random.Random(15806)
    rows = []
    for block in range(6):
        indices = list(range(len(cases)))
        generator.shuffle(indices)
        for index in indices:
            order = ('parent', 'peer') if (block + index) % 2 == 0 else ('peer', 'parent')
            for role in order:
                rows.append({'cell': len(rows), **cases[index], 'block': block, 'role': role})
    return rows


def phase_inventory(path, mode, workload):
    names = ['open', 'setup']
    if workload == 'cache_get_catalog':
        names.append('catalog')
    elif workload == 'cache_history':
        names.extend(HISTORY)
    elif workload not in ('cache_get', 'cache_unique'):
        names.append('preload')
    names += ['cold', 'warmup', 'measure', 'verify']
    if path == 'embedded':
        names.append('native_verify')
    names.append('close')
    if path == 'embedded' and mode != 'memory':
        names += ['reopen', 'reopen_close']
    return names


def trace_counts(workload, first_tick, commands):
    if workload in ('cache_get', 'cache_get_catalog'):
        return {'get': commands}
    if workload == 'cache_unique':
        return {'eval': commands}
    if workload != 'cache_probe':
        return {'evalsha': commands}
    names = ('evalsha', 'exists_hit', 'evalsha_miss', 'eval', 'exists_miss', 'evalsha_miss')
    result = Counter()
    # Closed-form residue counts preserve tick 0 / 1..32 / 33.. continuity
    # without constructing a synthetic million-command trace.
    for residue, name in enumerate(names):
        count = (first_tick + commands - 1 - residue) // 6 - (first_tick - 1 - residue) // 6
        result[name] += count
    return {name: count for name, count in result.items() if count}


def phase_counts(name, workload, measured):
    if name == 'setup':
        return {'set': 1}
    if name == 'catalog':
        return {'command': 1, 'command_count': 1}
    if name == 'preload':
        if workload.startswith('cache_pinned'):
            return {'script_load': int(workload.removeprefix('cache_pinned'))}
        return {'script_load': 128, 'eval': 500} if workload == 'cache_mixed' else {'eval': 500}
    if name in ('history_fill', 'history_refill', 'history_evict'):
        return {'eval': 500}
    if name == 'history_pin':
        return {'script_load': 500}
    if name == 'history_flush':
        return {'flush': 1, 'exists_miss': 1}
    if name == 'history_reseed':
        return {'eval': 1}
    if name == 'cold':
        return trace_counts(workload, 0, 1)
    if name == 'warmup':
        return trace_counts(workload, 1, 32)
    if name == 'measure':
        return trace_counts(workload, 33, measured)
    if name in ('verify', 'reopen'):
        return {'get': 1}
    return {}


def frequency(raw, expected, audit, label):
    audit.check(isinstance(raw, list), label + ': histogram is not an array')
    previous, total, weighted = -1, 0, 0
    bins = {}
    for index, item in enumerate(raw):
        audit.check(isinstance(item, list) and len(item) == 2, label + ': malformed bin')
        ns = audit.uint(item[0], label + ': bin latency')
        count = audit.uint(item[1], label + ': bin frequency', 1)
        audit.check(ns > previous, label + ': bins are not strictly increasing/unique')
        previous = ns
        total += count
        weighted += ns * count
        bins[ns] = count
    audit.check(total == expected, label + ': complete frequency count differs')
    return bins


def distribution(bins):
    ordered = sorted(bins.items())
    total = sum(count for _, count in ordered)
    result = {'samples': total, 'bins': len(ordered), 'sum_ns': sum(ns * count for ns, count in ordered),
              'histogram_sha256': hashlib.sha256(canonical([[ns, count] for ns, count in ordered])).hexdigest(),
              'p50_ns': None, 'p99_ns': None, 'max_ns': None,
              'p99_reporting_floor': 10000, 'p99_reporting_floor_met': total >= 10000,
              'p99_scope': 'reporting floor met' if total >= 10000 else 'descriptive only; insufficient per-population tail samples'}
    if total:
        for label, percentile in (('p50_ns', 50), ('p99_ns', 99)):
            rank = (total * percentile + 99) // 100
            cumulative = 0
            for ns, count in ordered:
                cumulative += count
                if cumulative >= rank:
                    result[label] = ns
                    break
        result['max_ns'] = ordered[-1][0]
    return result


def process_cpu(raw, path, audit, label):
    audit.check(isinstance(raw, dict) and set(raw) == EXPECTED_CPU, label + ': CPU field inventory differs')
    driver_before = audit.uint(raw['driver_before_ns'], label + ': driver CPU before')
    driver_after = audit.uint(raw['driver_after_ns'], label + ': driver CPU after', driver_before)
    driver = audit.uint(raw['driver_ns'], label + ': driver CPU delta')
    audit.check(driver == driver_after - driver_before, label + ': driver CPU differs from raw counters')
    if path == 'embedded':
        audit.check(all(raw[name] is None for name in ('server_before_ns', 'server_after_ns', 'server_ns')),
                    label + ': embedded CPU must be one process, not two')
        server = 0
    else:
        start = audit.uint(raw['server_before_ns'], label + ': server CPU before')
        end = audit.uint(raw['server_after_ns'], label + ': server CPU after', start)
        server = audit.uint(raw['server_ns'], label + ': server CPU delta')
        audit.check(server == end - start, label + ': server CPU differs from raw counters')
    total = audit.uint(raw['total_ns'], label + ': total CPU')
    audit.check(total == driver + server, label + ': unique-process CPU is double counted or omitted')
    return {'driver': driver, 'server': server, 'total': total,
            'target': driver if path == 'embedded' else server}


def process_memory(raw, path, audit, label):
    audit.check(isinstance(raw, dict) and set(raw) == {'driver', 'server'}, label + ': memory ownership differs')
    for owner in ('driver', 'server'):
        if owner == 'server' and path == 'embedded':
            audit.check(raw[owner] is None, label + ': embedded memory counted twice')
            continue
        item = raw[owner]
        audit.check(isinstance(item, dict) and set(item) == {'rss_kib', 'pss_kib', 'threads'},
                    label + ': memory field inventory differs')
        for name in ('rss_kib', 'pss_kib', 'threads'):
            audit.uint(item[name], label + ': ' + owner + ' ' + name)
        audit.check(item['pss_kib'] <= item['rss_kib'], label + ': PSS exceeds RSS')
    return raw


def server_observation(server, audit, label):
    times = [audit.uint(server[name], label + ': ' + name) for name in
             ('before_spawn_ns', 'after_spawn_ns', 'ready_ns', 'before_shutdown_ns', 'closed_ns')]
    audit.check(times == sorted(times), label + ': lifetime chronology reversed')
    ready, shutdown = times[2] - times[0], times[4] - times[3]
    audit.check(server['spawn_to_public_ready_ns'] == ready and server['shutdown_ns'] == shutdown,
                label + ': durations differ from raw monotonic clocks')
    memory = {}
    for edge in ('after_ready', 'before_shutdown'):
        smaps, status = server['smaps_' + edge], server['status_' + edge]
        snapshot = {}
        for field, text, pattern in (
                ('rss_kib', smaps, r'^Rss:\s+(\d+)\s+kB$'),
                ('pss_kib', smaps, r'^Pss:\s+(\d+)\s+kB$'),
                ('threads', status, r'^Threads:\s+(\d+)$')):
            found = re.findall(pattern, text, re.M)
            audit.check(len(found) == 1, label + ': original /proc ' + field + ' inventory differs')
            snapshot[field] = int(found[0])
        audit.check(snapshot['pss_kib'] <= snapshot['rss_kib'], label + ': original server PSS exceeds RSS')
        memory[edge] = snapshot
    return {'lifetime_ns': times[-1] - times[0], 'spawn_to_public_ready_ns': ready,
            'shutdown_ns': shutdown, 'memory': memory,
            'scope': 'Whole observed server process, including readiness/shutdown; never added to inner CPU or subtracted as cache-only memory.'}


def phase_observation(raw, expected, path, audit):
    name = raw['name']
    wall = audit.uint(raw['wall_ns'], name + ': wall')
    cpu = process_cpu(raw['cpu'], path, audit, name)
    for edge in ('memory_before', 'memory_after'):
        process_memory(raw[edge], path, audit, name + ': ' + edge)
    commands = audit.uint(raw['commands'], name + ': command count')
    audit.check(commands == sum(expected.values()) and set(raw['kinds']) == set(expected),
                name + ': public command or kind inventory differs')
    lua = audit.uint(raw['successful_lua_commands'], name + ': successful Lua count')
    audit.check(lua == expected.get('eval', 0) + expected.get('evalsha', 0),
                name + ': Lua executions count LOAD, misses, or omit acknowledged work')
    all_bins, kinds = Counter(), {}
    for kind, wanted in expected.items():
        item = raw['kinds'][kind]
        audit.check(audit.uint(item['samples'], name + '/' + kind + ': samples') == wanted
                    and audit.uint(item['checked_replies'], name + '/' + kind + ': checked replies') == wanted,
                    name + '/' + kind + ': unchecked or missing replies')
        bins = frequency(item['histogram_ns'], wanted, audit, name + '/' + kind)
        all_bins.update(bins)
        kinds[kind] = distribution(bins)
    combined = distribution(all_bins)
    audit.check(combined['samples'] == commands and combined['sum_ns'] <= wall,
                name + ': serial request latency exceeds the phase or omits commands')
    if name == 'history_idle':
        audit.check(wall >= 500_000_000, 'history idle shorter than the frozen 500ms')
    return {'name': name, 'wall_ns': wall, 'cpu': cpu, 'cpu_raw': raw['cpu'],
            'commands': commands, 'successful_lua_commands': lua, 'distribution': combined, 'kinds': kinds,
            'retained_samples_bytes': audit.uint(raw['retained_samples_bytes'], name + ': retained observation buffer'),
            'memory_before': raw['memory_before'], 'memory_after': raw['memory_after']}


def validate_cell(row, expected, protocol, audit):
    audit.check(all(row[field] == expected[field] for field in PLAN), 'row differs from frozen randomized plan')
    audit.check(row['status'] == 'ok', 'partial/failed row cannot enter numerical evidence')
    report = row['result']
    audit.check(report['schema'] == 'pr158.lua-cache-bench.v1' and report['status'] == 'ok', 'driver result incomplete')
    audit.check(all(report[field] == expected[field] for field in CASE), 'driver case differs')
    path, mode, workload = (expected[field] for field in CASE)
    audit.check(report['protocol'] == 'RESP2' and report['resp'] == 2 and report['seed'] == 15806,
                'protocol, RESP version, or deterministic seed differs')
    audit.check(report['requested_seconds'] == 5 and report['requested_min_commands'] == 10000
                and report['cold_commands'] == 1 and report['warmup_commands'] == 32,
                'prospective duration/count settings differ')
    audit.check(report['all_replies_verified'] is True, 'not every public reply was checked')
    driver_pid = audit.uint(report['pids']['driver'], 'driver PID', 1)
    if path == 'embedded':
        audit.check(report['pids']['server'] is None and row['server'] is None, 'embedded process ownership differs')
    else:
        server_pid = audit.uint(report['pids']['server'], 'server PID', 1)
        audit.check(server_pid != driver_pid and row['server']['pid'] == server_pid, 'TCP CPU process ownership differs')
    names = phase_inventory(path, mode, workload)
    audit.check([item['name'] for item in report['phases']] == names, 'missing/duplicated/reordered lifecycle phase')
    raw = {item['name']: item for item in report['phases']}
    measured = audit.uint(raw['measure']['commands'], 'measured public ACKs', 10000)
    audit.check(audit.uint(raw['measure']['wall_ns'], 'measure wall') >= 5 * NS,
                'measure did not satisfy both five seconds and 10000 ACKs')
    phases = {name: phase_observation(raw[name], phase_counts(name, workload, measured), path, audit) for name in names}
    life = report['lifecycle']
    wall = audit.uint(life['wall_ns'], 'whole driver wall')
    life_cpu = process_cpu(life['cpu'], path, audit, 'whole driver')
    for edge in ('memory_before', 'memory_after'):
        process_memory(life[edge], path, audit, 'whole driver ' + edge)
    audit.check(sum(item['wall_ns'] for item in phases.values()) <= wall,
                'whole driver lifecycle omits phase time or observer overhead')
    for owner in ('driver',) if path == 'embedded' else ('driver', 'server'):
        previous = life['cpu'][owner + '_before_ns']
        for name in names:
            audit.check(previous <= raw[name]['cpu'][owner + '_before_ns'], 'phase CPU clocks overlap or reverse: ' + owner)
            previous = raw[name]['cpu'][owner + '_after_ns']
        audit.check(previous <= life['cpu'][owner + '_after_ns'], 'whole CPU does not contain every phase: ' + owner)
    ordinary = workload in ('cache_get', 'cache_get_catalog')
    successful_lua = sum(item['successful_lua_commands'] for item in phases.values())
    terminal = None if ordinary else successful_lua
    if not ordinary:
        audit.uint(report['expected_counter'], 'terminal counter')
        audit.uint(report['final_nonce'], 'final nonce')
    audit.check(report['expected_counter'] == terminal and report['final_nonce'] == terminal,
                'terminal counter/nonce omits cold, warmup, history, or phase-continuing Lua work')
    audit.check(report['final_value'] == (protocol['ordinary_value'] if ordinary else str(terminal)), 'final native value differs')
    audit.check(report['catalog_verified'] is (workload == 'cache_get_catalog'), 'COMMAND initialization claim differs')
    audit.check(report['connection_info_commands'] == (1 if path == 'tcp' else 0), 'connection INFO accounting differs')
    fixture = audit.uint(report['script_fixture_capacity_bytes'], 'retained script fixture buffer')
    outer = row['cell_lifecycle']
    outer_wall = audit.uint(outer['wall_ns'], 'outer cell wall')
    audit.check(wall <= outer_wall <= 180 * NS, 'outer wall omits lifecycle or exceeds fixed cell deadline')
    runner_before = audit.uint(outer['parent_cpu_before_ns'], 'runner CPU before')
    runner_after = audit.uint(outer['parent_cpu_after_ns'], 'runner CPU after', runner_before)
    child_seconds = 0.0
    for component in ('user_seconds', 'system_seconds'):
        before = audit.number(outer['children_cpu_before'][component], 'child-family CPU before')
        after = audit.number(outer['children_cpu_after'][component], 'child-family CPU after')
        audit.check(after >= before, 'child-family cumulative CPU moved backwards')
        child_seconds += after - before
    children_ns = child_seconds * NS
    audit.check(children_ns + 1_000_000 >= life_cpu['total'],
                'outer waited-child CPU omits inner work (original 1ms rusage rounding allowance)')
    measure = phases['measure']
    q = measure['distribution']
    total_cpu, target_cpu = measure['cpu']['total'], measure['cpu']['target']
    audit.check(total_cpu > 0 and target_cpu > 0, 'main measured CPU is unobserved')
    metrics = {'commands_per_second': measured * 1e9 / measure['wall_ns'],
               'cpu_ns_per_public_command': total_cpu / measured,
               'target_cpu_ns_per_public_command': target_cpu / measured,
               'driver_cpu_ns_per_public_command': measure['cpu']['driver'] / measured,
               'successful_lua_per_second': measure['successful_lua_commands'] * 1e9 / measure['wall_ns'],
               'all_public_work_cpu_ns_per_successful_lua': (total_cpu / measure['successful_lua_commands'])
                    if measure['successful_lua_commands'] else None,
               'p50_us': q['p50_ns'] / 1000, 'p99_us': q['p99_ns'] / 1000, 'max_us': q['max_ns'] / 1000,
               'driver_lifecycle.wall_ns': wall, 'driver_lifecycle.cpu_ns': life_cpu['total'],
               'driver_lifecycle.public_commands': sum(item['commands'] for item in phases.values()) + report['connection_info_commands'],
               'complete_cell.wall_ns': outer_wall, 'complete_cell.children_cpu_ns': children_ns,
               'complete_cell.runner_cpu_ns': runner_after - runner_before,
               'complete_cell.cpu_ns': children_ns + runner_after - runner_before}
    servers = {}
    if path == 'tcp':
        servers['server'] = server_observation(row['server'], audit, 'server')
        audit.check(servers['server']['lifetime_ns'] >= wall, 'server lifetime omits the primary driver lifecycle')
        if mode != 'memory':
            servers['reopen_server'] = server_observation(row['reopen']['server'], audit, 'reopen server')
            audit.check(row['server']['closed_ns'] <= row['reopen']['server']['before_spawn_ns'],
                        'normal reopen overlaps the original server lifetime')
        audit.check(sum(server['lifetime_ns'] for server in servers.values()) <= outer_wall,
                    'outer wall omits server or reopen costs')
        for label, observed in servers.items():
            for key in ('spawn_to_public_ready_ns', 'shutdown_ns'):
                metrics[label + '.' + key] = observed[key]
    for name, phase in phases.items():
        metrics[name + '.wall_ns'] = phase['wall_ns']
        for owner in ('driver', 'server', 'total', 'target'):
            metrics[name + '.' + owner + '_cpu_ns'] = phase['cpu'][owner]
        metrics[name + '.retained_samples_bytes'] = phase['retained_samples_bytes']
        for edge in ('memory_before', 'memory_after'):
            for owner, values in phase[edge].items():
                if values is not None:
                    for field, number in values.items():
                        metrics[f'{name}.{edge}.{owner}.{field}'] = number
    return {**expected, 'measured_commands': measured, 'measured_successful_lua_commands': measure['successful_lua_commands'],
            'terminal_counter': terminal, 'script_fixture_capacity_bytes': fixture,
            'servers': servers,
            'metrics': metrics, 'phases': phases, 'lifecycle': {'wall_ns': wall, 'cpu': life_cpu,
                'cpu_raw': life['cpu'], 'memory_before': life['memory_before'], 'memory_after': life['memory_after']},
            'cell_lifecycle': outer, 'accounting_scope': 'Inner unique-process clocks and outer waited-child CPU are alternative ledgers; never added together. Runner CPU is separate.'}


def median(values):
    if not values or any(value is None for value in values):
        return None
    ordered = sorted(values)
    middle = len(ordered) // 2
    return ordered[middle] if len(ordered) % 2 else (ordered[middle - 1] + ordered[middle]) / 2


def ratio(numerator, denominator):
    if numerator is None or denominator is None or denominator == 0:
        return None
    return numerator / denominator


def near(left, right):
    if left is None or right is None:
        return left is right
    return (type(left) in (int, float) and type(right) in (int, float)
            and math.isfinite(left) and math.isfinite(right)
            and math.isclose(left, right, rel_tol=2e-12, abs_tol=1e-9))


def paired(observations, protocol, comparison, audit):
    result = []
    for case in inventory(protocol):
        matching = [row for row in observations if all(row[field] == case[field] for field in CASE)]
        audit.check(len(matching) == 12, 'case must retain all twelve observations: ' + str(case))
        pairs = []
        keys = None
        for block in range(6):
            rows = [row for row in matching if row['block'] == block]
            audit.check(len(rows) == 2 and {row['role'] for row in rows} == {'parent', 'peer'},
                        'case has duplicate/missing paired role')
            arms = {row['role']: row for row in rows}
            audit.check(set(arms['parent']['metrics']) == set(arms['peer']['metrics']), 'paired metric inventory differs')
            if keys is None:
                keys = set(arms['parent']['metrics'])
            audit.check(keys == set(arms['parent']['metrics']), 'metric inventory changed across blocks')
            ratios = {key: ratio(arms['peer']['metrics'][key], arms['parent']['metrics'][key]) for key in sorted(keys)}
            first = min(rows, key=lambda item: item['cell'])['role']
            pairs.append({'block': block, 'first_role': first,
                          'parent_cell': arms['parent']['cell'], 'peer_cell': arms['peer']['cell'],
                          'parent': arms['parent']['metrics'], 'peer': arms['peer']['metrics'],
                          'peer_over_parent': ratios})
        statistics = {}
        for key in sorted(keys):
            values = [pair['peer_over_parent'][key] for pair in pairs]
            finite_values = [value for value in values if value is not None]
            statistics[key] = {'ratios': values, 'median': median(values),
                               'min': min(finite_values) if finite_values else None,
                               'max': max(finite_values) if finite_values else None,
                               'undefined_pairs': len(values) - len(finite_values),
                               'parent_median': median([pair['parent'][key] for pair in pairs]),
                               'peer_median': median([pair['peer'][key] for pair in pairs])}
        gates = {}
        if comparison == 'AA':
            for metric in PRIMARY:
                low, high = protocol['aa_bounds_peer_over_parent'][metric]
                value = statistics[metric]['median']
                gates[metric] = {'median_peer_over_parent': value, 'lower': low, 'upper': high,
                                 'passed': value is not None and math.isfinite(value) and low <= value <= high}
        order = {}
        for metric in PRIMARY:
            order[metric] = {}
            for first in ('parent', 'peer'):
                values = [pair['peer_over_parent'][metric] for pair in pairs if pair['first_role'] == first]
                audit.check(len(values) == 3, 'the frozen six pairs are not three of each order')
                order[metric][first + '_first'] = {'ratios': values, 'median': median(values)}
        result.append({'case': case, 'pairs': pairs, 'metrics': statistics,
                       'aa_original_gates': gates,
                       'aa_passed': all(item['passed'] for item in gates.values()) if comparison == 'AA' else None,
                       'order_sensitivity': {'scope': 'post-hoc description only; no new acceptance threshold',
                                             'changes_original_gate': False, 'metrics': order}})
    return result


def check_declared_analysis(declared, recomputed, audit):
    """Compare the saved producer summary only after independent recomputation."""
    audit.check(declared['schema'] == 'pr158.lua-cache-analysis.v1' and declared['valid'] is True
                and declared['errors'] == [] and declared['comparison'] == recomputed['comparison'],
                'producer analysis was not a complete valid panel')
    audit.check(declared['expected_rows'] == declared['observed_rows'] == 384,
                'producer analysis dropped or added a cell')
    audit.check(len(declared['cases']) == 32 and len(declared['observations']) == 384,
                'producer summary case/observation inventory differs')
    indexed = {tuple(item['case'][key] for key in CASE): item for item in declared['cases']}
    audit.check(len(indexed) == 32, 'producer summary duplicates a case')
    for case in recomputed['cases']:
        original = indexed[tuple(case['case'][key] for key in CASE)]
        audit.check(original['complete'] is True and original['aa_passed'] is case['aa_passed'],
                    'producer case completeness/AA decision differs')
        audit.check(len(original['pairs']) == 6, 'producer case dropped an adverse pair')
        for key, values in case['metrics'].items():
            audit.check(near(original['median_peer_over_parent'][key], values['median']),
                        'producer paired median differs: ' + str(case['case']) + '/' + key)
        if recomputed['comparison'] == 'AA':
            audit.check(set(original['aa_metrics']) == set(PRIMARY), 'producer AA metric inventory differs')
            for metric, computed in case['aa_original_gates'].items():
                reported = original['aa_metrics'][metric]
                audit.check(reported['passed'] is computed['passed']
                            and reported['lower'] == computed['lower'] and reported['upper'] == computed['upper']
                            and near(reported['median_peer_over_parent'], computed['median_peer_over_parent']),
                            'producer original AA gate differs from independent values')
        for index, pair in enumerate(case['pairs']):
            reported = original['pairs'][index]
            audit.check(reported['block'] == pair['block'] and reported['complete'] is True,
                        'producer pair block order or completeness differs')
            for role in ('parent', 'peer'):
                for key, number in pair[role].items():
                    audit.check(near(reported[role][key], number), 'producer pair contains another measurement: ' + key)
            for key, number in pair['peer_over_parent'].items():
                audit.check(near(reported['ratios'][key], number), 'producer pair ratio differs: ' + key)
    for index, observation in enumerate(recomputed['observations']):
        original = declared['observations'][index]
        audit.check(original['valid'] is True and original['cell'] == observation['cell'], 'producer observation index differs')
        audit.check(original['measured_public_commands'] == observation['measured_commands']
                    and original['measured_successful_lua_commands'] == observation['measured_successful_lua_commands'],
                    'producer observed command denominator differs')
        audit.check(set(original['phase_summary']) == set(observation['phases']), 'producer phase summary inventory differs')
        for name, phase in observation['phases'].items():
            reported = original['phase_summary'][name]
            audit.check(reported['wall_ns'] == phase['wall_ns'] and reported['cpu'] == phase['cpu']
                        and reported['commands'] == phase['commands']
                        and reported['successful_lua_commands'] == phase['successful_lua_commands']
                        and reported['latency_sum_ns'] == phase['distribution']['sum_ns'],
                        'producer phase CPU/wall/count/sum summary differs')
            audit.check(reported['inventory'] == {kind: item['samples'] for kind, item in phase['kinds'].items()}
                        and set(reported['kinds']) == set(phase['kinds']), 'producer phase per-kind inventory differs')
            audit.check(reported['p99_sample_count_gate'] is phase['distribution']['p99_reporting_floor_met'],
                        'producer aggregate tail floor differs')
            for key in ('p50', 'p99', 'max'):
                ns = phase['distribution'][key + '_ns']
                audit.check(near(reported[key + '_us'], None if ns is None else ns / 1000),
                            'producer phase nearest-rank quantile differs')
            for kind, value in phase['kinds'].items():
                declared_kind = reported['kinds'][kind]
                audit.check(declared_kind['samples'] == declared_kind['checked_replies'] == value['samples']
                            and declared_kind['p99_sample_count_gate'] is value['p99_reporting_floor_met']
                            and declared_kind['p99_scope'] == ('reporting floor met' if value['p99_reporting_floor_met'] else 'descriptive only'),
                            'producer kind count/tail qualification differs')
                for key in ('p50', 'p99', 'max'):
                    audit.check(near(declared_kind[key + '_us'], value[key + '_ns'] / 1000),
                                'producer kind nearest-rank quantile differs')
    if recomputed['comparison'] == 'AA':
        failed = [item['case'] for item in recomputed['cases'] if item['aa_passed'] is False]
        audit.check(declared['aa_gate']['ab_allowed'] is (not failed)
                    and declared['aa_gate']['failed_cases'] == failed,
                    'producer aggregate A/A decision differs')
    audit.check(declared['started_ns'] == recomputed['started_ns']
                and declared['finished_ns'] == recomputed['finished_ns'], 'producer analysis chronology differs')


def audit_panel(folder, comparison, protocol, audit):
    meta = read(folder / 'metadata.json')
    audit.check(meta['schema'] == 'pr158.lua-cache-panel.v1' and meta['comparison'] == comparison
                and meta['protocol'] == protocol, 'panel metadata/protocol differs')
    audit.check(not (folder / 'partial.json').exists(), 'partial evidence cannot be accepted as a full panel')
    plan = schedule(protocol)
    audit.check(len(plan) == 384 and read(folder / 'plan.json') == plan, 'original shuffled plan differs')
    started = audit.uint(meta['started_ns'], 'panel started monotonic time')
    observations, previous_ledger = [], None
    with (folder / 'runs.jsonl').open() as stream:
        for index, line in enumerate(stream):
            audit.check(index < len(plan), 'panel contains extra observations')
            row = parse(line)
            for name in ('cell', 'block'):
                audit.uint(row[name], name)
            value = validate_cell(row, plan[index], protocol, audit)
            ledger = row['cell_lifecycle']
            if previous_ledger is not None:
                for field in ('user_seconds', 'system_seconds'):
                    audit.check(ledger['children_cpu_before'][field] == previous_ledger['children_cpu_after'][field],
                                'cumulative child CPU duplicates or omits work between cells')
                audit.check(ledger['parent_cpu_before_ns'] >= previous_ledger['parent_cpu_after_ns'],
                            'collector process CPU reversed within the panel')
            previous_ledger = ledger
            observations.append(value)
    audit.check(len(observations) == 384, 'panel is missing observations')
    complete = read(folder / 'complete.json')
    audit.check(complete['status'] == 'complete' and complete['cells'] == 384 and complete['no_retry'] is True,
                'panel completion receipt differs')
    finished = audit.uint(complete['finished_ns'], 'panel finished monotonic time', started)
    audit.check(sum(item['cell_lifecycle']['wall_ns'] for item in observations) <= finished - started,
                'panel wall clock cannot contain all declared cells')
    if comparison == 'AA':
        for executable in ('driver', 'server'):
            audit.check(meta['identities']['parent']['executables'][executable]['sha256']
                        == meta['identities']['peer']['executables'][executable]['sha256'], 'A/A used distinct declared ELF bytes')
    summary = {'comparison': comparison, 'started_ns': started, 'finished_ns': finished,
               'cells': len(observations), 'observations': observations,
               'cases': paired(observations, protocol, comparison, audit),
               'metadata_sha256': digest(folder / 'metadata.json'), 'runs_sha256': digest(folder / 'runs.jsonl'),
               'plan_sha256': digest(folder / 'plan.json'), 'completion_sha256': digest(folder / 'complete.json'),
               'parent_elf': {name: meta['identities']['parent']['executables'][name]['sha256'] for name in ('driver', 'server')}}
    check_declared_analysis(read(folder.parent / ('cache-' + comparison.lower() + '-analysis.json')), summary, audit)
    return summary


def timestamp(text):
    value = dt.datetime.fromisoformat(text.replace('Z', '+00:00'))
    if value.tzinfo is None:
        raise EvidenceError('coordinator time has no timezone')
    return value


def experiment_outcome(manifest, panels, evidence, audit):
    aa = panels['AA']
    passed = all(case['aa_passed'] for case in aa['cases'])
    audit.check(manifest['cache_aa_gate']['ab_allowed'] is passed, 'manifest A/A decision differs from original independent gates')
    failed = [case['case'] for case in aa['cases'] if not case['aa_passed']]
    audit.check(manifest['cache_aa_gate']['failed_cases'] == failed, 'manifest failed-case inventory differs')
    commands = {}
    for index, command in enumerate(manifest['commands']):
        audit.check(command['name'] not in commands, 'coordinator contains a repeated command/retry')
        commands[command['name']] = (index, command)
    for name in ('cache-aa-panel', 'cache-aa-analysis'):
        command = commands[name][1]
        audit.check(command['exit_code'] == 0 and 'error' not in command
                    and timestamp(command['started']) <= timestamp(command['finished']), 'AA panel/analysis did not complete')
    audit.check(commands['cache-aa-panel'][0] < commands['cache-aa-analysis'][0]
                and timestamp(commands['cache-aa-panel'][1]['finished']) <= timestamp(commands['cache-aa-analysis'][1]['started']),
                'original AA analysis did not follow all AA observations')
    if passed:
        audit.check(manifest['status'] == 'complete' and manifest['cache_ab_started'] is True
                    and manifest['panel_order'] == ['cache-aa', 'cache-ab'] and set(panels) == {'AA', 'AB'},
                    'passed AA must correspond to the declared complete two-panel experiment')
        ab = panels['AB']
        audit.check(aa['finished_ns'] <= ab['started_ns'] and aa['parent_elf'] == ab['parent_elf'],
                    'AB preceded AA completion or changed the parent binary')
        for name in ('cache-ab-panel', 'cache-ab-analysis', 'cache-full-comparison'):
            command = commands[name][1]
            audit.check(command['exit_code'] == 0 and 'error' not in command, 'declared AB stage failed')
        audit.check(commands['cache-aa-analysis'][0] < commands['cache-ab-panel'][0]
                    and timestamp(commands['cache-aa-analysis'][1]['finished']) <= timestamp(commands['cache-ab-panel'][1]['started']),
                    'AB began before the completed original all-case AA analysis')
        return 'complete', True
    audit.check(manifest['status'] == 'inconclusive' and manifest['cache_ab_started'] is False
                and manifest['panel_order'] == ['cache-aa'] and set(panels) == {'AA'},
                'failed AA must retain the full AA-only inconclusive outcome')
    audit.check(not (evidence / 'cache-ab').exists()
                and not any(name.startswith('cache-ab-') or name == 'cache-full-comparison' for name in commands),
                'AB evidence or execution exists after failed AA')
    return 'inconclusive', False


def tables(output, summary):
    # One row per original logical case, with AA and (if present) AB side by side.
    fields = list(CASE)
    for comparison in ('AA', 'AB'):
        fields.append(comparison + '.aa_passed')
        for metric in PRIMARY:
            fields += [comparison + '.' + metric + '.' + suffix for suffix in
                       ('parent_median', 'peer_median', 'median_ratio', 'all_six_ratios', 'parent_first_ratios', 'peer_first_ratios')]
    with (output / 'main-32-cases.csv').open('w', newline='') as stream:
        writer = csv.DictWriter(stream, fields); writer.writeheader()
        for index, aa_case in enumerate(summary.get('panels', {}).get('AA', {}).get('cases', [])):
            row = dict(aa_case['case'])
            for comparison, panel in summary['panels'].items():
                item = panel['cases'][index]
                row[comparison + '.aa_passed'] = item['aa_passed']
                for metric in PRIMARY:
                    value = item['metrics'][metric]; prefix = comparison + '.' + metric + '.'
                    row.update({prefix + 'parent_median': value['parent_median'], prefix + 'peer_median': value['peer_median'],
                                prefix + 'median_ratio': value['median'], prefix + 'all_six_ratios': json.dumps(value['ratios'])})
                    for first in ('parent', 'peer'):
                        row[prefix + first + '_first_ratios'] = json.dumps(item['order_sensitivity']['metrics'][metric][first + '_first']['ratios'])
            writer.writerow(row)
    fields = ['comparison', 'cell', *CASE, 'block', 'role', 'phase', 'wall_ns', 'commands',
              'successful_lua_commands', 'driver_cpu_ns', 'server_cpu_ns', 'total_cpu_ns', 'target_cpu_ns',
              'retained_samples_bytes', 'script_fixture_capacity_bytes', 'p50_ns', 'p99_ns', 'p99_scope', 'kinds_json']
    fields += [edge + '.' + owner + '.' + field for edge in ('memory_before', 'memory_after')
               for owner in ('driver', 'server') for field in ('rss_kib', 'pss_kib', 'threads')]
    with (output / 'phase-observations.csv').open('w', newline='') as stream:
        writer = csv.DictWriter(stream, fields); writer.writeheader()
        for comparison, panel in summary.get('panels', {}).items():
            for observation in panel['observations']:
                for phase in observation['phases'].values():
                    row = {'comparison': comparison, **{key: observation[key] for key in ('cell', *CASE, 'block', 'role')},
                           'phase': phase['name'], 'wall_ns': phase['wall_ns'], 'commands': phase['commands'],
                           'successful_lua_commands': phase['successful_lua_commands'],
                           'retained_samples_bytes': phase['retained_samples_bytes'],
                           'script_fixture_capacity_bytes': observation['script_fixture_capacity_bytes'],
                           'p50_ns': phase['distribution']['p50_ns'], 'p99_ns': phase['distribution']['p99_ns'],
                           'p99_scope': phase['distribution']['p99_scope'], 'kinds_json': json.dumps(phase['kinds'], sort_keys=True)}
                    row.update({owner + '_cpu_ns': number for owner, number in phase['cpu'].items()})
                    for edge in ('memory_before', 'memory_after'):
                        for owner, values in phase[edge].items():
                            if values is not None:
                                row.update({edge + '.' + owner + '.' + field: number for field, number in values.items()})
                    writer.writerow(row)


def compact_summary(summary):
    """Remove duplicate scalar copies while retaining every observation/pair.

    All phase values remain in observations, linked by each pair's cell IDs.
    Every metric still retains all six ratios plus descriptive summaries.
    Main metrics also keep explicit parent/peer values in each pair.
    """
    for panel in summary.get('panels', {}).values():
        for case in panel['cases']:
            for pair in case['pairs']:
                for field in ('parent', 'peer', 'peer_over_parent'):
                    pair[field] = {name: pair[field][name] for name in PRIMARY}
        for observation in panel['observations']:
            observation['metrics'] = {name: value for name, value in observation['metrics'].items()
                                      if '.' not in name or name.startswith(('driver_lifecycle.', 'complete_cell.', 'server.', 'reopen_server.'))}
    summary['pair_value_location'] = 'Each pair links parent_cell/peer_cell to full phase observations; all phase-metric ratios remain in case.metrics. No histogram bins or redundant flattened phase copies are repeated.'


def run(evidence, repository, output):
    audit = Audit()
    output.mkdir(parents=True, exist_ok=True)
    started = dt.datetime.now(dt.timezone.utc).isoformat()
    summary = {'schema': 'pr158.independent-cache-metric-summary.v1', 'panels': {},
               'scope': 'Original 32-case protocol; all six pairs, all phases and raw CPU/memory/buffer ledgers retained; no new performance acceptance thresholds.'}
    outcome, aa_passed = None, None
    manifest_sha = None
    try:
        protocol = load_protocol(evidence, repository, audit)
        manifest = read(evidence / 'manifest.json'); manifest_sha = digest(evidence / 'manifest.json')
        audit.check(manifest['cache_protocol'] == protocol, 'coordinator protocol differs from frozen input')
        audit.check(manifest['status'] in ('complete', 'inconclusive'), 'experiment did not complete or stop normally at original AA gates')
        summary['panels']['AA'] = audit_panel(evidence / 'cache-aa', 'AA', protocol, audit)
        if (evidence / 'cache-ab').exists():
            summary['panels']['AB'] = audit_panel(evidence / 'cache-ab', 'AB', protocol, audit)
        outcome, aa_passed = experiment_outcome(manifest, summary['panels'], evidence, audit)
        summary.update(study_outcome=outcome, aa_passed=aa_passed,
                       original_profile=protocol['profile'], protocol_canonical_sha256=PROTOCOL_CANONICAL_SHA256,
                       manifest_sha256=manifest_sha)
    except (OSError, ValueError, KeyError, TypeError, OverflowError, subprocess.SubprocessError) as error:
        audit.failure('numerical/protocol audit', error)
    summary['findings'] = audit.findings
    compact_summary(summary)
    write(output / 'summary.json', summary)
    tables(output, summary)
    counts = {comparison: panel['cells'] for comparison, panel in summary['panels'].items()}
    receipt = {'schema': 'pr158.independent-cache-metrics-audit.v1',
               'status': 'verified' if not audit.findings else 'failed', 'checks': audit.checks,
               'findings': audit.findings, 'study_outcome': outcome, 'aa_passed': aa_passed,
               'AAcells': counts.get('AA', 0), 'ABcells': counts.get('AB', 0),
               'started_utc': started, 'finished_utc': dt.datetime.now(dt.timezone.utc).isoformat(),
               'evidence': str(evidence), 'study_commit': STUDY_COMMIT, 'manifest_sha256': manifest_sha,
               'protocol_raw_sha256': PROTOCOL_RAW_SHA256, 'protocol_canonical_sha256': PROTOCOL_CANONICAL_SHA256,
               'auditor_sha256': digest(Path(__file__)),
               'outputs': {name: {'bytes': (output / name).stat().st_size, 'sha256': digest(output / name)}
                           for name in ('summary.json', 'main-32-cases.csv', 'phase-observations.csv')},
               'scope': ['Verified means compliance of numerical evidence, not successful AA or a performance gain.',
                         'No producer analyzer/validator is imported or executed; no product or benchmark is run.',
                         'Every original AA gate uses the same six-pair median and original bounds. Order strata are post-hoc descriptions only.',
                         'Integer histograms are independently reconstructed; no raw histogram or arrival table is copied into this summary.',
                         'Per-kind/phase P99 below 10000 observations is labelled descriptive, even when the overall measured population meets the floor.',
                         'Phase JSON has wall durations and process CPU boundaries, not absolute phase wall timestamps.',
                         'Phase sample allocation/histogram construction lies in whole-driver accounting; RSS/PSS is never reduced to estimated cache-only memory.',
                         'Source, retained ELF bodies, public oracle runs, original stdout/command binding and normal reopen are verified by the separate source audit.',
                         'Successful-Lua denominator is amortized mixed public work. Inner CPU is never added to RUSAGE_CHILDREN.',
                         'Normal Write/Sync reopen does not establish crash or power-loss durability.']}
    write(output / 'receipt.json', receipt)
    return receipt


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--evidence', type=Path, required=True)
    parser.add_argument('--repository', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    receipt = run(args.evidence.resolve(), args.repository.resolve(), args.output.resolve())
    print(json.dumps({key: receipt[key] for key in ('status', 'checks', 'study_outcome', 'aa_passed', 'AAcells', 'ABcells')}))
    return 0 if receipt['status'] == 'verified' else 1


if __name__ == '__main__':
    raise SystemExit(main())
