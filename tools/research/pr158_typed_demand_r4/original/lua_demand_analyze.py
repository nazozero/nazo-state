#!/usr/bin/env python3
"""Stream and independently audit the prospective 54-case on-demand study.

No product is run here. Every observation remains in its original cell file;
only audited scalar summaries enter pairing. Invalid, late, missing, or adverse
observations are never replaced or silently removed from a comparison.
"""
import argparse
from collections import Counter, defaultdict
from decimal import Decimal
import hashlib
import json
import math
from pathlib import Path
import re
import statistics

from lua_evalsha_gate import response

PROTOCOL_PATH = Path(__file__).with_name('demand_protocol.json')
# Set to the canonical frozen protocol only after its required private gate has
# really passed. A source SHA alone is insufficient to release an experiment.
PROTOCOL_SHA256 = '36d61da03bdc14f3827687b8d34282173dbc319417ca6b4a49e282bf813a8cfd'
FAMILIES = ('cold', 'steady', 'activation')
CASE_FIELDS = ('family', 'path', 'mode', 'workload')
PLAN_FIELDS = ('cell', 'comparison', *CASE_FIELDS, 'block', 'rep', 'pair_index', 'order', 'role')
KINDS = {'ping', 'set', 'get', 'eval', 'fcall', 'function_load', 'function_list', 'info'}
TAIL_FLOOR = 10000
NS = 1_000_000_000
REUSE_ORIGIN = {
    'study_commit': '7e98d1d499cf23cafb4a4dce5ac444403b744f27',
    'run_id': 48839008374, 'artifact_id': 16555642139,
    'archive_bytes': 545493354,
    'archive_sha256': '97b70c83dc6267452716157bbf935b303e826b9f10c95d99dbb2953f2929c365',
    'manifest': {'path': 'origin/manifest.json', 'bytes': 1303949,
                 'sha256': '882b2168fb53caf93a1bccc842fcae7c1bf6e4f25ac8a257a5b467ede8884a9c'},
    'metadata': {'path': 'origin/demand-aa/metadata.json', 'bytes': 1049199,
                 'sha256': '369ba9f10c905879075685399d2aa24f2fb34c2819f29dd987871e9344673606'},
    'protocol_raw_sha256': 'b248c1a354380931abbd4c493304e2a1c096cbe5689443d630c066315f700719',
    'protocol_bytes': 14342,
}
# Its receipt contains a real execution time, so that receipt is bound by its
# retained bytes; these reviewed immutable auditor sources are the fixed input.
# This freezes executable audit code, not a claim that its real gate has run.
REUSE_GATE_SOURCES = {
    'demand_compiled_gate.py': {'bytes': 44842,
        'sha256': 'c13f29aefcfc2bc466418920256549716f875a3c01a6d09d85309f2a3bc89b1d'},
    'demand_source.py': {'bytes': 8353,
        'sha256': 'a166258fb7283c781a5af1a55817992d0681a1e0df458e17810e7cc566a55523'},
}


def require(condition, message):
    if not condition:
        raise ValueError(message)


def integer(value, label, minimum=0):
    require(type(value) is int and value >= minimum, f'{label}: expected integer >= {minimum}')
    return value


def finite(value, label, minimum=0):
    require(type(value) in (int, float) and math.isfinite(value) and value >= minimum,
            f'{label}: expected finite number >= {minimum}')
    return value


def sha(value, label='SHA256', length=64):
    require(isinstance(value, str) and re.fullmatch('[0-9a-f]{%d}' % length, value) is not None,
            label + ': invalid fingerprint')
    return value


def loads(text):
    def pairs(items):
        result = {}
        for key, value in items:
            require(key not in result, 'duplicate JSON key: ' + key)
            result[key] = value
        return result

    def constant(value):
        raise ValueError('nonfinite JSON: ' + value)

    return json.loads(text, object_pairs_hook=pairs, parse_constant=constant)


def read_json(path):
    return loads(Path(path).read_text())


def canonical_sha(value):
    return hashlib.sha256(json.dumps(value, sort_keys=True, separators=(',', ':'),
                                     ensure_ascii=True).encode()).hexdigest()


def load_protocol(path=PROTOCOL_PATH):
    p = read_json(path)
    require(p.get('schema') == 'pr158.lua-demand-protocol.v1', 'unsupported demand protocol schema')
    for key in ('parent_commit', 'parent_tree', 'candidate_commit', 'candidate_tree', 'production_base', 'production_base_tree'):
        require(isinstance(p.get(key), str) and re.fullmatch('[0-9a-f]{40}', p[key]) is not None,
                'frozen source SHA required: ' + key)
    gate = p['required_correctness_gate']
    sha(gate.get('receipt_sha256'), 'frozen private correctness receipt SHA256')
    sha(gate.get('audit_receipt_sha256'), 'frozen independent private audit SHA256')
    require(gate['source_commit'] == p['candidate_commit'], 'private correctness gate has another source')
    require(p.get('status') == 'frozen', 'demand protocol is not frozen')
    require(canonical_sha(p) == PROTOCOL_SHA256, 'frozen demand protocol differs')
    require(len(cases(p)) == p['pairing']['logical_cases'] == 54, 'logical case inventory differs')
    require(len(plan(p)) == p['pairing']['cells_per_panel'] == 1728, 'panel inventory differs')
    return p


def cases(p):
    return [dict(zip(CASE_FIELDS, (family, path, mode, workload)))
            for family in FAMILIES for path in p['paths'] for mode in p['modes']
            for workload in p['families'][family]['workloads']]


def plan(p, comparison='AA'):
    require(comparison in ('AA', 'AB'), 'comparison must be AA or AB')
    result = []
    for block in range(6):
        for case_index, case in enumerate(cases(p)):
            repetitions = p['families'][case['family']]['repetitions']
            for rep in range(repetitions):
                first = 'parent' if (case_index + block + rep) % 2 == 0 else 'peer'
                for order, role in enumerate((first, 'peer' if first == 'parent' else 'parent')):
                    result.append({'cell': len(result), 'comparison': comparison, **case,
                                   'block': block, 'rep': rep, 'pair_index': block * repetitions + rep,
                                   'order': order, 'role': role})
    require(len(cases(p)) == 54 and len(result) == 1728,
            'demand matrix is not the fixed 54-case/1728-cell panel')
    return result


def histogram(value, samples, label):
    require(isinstance(value, list) and bool(value), label + ': missing complete histogram')
    result = Counter()
    previous = -1
    for item in value:
        require(isinstance(item, list) and len(item) == 2, label + ': invalid histogram pair')
        ns = integer(item[0], label + ' latency')
        count = integer(item[1], label + ' frequency', 1)
        require(ns > previous, label + ': unordered or duplicated histogram bin')
        result[ns] = count
        previous = ns
    require(sum(result.values()) == samples, label + ': histogram count differs')
    return result


def frequency_summary(counts, include_histogram=False):
    size = sum(counts.values())
    require(size > 0, 'empty quantile population')
    ranks = ((size + 1) // 2, (99 * size + 99) // 100)
    ordered = sorted(counts.items())
    cumulative = 0
    values = []
    for rank in ranks:
        cumulative = 0
        for ns, count in ordered:
            cumulative += count
            if cumulative >= rank:
                values.append(ns)
                break
    out = {'samples': size, 'p50_ns': values[0], 'p99_ns': values[1] if size >= TAIL_FLOOR else None,
           'max_ns': ordered[-1][0], 'sum_ns': sum(ns * count for ns, count in ordered),
           'p99_reporting_floor': TAIL_FLOOR, 'p99_scope': 'reporting floor met' if size >= TAIL_FLOOR else 'not estimated',
           'bins': len(ordered), 'histogram_sha256': canonical_sha(ordered)}
    if include_histogram:
        out['histogram_ns'] = [[ns, count] for ns, count in ordered]
    return out


def memory(value, path):
    require(isinstance(value, dict) and set(value) == {'driver', 'server'}, 'memory PID ownership differs')
    for owner in ('driver', 'server'):
        if owner == 'server' and path == 'embedded':
            require(value[owner] is None, 'embedded process memory counted twice')
            continue
        fields = value[owner]
        require(isinstance(fields, dict) and set(fields) == {'rss_kib', 'pss_kib', 'threads'},
                owner + ': memory field inventory differs')
        for field in ('rss_kib', 'pss_kib'):
            integer(fields[field], owner + ' ' + field)
        integer(fields['threads'], owner + ' threads', 1)
        require(fields['pss_kib'] <= fields['rss_kib'], owner + ': PSS exceeds RSS')
    return value


def cpu(value, path):
    require(set(value) == {'driver_before_ns', 'driver_after_ns', 'driver_ns', 'server_before_ns',
                           'server_after_ns', 'server_ns', 'total_ns'}, 'CPU field inventory differs')
    before = integer(value['driver_before_ns'], 'driver CPU before')
    after = integer(value['driver_after_ns'], 'driver CPU after', before)
    driver = integer(value['driver_ns'], 'driver CPU delta')
    require(driver == after - before, 'driver CPU differs from raw clocks')
    if path == 'embedded':
        require(all(value[key] is None for key in ('server_before_ns', 'server_after_ns', 'server_ns')),
                'embedded process CPU counted twice')
        server = 0
    else:
        before = integer(value['server_before_ns'], 'server CPU before')
        after = integer(value['server_after_ns'], 'server CPU after', before)
        server = integer(value['server_ns'], 'server CPU delta')
        require(server == after - before, 'server CPU differs from raw clocks')
    require(integer(value['total_ns'], 'unique CPU total') == driver + server, 'unique-process CPU sum differs')
    return {'driver': driver, 'server': server, 'total': driver + server,
            'target': driver if path == 'embedded' else server}


def interval(value, label):
    start = integer(value['start_ns'], label + ' start')
    end = integer(value['end_ns'], label + ' end', start)
    require(integer(value['wall_ns'], label + ' wall') == end - start, label + ': raw wall clocks differ')
    return start, end


def phase_names(family, path, mode, workload):
    names = ['open']
    if family == 'cold':
        names += ['first'] + (['business_first'] if workload == 'demand_cold_function' else [])
    elif family == 'steady':
        names += ['prepare', 'cold', 'warmup', 'measure']
    else:
        names += ['prepare', 'pulse']
    names += ['verify'] + (['native_verify'] if path == 'embedded' else []) + ['close']
    if path == 'embedded' and mode != 'memory':
        names += ['reopen', 'reopen_close']
    return names


def uses_function(workload):
    return workload in ('demand_cold_function', 'demand_hot_fcall', 'demand_pulse_function')


def expected_kinds(name, family, path, workload, measured, p):
    function = uses_function(workload)
    if name in ('open', 'native_verify', 'close', 'reopen_close'):
        return {}
    if name in ('verify', 'reopen'):
        kinds = {'get': 1 if family == 'cold' else 2}
        if function:
            kinds['function_list'] = 1
        if path == 'tcp':
            kinds['info'] = 1
        return kinds
    if name == 'first':
        return {dict(demand_cold_ping='ping', demand_cold_eval='eval',
                     demand_cold_function='function_load')[workload]: 1}
    if name == 'business_first':
        return {'fcall': 1}
    if name == 'prepare':
        kinds = {'set': 2}
        if workload == 'demand_hot_get_active':
            kinds['eval'] = 1
        elif workload == 'demand_hot_fcall':
            kinds['function_load'] = 1
        return kinds
    if name in ('cold', 'warmup', 'measure'):
        kind = 'get' if workload in ('demand_hot_get_unused', 'demand_hot_get_active') else (
            'eval' if workload == 'demand_hot_eval' else 'fcall')
        return {kind: {'cold': 1, 'warmup': p['settings']['warmup'], 'measure': measured}[name]}
    if name == 'pulse':
        return {'get': 30000, **({'function_load': 1, 'fcall': 2} if function else {'eval': 2})}
    raise ValueError('unrecognized phase: ' + name)


def validate_phase(value, family, path, expected):
    name = value['name']
    interval(value, 'phase ' + name)
    kinds = value['kinds']
    require(isinstance(kinds, dict) and set(kinds) <= KINDS, 'unknown command kind')
    counts, summaries = {}, {}
    inventory = {}
    combined = Counter()
    for kind, item in kinds.items():
        samples = integer(item['samples'], kind + ' samples', 1)
        require(type(item['checked_replies']) is int and item['checked_replies'] == samples,
                'unchecked command replies: ' + kind)
        counts[kind] = histogram(item['histogram_ns'], samples, name + '/' + kind)
        summaries[kind] = frequency_summary(counts[kind])
        inventory[kind] = samples
        combined.update(counts[kind])
    require(inventory == expected, 'phase kind inventory differs: ' + name)
    require(integer(value['commands'], name + ' commands') == sum(inventory.values()),
            'phase command denominator differs: ' + name)
    business = integer(value['business_lua_commands'], name + ' business Lua commands')
    require(business == inventory.get('eval', 0) + inventory.get('fcall', 0),
            'business Lua denominator includes another kind: ' + name)
    latency_sum = sum(ns * count for ns, count in combined.items())
    if name != 'pulse':
        require(latency_sum <= value['wall_ns'], 'serial command latencies exceed phase wall: ' + name)
    process_cpu = cpu(value['cpu'], path)
    deferred = family == 'cold' and name in ('open', 'first', 'business_first')
    if deferred:
        require(value.get('memory_observation') == 'deferred_until_business_ack'
                and value['memory_before'] is None and value['memory_after'] is None,
                'cold first-use phase must defer memory observation: ' + name)
    else:
        require(value.get('memory_observation') != 'deferred_until_business_ack',
                'deferred memory exception outside cold first-use chain')
        memory(value['memory_before'], path)
        memory(value['memory_after'], path)
    retained = integer(value['retained_samples_bytes'], name + ' retained sample bytes')
    require(retained >= value['commands'] * 16, 'retained sample accounting omits timestamps')
    summary = {'commands': value['commands'], 'business_lua_commands': business,
               'wall_ns': value['wall_ns'], 'cpu': process_cpu, 'kinds': summaries,
               'latency_sum_ns': latency_sum, 'retained_samples_bytes': retained,
               'memory_observation': 'deferred_until_business_ack' if deferred else 'phase boundaries',
               'memory_before': value['memory_before'], 'memory_after': value['memory_after']}
    return summary, counts


def validate_lifecycle(value, phases, path, label, deferred_initial=False):
    start, end = interval(value, label)
    total_cpu = cpu(value['cpu'], path)
    if deferred_initial:
        require(value['memory_before'] is None and value.get('memory_observation')
                == 'initial_snapshot_deferred_until_business_ack', 'cold lifecycle initial memory was not deferred')
    else:
        require(value.get('memory_observation') != 'initial_snapshot_deferred_until_business_ack',
                'initial memory deferral outside primary cold lifecycle')
        memory(value['memory_before'], path)
    memory(value['memory_after'], path)
    previous = start
    for item in phases:
        require(previous <= item['start_ns'] <= item['end_ns'] <= end,
                label + ': phase chronology overlaps or leaves lifecycle')
        previous = item['end_ns']
    for owner in (('driver', 'server') if path == 'tcp' else ('driver',)):
        previous = value['cpu'][owner + '_before_ns']
        for item in phases:
            require(previous <= item['cpu'][owner + '_before_ns'], label + ': CPU chronology overlaps')
            previous = item['cpu'][owner + '_after_ns']
        require(previous <= value['cpu'][owner + '_after_ns'], label + ': lifecycle omits CPU')
    return total_cpu


def reply(raw, label):
    require(isinstance(raw, str) and len(raw) % 2 == 0 and re.fullmatch('[0-9a-f]*', raw) is not None,
            label + ': malformed raw reply hex')
    return response(bytes.fromhex(raw))


def fields(value, label):
    require(isinstance(value, list) and len(value) % 2 == 0, label + ': expected flat field pairs')
    result = {}
    for index in range(0, len(value), 2):
        key = value[index]
        require(isinstance(key, bytes) and key not in result, label + ': duplicate/nonbulk field')
        result[key] = value[index + 1]
    return result


def function_reply(raw, p):
    value = reply(raw, 'FUNCTION LIST WITHCODE')
    require(isinstance(value, list) and len(value) == 1, 'expected exactly one persisted function library')
    library = fields(value[0], 'function library')
    for key, expected in ((b'library_name', p['sources']['function_library'].encode()),
                          (b'engine', b'LUA'), (b'library_code', p['sources']['function'].encode())):
        require(library.get(key) == expected, 'persisted function source/identity differs')
    functions = library.get(b'functions')
    require(isinstance(functions, list) and len(functions) == 1, 'expected exactly one registered function')
    require(fields(functions[0], 'function').get(b'name') == p['sources']['function_name'].encode(),
            'registered function name differs')


def validate_terminal(value, family, path, workload, expected_counter, p):
    require(integer(value['counter'], 'terminal counter') == expected_counter, 'terminal counter differs')
    present = workload != 'demand_cold_ping'
    ordinary = family != 'cold'
    function = uses_function(workload)
    require(value['counter_present'] is present and value['ordinary_present'] is ordinary
            and value['function_present'] is function, 'terminal presence differs')
    require(value['native_verified'] is (path == 'embedded'), 'native terminal verification differs')
    expected = str(expected_counter).encode() if present else None
    require(reply(value['counter_reply_hex'], 'counter GET') == expected, 'raw counter GET differs')
    if ordinary:
        require(reply(value['ordinary_reply_hex'], 'ordinary GET') == p['sources']['ordinary_value'].encode(),
                'raw ordinary GET differs')
    else:
        require(value['ordinary_reply_hex'] is None, 'cold cell made an undeclared ordinary GET')
    if function:
        function_reply(value['function_reply_hex'], p)
    else:
        require(value['function_reply_hex'] is None, 'cell without functions made a function probe')


def request(value, phase, kind):
    require(value['kind'] == kind and value['reply_verified'] is True, 'first/event request identity differs')
    sent = integer(value['send_ns'], 'request send', phase['start_ns'])
    acked = integer(value['ack_ns'], 'request ACK', sent)
    require(acked <= phase['end_ns'], 'request escapes its phase')
    return sent, acked


def overlap_summary(arrivals, bracket, basis):
    start, end = bracket
    values = []
    for _, scheduled, sent, acked in arrivals:
        left = sent if basis == 'service' else scheduled
        if end > start and acked > left and left < end and start < acked:
            values.append(acked - left)
    result = {'count': len(values), 'max_ns': max(values) if values else None,
              'p99_ns': None, 'p99_scope': 'descriptive only', 'p99_reporting_floor': TAIL_FLOOR}
    if len(values) >= TAIL_FLOOR:
        result.update(p99_ns=frequency_summary(Counter(values))['p99_ns'], p99_scope='reporting floor met')
    return result


def validate_pulse(value, phase, counts, path, workload, p):
    require(value['interval_ns'] == p['families']['activation']['interval_ns'] == 200000
            and value['count'] == 30000, 'fixed arrival schedule changed')
    ready = integer(value['start_ready_ns'], 'both lanes ready', phase['start_ns'])
    epoch = integer(value['epoch_ns'], 'pulse epoch', ready)
    lead = integer(value['start_lead_ns'], 'pulse start lead')
    require(lead == p['families']['activation']['start_lead_ns'] == 20000000 and epoch == ready + lead,
            'pulse lead differs from observed ready time')
    ordinary = value['ordinary']
    require(isinstance(ordinary, list) and len(ordinary) == 30000, 'missing/extra scheduled GET observations')
    combined = Counter()
    windows = []
    previous_ack = epoch
    for window_index in range(3):
        schedule_hist, service_hist = Counter(), Counter()
        part = ordinary[window_index * 10000:(window_index + 1) * 10000]
        for offset, item in enumerate(part):
            index = window_index * 10000 + offset
            require(isinstance(item, list) and len(item) == 4, 'malformed scheduled request row')
            for field in item:
                integer(field, 'ordinary timestamp/index')
            require(item[0] == index, 'scheduled GET missing, duplicated, or reordered')
            scheduled, sent, acked = item[1:]
            require(scheduled == epoch + index * 200000, 'arrival schedule reset or shifted')
            require(sent >= scheduled and sent >= previous_ack and acked >= sent,
                    'ordinary serial send/ACK chronology differs')
            previous_ack = acked
            schedule_hist[acked - scheduled] += 1
            service_hist[acked - sent] += 1
        combined.update(service_hist)
        windows.append({'window': window_index, 'index_start': window_index * 10000,
                        'index_end_exclusive': (window_index + 1) * 10000,
                        'schedule': frequency_summary(schedule_hist, True),
                        'service': frequency_summary(service_hist, True)})
    require(combined == counts['get'], 'pulse ordinary raw latencies differ from complete service histogram')
    events = value['events']
    expected = [(0, 'function_load', 0), (0, 'fcall', 1), (1, 'fcall', 2)] if uses_function(workload) else [
        (0, 'eval', 1), (1, 'eval', 2)]
    require(isinstance(events, list) and len(events) == len(expected), 'missing/extra Lua event receipts')
    event_hist = defaultdict(Counter)
    previous_ack = epoch
    brackets = {0: [], 1: []}
    for item, (event_index, kind, counter) in zip(events, expected):
        require(type(item['event']) is int and item['event'] == event_index,
                'Lua events were reordered or duplicated')
        planned = epoch + (event_index + 1) * 2 * NS
        require(integer(item['planned_ns'], 'Lua planned time') == planned, 'Lua plan shifted')
        sent, acked = request(item, phase, kind)
        require(sent >= max(planned, previous_ack), 'Lua event preceded plan or previous ACK')
        require(integer(item['counter_after'], 'Lua event counter') == counter
                and integer(item['nonce'], 'Lua event nonce') == counter,
                'Lua event nonce/counter prefix differs')
        event_hist[kind][acked - sent] += 1
        brackets[event_index].append((sent, acked))
        previous_ack = acked
    require(dict(event_hist) == {kind: count for kind, count in counts.items() if kind != 'get'},
            'Lua event raw latencies differ from service histograms')
    actual_brackets = []
    for index, name in enumerate(('first', 'hot')):
        observed = value[name + '_event']
        actual = (brackets[index][0][0], brackets[index][-1][1])
        require(set(observed) == {'start_ns', 'end_ns'} and observed['start_ns'] == actual[0]
                and observed['end_ns'] == actual[1], name + ' event bracket was narrowed or moved')
        actual_brackets.append(actual)
        memory(value[name + '_after_memory'], path)
        for window in windows:
            part = ordinary[window['index_start']:window['index_end_exclusive']]
            window.setdefault('event_overlap', {})[name] = {
                basis: overlap_summary(part, actual, basis) for basis in ('schedule', 'service')}
    first, hot = actual_brackets
    require(value['first_spill'] is (first[1] > epoch + 4 * NS), 'first activation spill was hidden')
    require(integer(value['hot_start_late_ns'], 'hot event lateness') == hot[0] - (epoch + 4 * NS),
            'hot event lateness differs')
    drained = integer(value['drained_ns'], 'pulse drain', max(ordinary[-1][3], hot[1]))
    require(drained <= phase['end_ns'], 'ACK drain escapes pulse lifecycle')
    require(integer(value['retained_arrivals_bytes'], 'retained raw arrivals') >= 30000 * 32,
            'arrival observation buffer accounting omitted')
    overlaps = {name: {basis: overlap_summary(ordinary, bracket, basis) for basis in ('schedule', 'service')}
                for name, bracket in zip(('first', 'hot'), actual_brackets)}
    return {'windows': windows, 'overlap': overlaps,
            'first_event_ns': first[1] - first[0], 'hot_event_ns': hot[1] - hot[0],
            'first_spill': value['first_spill'], 'hot_start_late_ns': value['hot_start_late_ns'],
            'scheduled_to_drained_ns': drained - epoch,
            'events': events, 'retained_arrivals_bytes': value['retained_arrivals_bytes']}


def proc_memory(smaps, status, pid):
    def one(text, field, suffix):
        matches = re.findall(r'^' + re.escape(field) + r':\s+(\d+)' + suffix + r'\s*$', text, re.M)
        require(len(matches) == 1, 'missing/duplicate /proc field: ' + field)
        return int(matches[0])

    require(one(status, 'Pid', '') == pid, 'server /proc memory has another PID')
    result = {'rss_kib': one(smaps, 'Rss', r'\s+kB'),
              'pss_kib': one(smaps, 'Pss', r'\s+kB'), 'threads': one(status, 'Threads', '')}
    memory({'driver': result, 'server': None}, 'embedded')
    return result


def validate_server(value, cold=False):
    require(value['normal_shutdown'] is True and type(value['exit_code']) is int and value['exit_code'] == 0
            and value['status'] == 'closed' and value['shutdown_eof'] is True
            and value['shutdown_reply_hex'] == '' and not value.get('forced_kill', False),
            'server did not close normally')
    require(value['exit_before_shutdown'] is None and 'shutdown_error' not in value,
            'server exited before normal shutdown')
    require(value.get('readiness') == 'stdout-listener-line'
            and type(value['readiness_public_commands']) is int and value['readiness_public_commands'] == 0
            and 'ping_reply_hex' not in value, 'TCP cold startup made a public readiness probe')
    pid = integer(value['pid'], 'server PID', 1)
    times = [integer(value[key], 'server ' + key) for key in
             ('before_spawn_ns', 'after_spawn_ns', 'ready_ns', 'before_shutdown_ns', 'closed_ns')]
    require(times == sorted(times), 'server lifecycle chronology differs')
    require(integer(value['spawn_to_stdout_ready_ns'], 'server readiness duration') == times[2] - times[0]
            and integer(value['shutdown_ns'], 'server shutdown duration') == times[4] - times[3], 'server durations differ')
    require(reply(value['shutdown_request_hex'], 'shutdown request') == [b'SHUTDOWN', b'NOW'],
            'server shutdown command differs')
    if cold:
        require(value['smaps_after_ready'] is None and value['status_after_ready'] is None
                and value.get('ready_memory_observation') == 'deferred_until_business_ack',
                'cold TCP readiness performed or relabeled a memory probe')
        after_ready = None
    else:
        require(value.get('ready_memory_observation') != 'deferred_until_business_ack',
                'ready memory deferral outside primary cold server')
        after_ready = proc_memory(value['smaps_after_ready'], value['status_after_ready'], pid)
    return {'spawn_to_stdout_ready_ns': times[2] - times[0], 'shutdown_ns': times[4] - times[3],
            'after_ready': after_ready,
            'before_shutdown': proc_memory(value['smaps_before_shutdown'], value['status_before_shutdown'], pid)}


def validate_pids(value, path, server):
    require(set(value) == {'driver', 'server'}, 'process PID inventory differs')
    integer(value['driver'], 'driver PID', 1)
    if path == 'embedded':
        require(value['server'] is None and server is None, 'embedded report introduces a second process')
    else:
        require(type(value['server']) is int and value['server'] == server['pid']
                and value['server'] != value['driver'], 'TCP PID attribution differs')


def flatten_memory(metrics, prefix, value):
    if value is not None:
        for owner, fields_ in value.items():
            if fields_ is not None:
                for name, amount in fields_.items():
                    metrics[prefix + '.' + owner + '.' + name] = amount


def validate_result(row, result, p, reopen_result=None):
    require(row['schema'] == p['row_schema'] and row['status'] == 'ok', 'partial/failed outer lifecycle')
    require(result['schema'] == p['report_schema'] and result['status'] == 'ok', 'partial/failed driver evidence')
    require(all(result[key] == row[key] for key in CASE_FIELDS), 'driver case differs')
    case = {key: row[key] for key in CASE_FIELDS}
    require(case in cases(p), 'undeclared case')
    family, path, mode, workload = (row[key] for key in CASE_FIELDS)
    require(result['protocol'] == p['protocol'] == 'RESP2' and result['clock'] == p['clock'] == 'CLOCK_MONOTONIC',
            'protocol/clock differs')
    expected_settings = {**p['settings'], 'start_lead_ns': p['families']['activation']['start_lead_ns']}
    require(result['settings'] == expected_settings and result['all_replies_verified'] is True,
            'driver settings or reply verification differs')
    validate_pids(result['pids'], path, row['server'])
    raw_phases = result['phases']
    require(isinstance(raw_phases, list) and [item['name'] for item in raw_phases]
            == phase_names(family, path, mode, workload), 'missing/reordered/duplicated phase')
    raw = {item['name']: item for item in raw_phases}
    measured = integer(raw['measure']['commands'], 'measured commands', p['settings']['min_commands']) if family == 'steady' else 0
    if family == 'steady':
        require(raw['measure']['wall_ns'] >= p['settings']['seconds'] * NS, 'steady window shorter than five seconds')
    phases, histograms = {}, {}
    for item in raw_phases:
        name = item['name']
        expected = expected_kinds(name, family, path, workload, measured, p)
        phases[name], histograms[name] = validate_phase(item, family, path, expected)
    life = result['lifecycle']
    life_cpu = validate_lifecycle(life, raw_phases, path, 'driver lifecycle', family == 'cold')
    constructor = integer(result['constructor_start_ns'], 'constructor start')
    require(constructor == raw['open']['start_ns'], 'constructor start omits initialization')
    expected_counter = (0 if workload in ('demand_cold_ping', 'demand_hot_get_unused') else
                        1 if workload in ('demand_cold_eval', 'demand_cold_function', 'demand_hot_get_active') else
                        measured + 33 if family == 'steady' else 2)
    business = sum(value['business_lua_commands'] for value in phases.values())
    require(business == expected_counter and integer(result['final_nonce'], 'final nonce') == business,
            'nonce/terminal prefix differs from all acknowledged business Lua commands')
    validate_terminal(result['terminal'], family, path, workload, expected_counter, p)
    embedded_reopen = path == 'embedded' and mode != 'memory'
    require((result['reopen_terminal'] is not None) is embedded_reopen, 'embedded normal reopen scope differs')
    if embedded_reopen:
        validate_terminal(result['reopen_terminal'], family, path, workload, expected_counter, p)
        require(result['reopen_terminal'] == result['terminal'], 'embedded reopen changed the acknowledged state')
    metrics = {'driver_lifecycle_wall_ns': life['wall_ns'], 'driver_lifecycle_unique_cpu_ns': life_cpu['total'],
               'all_phase_public_acks': sum(item['commands'] for item in phases.values()),
               'all_phase_business_lua_acks': business}
    for name, item in phases.items():
        metrics[name + '.wall_ns'] = item['wall_ns']
        for owner in ('driver', 'server', 'total', 'target'):
            metrics[name + '.' + owner + '_cpu_ns'] = item['cpu'][owner]
        metrics[name + '.retained_samples_bytes'] = item['retained_samples_bytes']
        for stage in ('memory_before', 'memory_after'):
            flatten_memory(metrics, name + '.' + stage, item[stage])
    for stage in ('memory_before', 'memory_after'):
        flatten_memory(metrics, 'driver_lifecycle.' + stage, life[stage])
    pulse = None
    if family == 'cold':
        first_kind = next(iter(histograms['first']))
        first_send, first_ack = request(result['first_request'], raw['first'], first_kind)
        require(histograms['first'][first_kind] == Counter({first_ack - first_send: 1}),
                'first request differs from actual phase histogram')
        business_ack = first_ack
        if workload == 'demand_cold_function':
            sent, business_ack = request(result['business_first_request'], raw['business_first'], 'fcall')
            require(sent >= first_ack and histograms['business_first']['fcall'] == Counter({business_ack - sent: 1}),
                    'function first business request omits/reorders LOAD')
            metrics['business_first_request_ns'] = business_ack - sent
        else:
            require('business_first_request' not in result, 'undeclared first business request')
        observed = result['cold_after_memory']
        frozen_end = raw['business_first' if workload == 'demand_cold_function' else 'first']['end_ns']
        stamp = integer(observed['observed_ns'], 'deferred cold memory time', max(business_ack, frozen_end))
        require(stamp <= raw['verify']['start_ns'], 'cold memory was not observed before verification')
        memory(observed['memory'], path)
        origin = constructor if path == 'embedded' else integer(row['server']['before_spawn_ns'], 'server construction start')
        require(origin <= constructor <= first_send <= first_ack <= business_ack,
                'first-use construction/request chronology differs')
        metrics.update(first_use_cost_ns=business_ack - origin, constructor_to_first_ack_ns=first_ack - origin,
                       first_request_ns=first_ack - first_send,
                       cold_memory_observation_after_business_ack_ns=stamp - business_ack)
        flatten_memory(metrics, 'cold_after_memory', observed['memory'])
    else:
        require(not any(key in result for key in ('first_request', 'business_first_request', 'cold_after_memory')),
                'noncold result contains cold first-use observations')
    if family == 'steady':
        measure = phases['measure']
        sample = next(iter(measure['kinds'].values()))
        require(sample['p99_ns'] is not None and sample['samples'] == measured, 'steady P99 population is insufficient')
        metrics.update(throughput_ops_s=measured * NS / measure['wall_ns'], measure_p99_ns=sample['p99_ns'],
                       measure_unique_cpu_ns_per_ack=measure['cpu']['total'] / measured,
                       measure_driver_cpu_ns_per_ack=measure['cpu']['driver'] / measured,
                       measure_target_cpu_ns_per_ack=measure['cpu']['target'] / measured,
                       measure_actual_acks=measured)
    if family == 'activation':
        pulse = validate_pulse(result['pulse'], raw['pulse'], histograms['pulse'], path, workload, p)
        pulse_acks = phases['pulse']['commands']
        metrics.update(pulse_unique_cpu_ns_per_workload_ack=phases['pulse']['cpu']['total'] / pulse_acks,
                       pulse_actual_workload_acks=pulse_acks,
                       scheduled_to_drained_ns_per_workload_ack=pulse['scheduled_to_drained_ns'] / pulse_acks,
                       first_event_ns=pulse['first_event_ns'], hot_event_ns=pulse['hot_event_ns'],
                       hot_start_late_ns=pulse['hot_start_late_ns'], retained_arrivals_bytes=pulse['retained_arrivals_bytes'])
        for window in pulse['windows']:
            for scope in ('schedule', 'service'):
                for quantile in ('p50_ns', 'p99_ns', 'max_ns'):
                    metrics[f"window_{window['window']}_{scope}_{quantile}"] = window[scope][quantile]
        for name in ('first', 'hot'):
            flatten_memory(metrics, name + '_event_after_memory', result['pulse'][name + '_after_memory'])
    else:
        require('pulse' not in result, 'nonactivation result contains pulse observations')
    outer = row['cell_lifecycle']
    start, end = interval(outer, 'complete cell')
    require(start <= life['start_ns'] <= life['end_ns'] <= end, 'outer lifecycle omits driver work')
    require(outer['wall_ns'] <= p['budgets']['case_timeout_seconds'] * NS,
            'complete cell exceeded its prospective deadline')
    if path == 'tcp':
        servers = [row['server']]
        validate_server(row['server'], family == 'cold')
        server = row['server']
        require(start <= server['before_spawn_ns'] <= server['ready_ns'] <= life['start_ns']
                <= life['end_ns'] <= server['before_shutdown_ns'] <= server['closed_ns'] <= end,
                'server lifetime does not contain the complete driver lifecycle')
        if mode != 'memory':
            opened = row['reopen']
            require(opened is not None and opened['verified'] is True and reopen_result is not None,
                    'TCP durable reopen evidence missing')
            other = reopen_result
            require(other['schema'] == 'pr158.lua-demand-reopen.v1' and other['status'] == 'ok'
                    and other['verified'] is True and other['workload'] == workload
                    and other['path'] == 'tcp' and other['mode'] == mode and other['protocol'] == 'RESP2'
                    and other['clock'] == 'CLOCK_MONOTONIC' and other['all_replies_verified'] is True,
                    'TCP durable reopen identity/verification differs')
            validate_pids(other['pids'], 'tcp', opened['server'])
            require([item['name'] for item in other['phases']] == ['reopen', 'reopen_close'],
                    'TCP reopen phase inventory differs')
            for item in other['phases']:
                validate_phase(item, family, 'tcp', expected_kinds(item['name'], family, 'tcp', workload, 0, p))
            reopen_cpu = validate_lifecycle(other['lifecycle'], other['phases'], 'tcp', 'reopen driver lifecycle')
            validate_terminal(other['terminal'], family, 'tcp', workload, expected_counter, p)
            require(other['terminal'] == result['terminal'], 'TCP durable normal reopen state differs')
            second = opened['server']
            validate_server(second)
            require(server['closed_ns'] <= second['before_spawn_ns'] <= second['ready_ns'] <= other['lifecycle']['start_ns']
                    <= other['lifecycle']['end_ns'] <= second['before_shutdown_ns'] <= second['closed_ns'] <= end,
                    'TCP durable reopen lifecycle overlaps or escapes the cell')
            servers.append(second)
            metrics.update(reopen_driver_lifecycle_wall_ns=other['lifecycle']['wall_ns'],
                           reopen_driver_lifecycle_unique_cpu_ns=reopen_cpu['total'])
        else:
            require(row['reopen'] is None and reopen_result is None, 'Memory cell falsely claims durability')
            reopen_cpu = {'total': 0}
        for index, server in enumerate(servers):
            prefix = 'server' if index == 0 else 'reopen_server'
            details = validate_server(server, index == 0 and family == 'cold')
            for name, value in details.items():
                if isinstance(value, dict):
                    for field, number in value.items():
                        metrics[prefix + '.' + name + '.' + field] = number
                elif value is not None:
                    metrics[prefix + '.' + name] = value
    else:
        require(row['server'] is None and row['reopen'] is None and reopen_result is None,
                'embedded cell introduces an external server/reopen driver')
        reopen_cpu = {'total': 0}
    parent_before = integer(outer['parent_cpu_before_ns'], 'runner CPU before')
    parent_after = integer(outer['parent_cpu_after_ns'], 'runner CPU after', parent_before)
    child_delta = Decimal(0)
    for name in ('user_seconds', 'system_seconds'):
        before = finite(outer['children_cpu_before'][name], 'children CPU before')
        after = finite(outer['children_cpu_after'][name], 'children CPU after', before)
        child_delta += Decimal(str(after)) - Decimal(str(before))
    child_ns = float(child_delta * NS)
    require(child_ns + 1_000_000 >= life_cpu['total'] + reopen_cpu['total'],
            'complete-cell child CPU omits measured processes (1ms rusage rounding allowance)')
    metrics.update(complete_cell_wall_ns=outer['wall_ns'], complete_cell_children_cpu_ns=child_ns,
                   complete_cell_runner_cpu_ns=parent_after - parent_before,
                   complete_cell_all_cpu_ns=child_ns + parent_after - parent_before)
    if family == 'activation':
        metrics['complete_cell_children_cpu_ns_per_workload_ack'] = child_ns / metrics['pulse_actual_workload_acks']
    return {'metrics': metrics, 'phases': phases, 'pulse': pulse, 'terminal_counter': expected_counter,
            'cpu_scope': {'cold': 'complete waited-child family; runner separately disclosed',
                          'steady': 'measure unique driver+server CPU per measured ACK (embedded driver once)',
                          'activation': 'complete waited-child family per pulse ACK, including amortized setup/close/reopen'}[family],
            'resource_scope': 'Whole processes, including disclosed observation buffers; no memory subtraction.',
            'raw_reply_scope': 'Actual terminal GET/FUNCTION LIST bytes plus source-verified request histograms; no claim of a full per-request wire transcript.'}


def rustc_options(argv):
    require(isinstance(argv, list) and all(isinstance(item, str) for item in argv), 'invalid rustc argv')
    options = {}
    for index, argument in enumerate(argv):
        if argument == '-C':
            require(index + 1 < len(argv), 'missing rustc -C argument')
            value = argv[index + 1]
        elif argument.startswith('-C'):
            value = argument[2:]
        else:
            continue
        key, _, setting = value.partition('=')
        require(bool(key), 'empty rustc codegen option')
        options[key] = setting or 'yes'
    return options


def native_codegen(value, final):
    opts = rustc_options(value['argv'])
    require(opts == value['resolved_codegen'], 'reported codegen does not match raw rustc argv')
    require(opts.get('opt-level') == '3' and opts.get('codegen-units') == '1'
            and opts.get('debuginfo') in ('1', 'limited'), 'native O3/debug1/CGU1 codegen differs')
    if final:
        require(opts.get('lto') == 'thin', 'native final executable did not use ThinLTO')
    else:
        require(opts.get('lto') not in ('off', 'no', 'false')
                and opts.get('embed-bitcode') not in ('no', 'false'),
                'library disabled ThinLTO/bitcode inputs')
    return opts


def identities(meta, p):
    require(set(meta['identities']) == {'parent', 'peer'}, 'role identities incomplete')
    expected_features = p['build']['expected_features']
    for role, value in meta['identities'].items():
        source = 'parent' if role == 'parent' or meta['comparison'] == 'AA' else 'candidate'
        require(value['commit'] == p[source + '_commit'] and value['tree'] == p[source + '_tree'],
                'immutable runtime source tree differs')
        require(value['features_requested'] == 'Cargo public defaults', 'runtime capability request differs')
        require(value['native_release_profile'] == {'debug': 1, 'lto': 'thin', 'codegen-units': 1}
                and value['profile_environment'] == {'CARGO_INCREMENTAL': '0'},
                'native release source/profile environment differs')
        require(re.search(r'(?m)^rustc ' + re.escape(p['build']['rustc']) + r'\b', value['rustc']) is not None,
                'actual rustc version differs')
        sha(value['cargo_lock_sha256'], 'Cargo lock fingerprint')
        common = value['common_driver_sources']
        require(isinstance(common, dict) and bool(common), 'common driver source proof missing')
        required = {'lua_path_bench.rs', 'lua_path_bench/demand.rs', 'lua_path_bench/demand/observe.rs',
                    'lua_path_bench/demand/pulse.rs'}
        require(required <= set(common), 'common demand driver source proof incomplete')
        for path, fingerprint in common.items():
            require(isinstance(path, str) and not Path(path).is_absolute() and '..' not in Path(path).parts,
                    'invalid common source locator')
            sha(fingerprint, 'common source fingerprint')
        require(value['sources_unchanged'] is True, 'product sources changed after build')
        actual = value['full_feature_verification']
        require(set(actual) == set(expected_features), 'actual runtime capability package inventory differs')
        for package, features in expected_features.items():
            require(sorted(actual[package]['features']) == sorted(features)
                    and str(actual[package]['profile']['opt_level']) == '3',
                    'actual runtime capability/profile differs: ' + package)
            native_codegen(value['actual_codegen'][package], False)
        native_codegen(value['actual_codegen']['server'], True)
        driver = rustc_options(value['driver_codegen'])
        require(driver.get('opt-level') == '3' and driver.get('lto') == 'thin'
                and driver.get('debuginfo') == '1' and driver.get('codegen-units') == '1',
                'common driver is not native O3/ThinLTO/debug1/CGU1')
        verified = value['native_profile_verification']
        require(verified['verified'] is True and verified['environment_overrides'] == {}
                and verified['source_profile'] == value['native_release_profile']
                and verified['final_server'] == value['actual_codegen']['server']
                and verified['driver_argv'] == value['driver_codegen']
                and verified['runtime_inputs'] == value['actual_codegen'],
                'native profile verification lacks the actual link inputs')
        require(set(value['executables']) == {'server', 'driver'}, 'measured executable inventory differs')
        for executable in value['executables'].values():
            sha(executable['sha256'], 'executable SHA256')
            integer(executable['bytes'], 'executable bytes', 1)
            require(isinstance(executable['path'], str) and bool(executable['path']), 'executable path absent')
        gate = value['public_oracles']
        require(gate['runtime_libraries_match_measured_product'] is True and gate['runtime_features_profiles'] == actual,
                'public oracle did not use measured runtime features/profiles')
        require(set(gate['runtime_libraries']) == set(value['runtime_libraries']) == set(expected_features),
                'public oracle runtime library inventory differs')
        for package, library in gate['runtime_libraries'].items():
            # A later retention locator is not a change to the original link input.
            require(all(library[field] == value['runtime_libraries'][package][field]
                        for field in ('path', 'sha256', 'bytes')), 'public oracle runtime bytes/link input differ')
            sha(library['sha256'], 'runtime library SHA256')
            integer(library['bytes'], 'runtime library bytes', 1)
        executions = gate['executed']
        require(len(executions) == 2 and {item['target'] for item in executions} == set(p['common_oracles']),
                'both common public exact oracles must execute')
        for item in executions:
            require(item['name'] == p['common_oracles'][item['target']] and item['passed'] is True
                    and item['listed'].count(item['name']) == 1
                    and len(item['listed']) == len(set(item['listed'])), 'public exact oracle identity/pass differs')
            artifact = item['artifact']
            require(artifact['target']['kind'] == ['test'] and artifact['profile']['test'] is True
                    and str(artifact['profile']['opt_level']) == '3'
                    and sorted(artifact['features']) == sorted(expected_features['nazo-state-server']),
                    'public exact oracle artifact features/profile differs')
            native_codegen(item['codegen'], True)
            sha(item['sha256'], 'public oracle ELF SHA256')
            sha(item['stdout_sha256'], 'public oracle stdout SHA256')
    parent, peer = (meta['identities'][role] for role in ('parent', 'peer'))
    require(parent['common_driver_sources'] == peer['common_driver_sources'], 'arms have different driver sources')
    require(parent['cargo_lock_sha256'] == peer['cargo_lock_sha256'], 'arms have different Cargo dependency locks')
    require(parent['full_feature_verification'] == peer['full_feature_verification'],
            'arms have different actual dependency features/profiles')
    if meta['comparison'] == 'AA':
        require(all(parent['executables'][name]['sha256'] == peer['executables'][name]['sha256']
                    and parent['executables'][name]['bytes'] == peer['executables'][name]['bytes']
                    for name in ('driver', 'server')), 'AA does not use the same measured ELF bytes')


def ratio(peer, parent):
    if peer is None or parent is None or parent == 0:
        return None
    require(type(peer) in (int, float) and type(parent) in (int, float), 'non-numeric metric ratio')
    value = peer / parent
    return value if math.isfinite(value) else None


def paired(rows, values, p, comparison, inventory=None):
    inventory = cases(p) if inventory is None else inventory
    groups = {}
    duplicates = set()
    for row, value in zip(rows, values):
        key = (tuple(row[field] for field in CASE_FIELDS), row['block'], row['rep'], row['role'])
        if key in groups:
            duplicates.add(key)
        groups[key] = (row['cell'], value, row['order'])
    result = []
    for case in inventory:
        repetitions = p['families'][case['family']]['repetitions']
        case_key = tuple(case[field] for field in CASE_FIELDS)
        pairs = []
        for block in range(6):
            for rep in range(repetitions):
                pair = {'block': block, 'rep': rep, 'pair_index': block * repetitions + rep, 'complete': True}
                selected = {}
                orders = {}
                for role in ('parent', 'peer'):
                    key = (case_key, block, rep, role)
                    found = groups.get(key)
                    pair[role + '_cell'] = None if found is None else found[0]
                    orders[role] = None if found is None else found[2]
                    selected[role] = None if found is None or found[1] is None else found[1]['metrics']
                    if selected[role] is None or key in duplicates:
                        pair['complete'] = False
                if pair['complete']:
                    require(set(orders.values()) == {0, 1}, 'pair has invalid execution order')
                    pair['first_role'] = 'parent' if orders['parent'] == 0 else 'peer'
                    require(selected['parent'].keys() == selected['peer'].keys(), 'paired metric inventory differs')
                    pair['ratios'] = {key: ratio(selected['peer'][key], value)
                                      for key, value in selected['parent'].items()}
                else:
                    pair['first_role'] = None
                    pair['ratios'] = None
                pairs.append(pair)
        complete = all(pair['complete'] for pair in pairs)
        statistics_ = {}
        if complete:
            for key in pairs[0]['ratios']:
                observations = [pair['ratios'][key] for pair in pairs]
                defined = all(value is not None for value in observations)
                blocks = []
                for block in range(6):
                    observed = [pair['ratios'][key] for pair in pairs if pair['block'] == block]
                    blocks.append(statistics.median(observed) if all(x is not None for x in observed) else None)
                strata = {}
                for role in ('parent', 'peer'):
                    values_ = [pair['ratios'][key] for pair in pairs if pair['first_role'] == role]
                    strata[role + '_first'] = {'pairs': len(values_),
                        'median_peer_over_parent': statistics.median(values_) if values_ and all(x is not None for x in values_) else None}
                statistics_[key] = {'order_strata': strata, 'median': statistics.median(observations) if defined else None,
                                    'min': min(observations) if defined else None,
                                    'max': max(observations) if defined else None,
                                    'undefined_pairs': sum(value is None for value in observations),
                                    'six_block_medians': blocks}
        gates = {}
        if comparison == 'AA':
            for key, tolerance in p['families'][case['family']]['primary_AA_gates'].items():
                median = statistics_.get(key, {}).get('median')
                strata = {}
                expected_pairs = p['pairing']['AA_order_strata']['pairs_per_group'][case['family']]
                for role in ('parent_first', 'peer_first'):
                    observed = statistics_.get(key, {}).get('order_strata', {}).get(role, {})
                    amount = observed.get('pairs', 0)
                    value_ = observed.get('median_peer_over_parent')
                    strata[role] = {'pairs': amount, 'expected_pairs': expected_pairs,
                        'median_peer_over_parent': value_, 'lower': 1 - tolerance, 'upper': 1 + tolerance,
                        'passed': complete and amount == expected_pairs and value_ is not None
                        and 1 - tolerance <= value_ <= 1 + tolerance}
                overall_passed = complete and median is not None and 1 - tolerance <= median <= 1 + tolerance
                gates[key] = {'median_peer_over_parent': median, 'lower': 1 - tolerance, 'upper': 1 + tolerance,
                              'overall_passed': overall_passed, 'order_strata': strata,
                              'passed': overall_passed and all(value_['passed'] for value_ in strata.values())}
        result.append({'case': case, 'complete': complete, 'pairs': pairs, 'ratio_statistics': statistics_,
                       'aa_metrics': gates, 'aa_passed': all(item['passed'] for item in gates.values()) if gates else None,
                       'statistical_unit': 'six time blocks; 24 cold/activation pairs are not assumed IID',
                       'tail_policy': 'no cold P99; activation event/overlap counts below 10000 are descriptive'})
    return result


def file_digest(path):
    digest = hashlib.sha256()
    with Path(path).open('rb') as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b''):
            digest.update(block)
    return digest.hexdigest()


def referenced_report(folder, reference, expected_path):
    require(isinstance(reference, dict) and set(reference) == {'path', 'sha256', 'bytes'},
            'driver report reference inventory differs')
    locator = reference['path']
    require(locator == expected_path, 'driver report reused or has an unexpected locator')
    relative = Path(locator)
    require(not relative.is_absolute() and '..' not in relative.parts, 'driver report escaped panel')
    path = (folder / relative).resolve()
    require(path.is_relative_to(folder.resolve()) and path.is_file(), 'driver report symlink/path escaped panel')
    require(path.stat().st_size == integer(reference['bytes'], 'driver report bytes', 1)
            and file_digest(path) == sha(reference['sha256'], 'driver report SHA256'), 'raw driver report fingerprint differs')
    return read_json(path), path


def command_receipt(path, reference, result, row, identity, recovery=False, cpus=None):
    command = read_json(path.with_name('command.json'))
    require(command['exit_code'] == 0 and 'error' not in command and not command.get('timed_out', False),
            'driver command failed or timed out')
    start = integer(command['started_ns'], 'driver command start', row['cell_lifecycle']['start_ns'])
    end = integer(command['finished_ns'], 'driver command finish', start)
    require(start <= result['lifecycle']['start_ns'] <= result['lifecycle']['end_ns'] <= end
            <= row['cell_lifecycle']['end_ns'], 'driver command chronology does not contain report')
    argv = command['command']
    require(isinstance(argv, list) and len(argv) >= 4 and argv[0:2] == ['taskset', '-c']
            and argv[3] == identity['executables']['driver']['path'], 'driver command executed another ELF')
    if cpus is not None:
        require(argv[2] == cpus, 'driver CPU affinity differs from reserved role')
    flags = {}
    require((len(argv) - 4) % 2 == 0, 'driver command option shape differs')
    for index in range(4, len(argv), 2):
        key, value = argv[index:index + 2]
        require(key not in flags, 'duplicated driver command flag')
        flags[key] = value
    expected = {'--path': row['path'], '--mode': row['mode'],
                '--workload': 'demand_reopen' if recovery else row['workload']}
    if recovery:
        expected.update({'--demand-reopen-case': row['workload'],
                         '--demand-expected-counter': str(result['terminal']['counter'])})
    else:
        expected.update({'--seconds': '5', '--min-samples': '10000', '--warmup-samples': '32', '--shards': '4', '--label': row['role']})
        require('--data-root' in flags, 'missing fresh data root')
        data = Path(flags['--data-root'])
        require(data.name == f"cell-{row['cell']:04d}"
                and data.parent.name == 'data-' + row['comparison'].lower(), 'cell did not use its declared fresh data root')
    if row['path'] == 'tcp':
        server = row['reopen']['server'] if recovery else row['server']
        expected.update({'--pid': str(server['pid']), '--addr': '127.0.0.1:' + str(server['port'])})
    require(all(flags.get(key) == value for key, value in expected.items()), 'actual driver command settings differ')
    require(set(flags) == set(expected) | ({'--data-root'} if not recovery else set()), 'undeclared driver command option')
    for name in ('driver.stdout', 'driver.stderr'):
        item = path.with_name(name)
        receipt = command[name]
        require(item.is_file() and item.stat().st_size == integer(receipt['bytes'], name + ' bytes')
                and file_digest(item) == sha(receipt['sha256'], name + ' SHA256'), 'driver command log bytes differ')
    require(command['driver.stdout']['sha256'] == reference['sha256']
            and command['driver.stdout']['bytes'] == reference['bytes'], 'command/report references disagree')


def server_command(server, row, identity, cpus):
    argv = server['command']
    expected = ['taskset', '-c', cpus, identity['executables']['server']['path'], '127.0.0.1:0', '32']
    if row['mode'] == 'memory':
        require(argv == expected, 'Memory server command differs from frozen role')
    else:
        require(len(argv) == 8 and argv[:6] == expected and argv[-1] == row['mode'],
                'durable server command differs from frozen role')
        data = Path(argv[-2])
        require(data.name == f"cell-{row['cell']:04d}"
                and data.parent.name == 'data-' + row['comparison'].lower(),
                'server did not use its declared fresh data root')


def validate_private_receipt(receipt, p):
    expected = p['required_correctness_gate']
    require(receipt['schema'] == expected['producer_schema']
            and receipt['source_sha'] == p['candidate_commit'] and receipt['source_tree'] == p['candidate_tree']
            and receipt['status'] == 'complete', 'private correctness receipt does not accept exact candidate')
    positives = receipt['positive_results']
    require(len(positives) == expected['positive_exact_count'] == 11
            and [item['exact'] for item in positives] == expected['positive_exacts']
            and all(item['passed'] is True and 'error' not in item for item in positives),
            'private correctness positive exact inventory/pass differs')
    require(receipt['negative_result']['expected_failure'] is True
            and receipt['negative_result']['marker'] == expected['negative_marker'],
            'private STOPPED counterfactual did not fail as declared')
    for name in ('source_inputs_match_after_normal_build', 'restored_inputs_match', 'final_inputs_match',
                 'shutdown_source_restored'):
        require(receipt[name] is True, 'private correctness inputs were not restored: ' + name)
    changed = receipt['negative_source']
    require(changed['path'] == expected['negative_source_path']
            and integer(changed['normal']['bytes'], 'normal shutdown source bytes')
            - integer(changed['negative']['bytes'], 'negative shutdown source bytes') == expected['negative_removed_bytes'] == 98
            and sha(changed['normal']['sha256']) != sha(changed['negative']['sha256']),
            'private counterfactual changed another source boundary')
    normal, negative = receipt['normal_binary'], receipt['negative_binary']
    require(sha(normal['sha256']) != sha(negative['sha256'])
            and normal['runtime_libraries'] == negative['runtime_libraries'],
            'private normal/negative ELF or unchanged runtime identity differs')
    for binary in (normal, negative):
        integer(binary['bytes'], 'private test ELF bytes', 1)
        codegen = binary['actual_codegen']
        require(all(codegen['flags'].get(key) == value for key, value in
                    {'opt-level': '3', 'lto': 'thin', 'codegen-units': '1', 'debuginfo': '1'}.items())
                and sorted(codegen['features']) == sorted(p['build']['expected_features']['nazo-state-server']),
                'private actual native profile/features differ')


def validate_private_audit(value, producer, producer_sha, p):
    expected = p['required_correctness_gate']
    require(value['schema'] == expected['independent_audit_schema']
            and value['status'] == 'verified' and value['findings'] == [],
            'independent private artifact audit did not verify its original inputs')
    integer(value['checks'], 'independent private audit checks', 1)
    require(value['producer_receipt_sha256'] == producer_sha == expected['receipt_sha256'],
            'independent private audit is bound to another producer receipt')
    sha(value['evidence_inventory_sha256'], 'private evidence inventory SHA256')
    sha(value['auditor_sha256'], 'independent auditor source SHA256')
    metrics = value['metrics']
    require(metrics['candidate'] == p['candidate_commit'] and metrics['tree'] == p['candidate_tree'],
            'independent private audit has another source tree')
    exacts = metrics['passed_exacts']
    require(len(exacts) == len(set(exacts)) == 11 and sorted(exacts) == sorted(expected['positive_exacts']),
            'independent private audit omitted a required exact')
    for name, original in (('normal', 'normal_binary'), ('without-stopped-check', 'negative_binary')):
        observed = metrics['builds'][name]
        wanted = producer[original]
        require(all(observed[field] == wanted[field] for field in ('sha256', 'bytes'))
                and observed['actual_codegen'] == wanted['actual_codegen']['flags'],
                'independent private audit describes another test ELF')


def validate_cpu_topology(record, manifest, p):
    """Reconstruct the retained guest observation without querying this host.

    Logical CPU disjointness is insufficient when two roles share an observed
    package/core group. The original sysfs bytes, not parsed declarations alone,
    define the prospective whole-group partition.
    """
    policy = p['cpu_isolation']
    require(record['schema'] == policy['record_schema'] and record['scope'] == policy['scope'],
            'guest CPU topology schema/scope differs')
    allowed = manifest['affinity']
    require(isinstance(allowed, list) and bool(allowed)
            and all(type(cpu) is int and cpu >= 0 for cpu in allowed)
            and allowed == sorted(set(allowed)), 'allowed CPU affinity is not canonical and unique')
    require(isinstance(record['allowed_cpus'], list)
            and all(type(cpu) is int for cpu in record['allowed_cpus'])
            and record['allowed_cpus'] == allowed and set(record['cpus']) == {str(cpu) for cpu in allowed},
            'guest CPU topology does not cover exactly the allowed affinity')
    group_map, siblings = {}, {}
    names = ('physical_package_id', 'core_id', 'thread_siblings_list')
    for cpu in allowed:
        item = record['cpus'][str(cpu)]
        require(set(item['files']) == set(names), 'guest topology raw file inventory differs')
        texts = {}
        for name in names:
            original = item['files'][name]
            require(isinstance(original['text'], str), 'guest topology original text is not a string')
            raw = original['text'].encode('ascii')
            require(0 < len(raw) <= 4096 and len(raw) == integer(original['bytes'], 'guest topology bytes', 1)
                    and hashlib.sha256(raw).hexdigest() == sha(original['sha256']),
                    'guest topology original bytes/fingerprint differ')
            require(isinstance(original['path'], str)
                    and original['path'].endswith(f'/cpu{cpu}/topology/{name}'),
                    'guest topology original file refers to another CPU')
            texts[name] = original['text'].strip()
        ids = []
        for name in names[:2]:
            require(re.fullmatch(r'0|[1-9][0-9]*', texts[name]) is not None,
                    'unknown or invalid guest topology identifier')
            value = int(texts[name])
            require(integer(item[name], 'parsed guest topology identifier') == value,
                    'parsed guest topology identifier differs from original bytes')
            ids.append(value)
        declared = item['thread_siblings_list']
        require(isinstance(declared, list) and bool(declared)
                and all(type(value) is int and value >= 0 for value in declared)
                and declared == sorted(set(declared)), 'parsed guest siblings are not canonical and unique')
        require(re.fullmatch(r'[0-9]+(?:-[0-9]+)?(?:,[0-9]+(?:-[0-9]+)?)*', texts[names[2]]) is not None,
                'invalid original guest CPU sibling list')
        parsed = []
        for part in texts[names[2]].split(','):
            bounds = part.split('-')
            first, last = int(bounds[0]), int(bounds[-1])
            require(first <= last and len(parsed) + last - first + 1 <= len(declared),
                    'guest sibling range does not match its bounded declared inventory')
            parsed.extend(range(first, last + 1))
        require(len(parsed) == len(set(parsed)) and sorted(parsed) == declared and cpu in declared,
                'parsed guest siblings differ from original bytes or omit this CPU')
        siblings[cpu] = set(declared)
        group_map.setdefault(tuple(ids), []).append(cpu)
    groups = [{'package_id': package, 'core_id': core, 'cpus': members}
              for (package, core), members in sorted(group_map.items())]
    require(record['groups'] == groups, 'guest topology groups differ from original package/core bytes')
    for group in record['groups']:
        integer(group['package_id'], 'observed guest package')
        integer(group['core_id'], 'observed guest core')
        require(all(type(cpu) is int for cpu in group['cpus']), 'guest group contains a noninteger CPU')
    require(len(groups) >= policy['minimum_groups'] == 2,
            'at least two observed guest package/core groups are required')
    for group in groups:
        require(all(siblings[cpu] & set(allowed) == set(group['cpus']) for cpu in group['cpus']),
                'allowed guest siblings disagree with original package/core groups')
    expected = {'server': [cpu for group in groups[:-1] for cpu in group['cpus']],
                'driver': list(groups[-1]['cpus'])}
    for role, cpus in expected.items():
        declared = record[role + '_cpus']
        require(isinstance(declared, list) and all(type(cpu) is int for cpu in declared)
                and declared == cpus and manifest[role + '_cpus'] == ','.join(map(str, cpus)),
                'CPU role partition must preserve entire observed guest core groups: ' + role)
    require(set(expected['server']).isdisjoint(expected['driver'])
            and set(expected['server'] + expected['driver']) == set(allowed),
            'guest core partition omitted or duplicated allowed CPUs')
    return groups


def validate_build_binding(folder, meta, manifest, names):
    """Bind panel declarations to completed producer commands and saved inputs.

    This is receipt/source validation. It does not substitute metadata for a
    separate rehash of uploaded measured ELF and runtime-library bodies.
    """
    require(set(manifest['builds']) == {'parent', 'candidate'}, 'completed build identity inventory differs')
    seen = set()
    for role, identity in meta['identities'].items():
        source = 'parent' if role == 'parent' or meta['comparison'] == 'AA' else 'candidate'
        require(identity == manifest['builds'][source], 'panel identity differs from actual producer build: ' + role)
        if source in seen:
            continue
        seen.add(source)
        link = names[source + '/link-driver']
        require(link['command'] == identity['driver_codegen'], 'driver identity differs from executed link command')
        externs = {}
        argv = identity['driver_codegen']
        for index, value in enumerate(argv):
            if value == '--extern':
                require(index + 1 < len(argv) and '=' in argv[index + 1], 'invalid actual driver extern')
                name, path = argv[index + 1].split('=', 1)
                require(name not in externs, 'duplicated actual driver extern')
                externs[name] = path
        for package in ('nazo-state', 'nazo-state-server'):
            require(externs.get(package.replace('-', '_')) == identity['runtime_libraries'][package]['path'],
                    'common driver linked another runtime input: ' + package)
        lock = manifest['source_proof']['common_oracle_sources']['Cargo.lock']
        require(identity['cargo_lock_sha256'] == lock['sha256'], 'runtime Cargo lock differs from frozen source proof')
        for name, fingerprint in identity['common_driver_sources'].items():
            require(manifest['common_files'].get(name) == fingerprint, 'driver source differs from common input inventory')
            path = (folder.parent / 'common' / name).resolve()
            require(path.is_relative_to((folder.parent / 'common').resolve()) and path.is_file()
                    and file_digest(path) == fingerprint, 'saved common driver source bytes differ')
        for stream in ('stdout', 'stderr'):
            item = link[stream]
            path = folder.parent / (source + '/link-driver.' + stream)
            require(path.is_file() and path.stat().st_size == integer(item['bytes'], 'link command log bytes')
                    and file_digest(path) == sha(item['sha256'], 'link command log SHA256'),
                    'actual driver link command log differs')


def ledger_continuity(previous, current):
    """RUSAGE_CHILDREN is cumulative inside one collector, not across panels."""
    if previous is None:
        return
    for field in ('user_seconds', 'system_seconds'):
        before = finite(current['children_cpu_before'][field], 'next child-family CPU before')
        after = finite(previous['children_cpu_after'][field], 'previous child-family CPU after')
        require(before == after, 'child-family ledger duplicated or omitted work between cells: ' + field)
    require(integer(current['parent_cpu_before_ns'], 'next collector CPU before')
            >= integer(previous['parent_cpu_after_ns'], 'previous collector CPU after'),
            'collector CPU clock reset or reversed inside one panel')


def retained_json(root, reference, expected_path):
    """Read one exact retained object without accepting an alternate locator."""
    require(set(reference) == {'path', 'bytes', 'sha256'} and reference['path'] == expected_path,
            'retained reuse object path/shape differs: ' + expected_path)
    relative = Path(expected_path)
    require(not relative.is_absolute() and '..' not in relative.parts, 'invalid retained reuse path')
    candidate = Path(root) / relative
    resolved = candidate.resolve()
    require(not candidate.is_symlink() and resolved.is_relative_to(Path(root).resolve()) and resolved.is_file(),
            'retained reuse object escapes evidence: ' + expected_path)
    require(resolved.stat().st_size == integer(reference['bytes'], 'retained reuse bytes', 1)
            and file_digest(resolved) == sha(reference['sha256']), 'retained reuse object bytes differ: ' + expected_path)
    return read_json(resolved)


def reuse_source_gate(root, origin, original, manifest, names, p, verified_ns):
    """Bind the new-host gate to immutable original bytes and auditor sources."""
    receipt = retained_json(root, origin['source_audit'], 'origin/source-audit.json')
    require(isinstance(REUSE_GATE_SOURCES, dict)
            and set(REUSE_GATE_SOURCES) == {'demand_compiled_gate.py', 'demand_source.py'},
            'independent compiled-input auditor sources are not frozen')
    require(receipt['schema'] == 'pr158.independent-demand-compiled-input-gate.v1'
            and receipt['status'] == 'verified-compiled-inputs' and receipt['findings'] == [],
            'original compiled-input gate did not verify its exact inputs')
    for key, expected in (('source_run', REUSE_ORIGIN['run_id']), ('source_head', REUSE_ORIGIN['study_commit']),
                          ('source_artifact_id', REUSE_ORIGIN['artifact_id']), ('source_conclusion', 'failure')):
        require(receipt[key] == expected, 'compiled-input gate origin differs: ' + key)
    require(integer(receipt['accepted_measurement_cells'], 'old accepted cells') == 0
            and receipt['candidate_AB_executed'] is False, 'old partial measurements were promoted or reused')
    require(all(receipt[key] is False for key in (
        'product_executed_by_gate', 'private_tests_reexecuted', 'public_tests_reexecuted')),
        'compiled-input gate scope incorrectly claims product execution')
    archive = receipt['archive']
    require(archive['bytes'] == REUSE_ORIGIN['archive_bytes']
            and archive['sha256'] == REUSE_ORIGIN['archive_sha256']
            and archive['independently_rehashed_by_this_gate'] is True, 'original full archive was not actually rehashed')
    require(receipt['original_manifest'] == {key: REUSE_ORIGIN['manifest'][key] for key in ('bytes', 'sha256')},
            'compiled-input gate refers to another original manifest')
    require(receipt['protocol']['sha256'] == REUSE_ORIGIN['protocol_raw_sha256']
            and receipt['protocol']['canonical_sha256'] == PROTOCOL_SHA256
            and receipt['protocol']['bytes'] == REUSE_ORIGIN['protocol_bytes'],
            'compiled-input gate used another frozen protocol')
    require(receipt['tool_sources'] == REUSE_GATE_SOURCES, 'compiled-input gate auditor sources differ')
    for name, expected in REUSE_GATE_SOURCES.items():
        path = Path(root) / 'common' / name
        require(manifest['common_files'].get(name) == expected['sha256'] and path.is_file()
                and path.stat().st_size == expected['bytes'] and file_digest(path) == expected['sha256'],
                'retained independent auditor bytes differ: ' + name)
    for key, count in (('actual_ELF_bodies_verified', 4), ('actual_runtime_rlib_bodies_verified', 10),
                       ('actual_public_exacts_verified', 4)):
        require(integer(receipt[key], key) == count, 'compiled-input gate coverage differs: ' + key)
    compiled = retained_json(root, origin['compiled_identities'], 'origin/compiled-identities.json')
    require(receipt['compiled_identities'] == {key: origin['compiled_identities'][key] for key in ('bytes', 'sha256')}
            and set(compiled) == {'parent', 'candidate'}, 'compiled-input identity sidecar differs')
    for role, identity in compiled.items():
        old = original['builds'][role]
        require(identity['commit'] == old['commit'] and identity['tree'] == old['tree'],
                'compiled-input gate source differs: ' + role)
        for field, originals, kind, location in (
                ('executables', old['executables'], 'elf', ''),
                ('runtime_bodies', old['runtime_libraries'], 'rlib', 'runtime-libraries/')):
            bodies = identity[field]
            require(set(bodies) == set(originals), 'compiled-input body inventory differs: ' + role)
            for name, item in bodies.items():
                expected_member = 'demand-performance-evidence/' + role + '/' + location + name + ('.rlib' if kind == 'rlib' else '')
                require(item['member'] == expected_member and item['kind'] == kind
                        and item['magic_checked'] is True and item['body_rehashed'] is True
                        and all(item[key] == originals[name][key] for key in ('bytes', 'sha256')),
                        'compiled-input body identity differs: ' + role + '/' + name)
        public = identity['public_exacts']
        require(len(public) == 2 and {item['target'] for item in public} == set(p['common_oracles']),
                'compiled-input public exact inventory differs')
        old_public = {item['target']: item for item in old['public_oracles']['executed']}
        for item in public:
            require(item['exact'] == p['common_oracles'][item['target']]
                    and integer(item['passed'], 'original public passes') == 1
                    and integer(item['failed'], 'original public failures') == 0
                    and item['stdout_sha256'] == old_public[item['target']]['stdout_sha256']
                    and item['test_ELF_body_available'] is False,
                    'compiled-input public exact result/body scope differs')
            sha(item['listing_sha256'], 'original public list SHA256')
    command = names['origin-compiled-gate']
    start = integer(command['started_ns'], 'new-host compiled gate start', manifest['started_ns'])
    finish = integer(command['finished_ns'], 'new-host compiled gate finish', start)
    require(command.get('exit_code') == 0 and 'error' not in command and finish <= verified_ns,
            'new-host compiled gate failed or followed reuse verification')
    argv = command['command']
    require(isinstance(argv, list) and len(argv) == 8
            and Path(argv[1]).parts[-2:] == ('common', 'demand_compiled_gate.py'),
            'new-host compiled gate executed another auditor')
    flags = dict(zip(argv[2::2], argv[3::2]))
    require(set(flags) == {'--archive', '--repository', '--output'}
            and len(flags) == 3, 'new-host compiled gate omitted the full archive/native repository')
    for stream in ('stdout', 'stderr'):
        path = Path(root) / ('origin-compiled-gate.' + stream)
        item = command[stream]
        require(path.is_file() and path.stat().st_size == integer(item['bytes'], 'gate log bytes')
                and file_digest(path) == sha(item['sha256']), 'new-host compiled gate command log differs')
    return receipt


def reuse_envelope(folder, meta, manifest, names, p):
    """Keep old build clocks in their host; only new verification gates this host."""
    root = Path(folder).parent
    reuse = manifest['artifact_reuse']
    require(reuse['schema'] == 'pr158.lua-demand-artifact-reuse.v1', 'artifact reuse schema differs')
    origin = reuse['origin']
    for key in ('study_commit', 'run_id', 'artifact_id', 'archive_sha256'):
        require(origin[key] == REUSE_ORIGIN[key], 'artifact reuse origin differs: ' + key)
    require(origin['manifest'] == REUSE_ORIGIN['manifest'] and origin['metadata'] == REUSE_ORIGIN['metadata'],
            'artifact reuse original manifest/metadata anchors differ')
    original = retained_json(root, origin['manifest'], 'origin/manifest.json')
    old_meta = retained_json(root, origin['metadata'], 'origin/demand-aa/metadata.json')
    require('artifact_reuse' not in original, 'recursive artifact reuse is forbidden')
    require(original['status'] == 'partial' and original['demand_ab_started'] is False
            and old_meta['comparison'] == 'AA', 'original failed-run boundary differs')
    origin_folder = root / 'origin/demand-aa'
    # These checks use the original host's metadata and never read its partial
    # rows or completion marker. They cannot accept old performance samples.
    identities(old_meta, p)
    execution_envelope(origin_folder, old_meta, p)
    original_names = {item['name']: item for item in original['commands']}
    paired_meta = {**old_meta, 'comparison': 'AB', 'identities': {
        'parent': original['builds']['parent'], 'peer': original['builds']['candidate']}}
    identities(paired_meta, p)
    validate_build_binding(origin_folder, paired_meta, original, original_names)
    require(manifest['source_proof'] == original['source_proof'], 'reused source provenance was rewritten')
    verified = integer(reuse['verified_ns'], 'new-host artifact verification', manifest['started_ns'])
    require(verified <= meta['started_ns'] <= manifest['global_deadline_ns'],
            'new-host artifact verification followed observation start')
    reuse_source_gate(root, origin, original, manifest, names, p, verified)
    require(set(manifest['builds']) == set(reuse['executables']) == {'parent', 'candidate'},
            'reused executable role inventory differs')
    for role, current in manifest['builds'].items():
        old = original['builds'][role]
        require({key: value for key, value in current.items() if key != 'executables'}
                == {key: value for key, value in old.items() if key != 'executables'},
                'reused build provenance changed beyond executable paths: ' + role)
        require(set(current['executables']) == set(reuse['executables'][role]) == {'driver', 'server'},
                'reused executable kind inventory differs')
        for kind, item in current['executables'].items():
            prior = old['executables'][kind]
            mapped = reuse['executables'][role][kind]
            require(set(item) == set(prior) == {'path', 'bytes', 'sha256'}
                    and all(item[key] == prior[key] for key in ('bytes', 'sha256'))
                    and mapped == {'origin_path': prior['path'], 'new_path': item['path'],
                                   'bytes': item['bytes'], 'sha256': item['sha256']},
                    'reused executable identity/path mapping differs: ' + role + '/' + kind)
        for name, fingerprint in current['common_driver_sources'].items():
            path = (root / 'common' / name).resolve()
            require(manifest['common_files'].get(name) == fingerprint
                    and path.is_relative_to((root / 'common').resolve()) and path.is_file()
                    and file_digest(path) == fingerprint, 'reused driver source is not the original ELF input')
    for role, value in meta['identities'].items():
        source = 'parent' if role == 'parent' or meta['comparison'] == 'AA' else 'candidate'
        require(value == manifest['builds'][source], 'panel identity differs from reused original build')
    forbidden = {role + '/' + suffix for role in ('parent', 'candidate') for suffix in (
        'source-manifest-before', 'cargo-build', 'link-driver', 'public-oracle-build', 'public-lua_runtime-list',
        'public-lua_runtime', 'public-tcp-list', 'public-tcp', 'source-manifest-after')}
    require(not forbidden.intersection(names), 'reuse run falsely claims new product builds/public executions')
    bindings = {'reuse_origin_manifest_sha256': origin['manifest']['sha256'],
                'reuse_source_audit_sha256': origin['source_audit']['sha256'],
                'reuse_compiled_identities_sha256': origin['compiled_identities']['sha256']}
    if meta['comparison'] != 'SMOKE':
        bindings['reuse_smoke_analysis_sha256'] = validate_completed_smoke(root, meta, manifest, names, p)
    return bindings


def execution_envelope(folder, meta, p):
    manifest = read_json(folder.parent / 'manifest.json')
    require(manifest['protocol'] == p, 'coordinator used another protocol')
    start = integer(manifest['started_ns'], 'global study start')
    deadline = integer(manifest['global_deadline_ns'], 'global deadline', start)
    require(deadline == start + p['budgets']['global_soft_seconds'] * NS
            and deadline == meta['global_deadline_ns'], 'global prospective budget differs')
    require(manifest['no_retry'] is True and manifest['native_profile_overrides'] == {}, 'retry/profile override policy differs')
    allowed = {integer(value, 'allowed CPU') for value in manifest['affinity']}
    reserved = {}
    for role in ('server', 'driver'):
        raw = manifest[role + '_cpus']
        require(isinstance(raw, str) and re.fullmatch(r'\d+(,\d+)*', raw) is not None, 'invalid reserved CPU set')
        cores = [int(value) for value in raw.split(',')]
        require(len(cores) == len(set(cores)) and set(cores) <= allowed, 'reserved CPUs duplicate/escape affinity')
        reserved[role] = set(cores)
    require(not (reserved['server'] & reserved['driver']), 'server and driver CPU sets overlap')
    topology_path = folder.parent / 'cpu-topology.json'
    topology = read_json(topology_path)
    require(topology == manifest['cpu_topology'], 'retained guest topology differs from coordinator inventory')
    validate_cpu_topology(topology, manifest, p)
    gate = manifest['private_correctness_gate']
    require(gate['sha256'] == p['required_correctness_gate']['receipt_sha256'], 'private correctness receipt changed')
    receipt = read_json(folder.parent / 'private-correctness-receipt.json')
    require(file_digest(folder.parent / 'private-correctness-receipt.json') == gate['sha256']
            and receipt == gate['receipt'], 'private correctness receipt does not accept exact original bytes')
    validate_private_receipt(receipt, p)
    independent = manifest['private_correctness_audit']
    require(independent['sha256'] == p['required_correctness_gate']['audit_receipt_sha256'],
            'independent private audit receipt fingerprint changed')
    independent_path = folder.parent / 'private-independent-audit.json'
    audit_receipt = read_json(independent_path)
    require(file_digest(independent_path) == sha(independent['sha256'])
            and independent_path.stat().st_size == integer(independent['bytes'], 'independent audit bytes', 1)
            and audit_receipt == independent['receipt'], 'independent private audit original bytes differ')
    validate_private_audit(audit_receipt, receipt, gate['sha256'], p)
    proof = manifest['source_proof']
    require(proof['verified'] is True, 'source/profile proof absent')
    production = proof['production_base']
    require(production['verified'] is True and production['commit'] == p['production_base']
            and production['tree'] == p['production_base_tree'], 'original production/common-parent source proof differs')
    for role in ('parent', 'candidate'):
        require(proof['roles'][role]['commit'] == p[role + '_commit']
                and proof['roles'][role]['tree'] == p[role + '_tree'], 'coordinator source proof changed')
    names = {}
    for command in manifest['commands']:
        require(command['name'] not in names, 'coordinator retried a named command')
        names[command['name']] = command
    reuse = {}
    if 'artifact_reuse' in manifest:
        reuse = reuse_envelope(folder, meta, manifest, names, p)
    else:
        for role in ('parent', 'candidate'):
            for suffix in ('source-manifest-before', 'cargo-build', 'link-driver', 'public-oracle-build',
                           'public-lua_runtime-list', 'public-lua_runtime', 'public-tcp-list', 'public-tcp',
                           'source-manifest-after'):
                command = names[role + '/' + suffix]
                require(command.get('exit_code') == 0 and 'error' not in command
                        and integer(command['finished_ns'], 'prerequisite finish') <= meta['started_ns'],
                        'build/common oracle overlapped or followed measurements')
        validate_build_binding(folder, meta, manifest, names)
    if meta['comparison'] == 'AB':
        require(manifest['demand_ab_started'] is True and manifest['aa_gate']['ab_allowed'] is True,
                'AB was released without all AA gates')
        finished = names['demand-aa-analysis']['finished_ns']
        require(names['demand-aa-analysis'].get('exit_code') == 0 and finished <= meta['started_ns'],
                'AB started before independent all-family AA analysis')
    return {**reuse, 'started_ns': start, 'deadline_ns': deadline, 'private_gate_sha256': gate['sha256'],
            'private_audit_sha256': independent['sha256'], 'cpu_topology_sha256': file_digest(topology_path),
            'server_cpus': manifest['server_cpus'], 'driver_cpus': manifest['driver_cpus']}


def smoke_plan(p):
    """One contract-only pass; it never supplies an AA or AB observation."""
    rows = []
    for index, case in enumerate(cases(p)):
        roles = ('parent', 'peer') if index % 2 == 0 else ('peer', 'parent')
        for order, role in enumerate(roles):
            rows.append({'cell': len(rows), 'comparison': 'SMOKE', **case,
                         'block': 0, 'rep': 0, 'pair_index': 0, 'order': order, 'role': role})
    return rows


def audit_smoke(folder, p):
    """Re-read all actual contract reports with full unchanged sample floors."""
    folder = Path(folder)
    meta = read_json(folder / 'metadata.json')
    require(meta['schema'] == p['panel_schema'] and meta['protocol'] == p
            and meta['comparison'] == 'SMOKE' and meta['scope'] == 'contract-only-no-adoption',
            'contract smoke identity/scope differs')
    identities(meta, p)
    manifest = read_json(folder.parent / 'manifest.json')
    require('artifact_reuse' in manifest, 'contract smoke is only declared for exact artifact reuse')
    envelope = execution_envelope(folder, meta, p)
    expected = smoke_plan(p)
    require(len(expected) == 108, 'contract smoke inventory differs')
    errors, observations = [], []
    started = integer(meta['started_ns'], 'contract smoke start', envelope['started_ns'])
    require(started < envelope['deadline_ns'], 'contract smoke started after global budget')
    if read_json(folder / 'plan.json') != expected:
        errors.append('contract smoke plan/order differs')
    if (folder / 'partial.json').exists():
        errors.append('partial contract smoke cannot be accepted or resumed')
    previous_end, previous_ledger = started, None
    source = folder / 'runs.jsonl'
    if source.exists():
        with source.open() as stream:
            for index, line in enumerate(stream):
                try:
                    row = loads(line)
                    require(index < len(expected) and all(row[key] == value for key, value in expected[index].items()),
                            'contract smoke row identity/order differs')
                    for key in ('cell', 'block', 'rep', 'pair_index', 'order'):
                        integer(row[key], 'contract planned ' + key)
                    require(row['cell_lifecycle']['start_ns'] >= previous_end
                            and row['cell_lifecycle']['end_ns'] <= envelope['deadline_ns'],
                            'contract smoke cell overlaps or escapes global budget')
                    report, path = referenced_report(folder, row['driver_report'], f'cell-{index:04d}/driver.stdout')
                    reopened = None
                    if row['reopen'] is not None:
                        reopened, reopened_path = referenced_report(folder, row['reopen']['driver_report'],
                                                                     f'cell-{index:04d}/reopen-driver/driver.stdout')
                        command_receipt(reopened_path, row['reopen']['driver_report'], reopened, row,
                                        meta['identities'][row['role']], True, envelope['driver_cpus'])
                    command_receipt(path, row['driver_report'], report, row, meta['identities'][row['role']],
                                    cpus=envelope['server_cpus'] if row['path'] == 'embedded' else envelope['driver_cpus'])
                    if row['path'] == 'tcp':
                        server_command(row['server'], row, meta['identities'][row['role']], envelope['server_cpus'])
                        if row['reopen'] is not None:
                            server_command(row['reopen']['server'], row, meta['identities'][row['role']], envelope['server_cpus'])
                            require(row['server']['command'][-2] == row['reopen']['server']['command'][-2],
                                    'contract smoke reopen changed its storage directory')
                    value = validate_result(row, report, p, reopened)
                    ledger_continuity(previous_ledger, row['cell_lifecycle'])
                    previous_ledger = row['cell_lifecycle']
                    previous_end = row['cell_lifecycle']['end_ns']
                    observations.append({'cell': index, 'valid': True})
                    # No metrics, ratios or quality gates are exported from this
                    # contract pass. Full raw observations remain in their files.
                    del value, report, reopened
                except (OSError, ValueError, KeyError, TypeError, OverflowError, StopIteration) as error:
                    errors.append(f'contract cell {index}: {error}')
                    observations.append({'cell': index, 'valid': False, 'error': repr(error)})
    if len(observations) != len(expected):
        errors.append(f'expected {len(expected)} contract rows, observed {len(observations)}')
    try:
        complete = read_json(folder / 'complete.json')
        require(complete['status'] == 'complete' and complete['cells'] == len(expected)
                and complete['no_retry'] is True and complete['scope'] == 'contract-only-no-adoption',
                'contract smoke completion receipt differs')
        finished = integer(complete['finished_ns'], 'contract smoke finish', previous_end)
        require(finished <= envelope['deadline_ns'], 'contract smoke exceeded global budget')
    except (OSError, ValueError, KeyError, TypeError) as error:
        finished = None
        errors.append('contract completion: ' + repr(error))
    return {'schema': 'pr158.lua-demand-smoke-analysis.v1', 'valid': not errors,
            'comparison': 'SMOKE', 'scope': 'contract-only-no-adoption', 'no_adoption': True,
            'cells': len(observations), 'expected_cells': len(expected), 'errors': errors,
            'started_ns': started, 'finished_ns': finished, 'observations': observations,
            'runs_sha256': file_digest(source) if source.is_file() else None,
            'protocol_canonical_sha256': PROTOCOL_SHA256,
            'binary_sha256': {role: {kind: item['sha256'] for kind, item in identity['executables'].items()}
                              for role, identity in meta['identities'].items()},
            'global_deadline_ns': envelope['deadline_ns'],
            'private_gate_sha256': envelope['private_gate_sha256'],
            'private_audit_sha256': envelope['private_audit_sha256'],
            'cpu_topology_sha256': envelope['cpu_topology_sha256'],
            'artifact_reuse': {key: value for key, value in envelope.items() if key.startswith('reuse_')}}


def validate_completed_smoke(root, meta, manifest, names, p):
    """A stored success flag never replaces revalidation of the 108 raw cells."""
    result = audit_smoke(Path(root) / 'demand-smoke', p)
    require(result['valid'] is True and result['cells'] == 108 and result['no_adoption'] is True,
            'complete contract smoke did not pass before performance observations')
    saved_path = Path(root) / 'demand-smoke-analysis.json'
    declared = manifest['smoke_gate']
    require(declared['status'] == 'passed' and declared['cells'] == 108
            and declared['scope'] == 'contract-only-no-adoption' and declared['no_adoption'] is True,
            'contract smoke declaration changes its scope')
    saved = retained_json(root, declared['analysis'], 'demand-smoke-analysis.json')
    require(saved == result, 'retained smoke analysis differs from fresh raw reconstruction')
    panel, command = names['demand-smoke-panel'], names['demand-smoke-analysis']
    require(panel.get('exit_code') == command.get('exit_code') == 0
            and 'error' not in panel and 'error' not in command, 'contract smoke commands did not complete')
    require(integer(panel['started_ns'], 'smoke command start', manifest['started_ns']) <= result['started_ns']
            <= result['finished_ns'] <= integer(panel['finished_ns'], 'smoke command finish')
            <= integer(command['started_ns'], 'smoke analysis start')
            <= integer(command['finished_ns'], 'smoke analysis finish') <= meta['started_ns'],
            'smoke verification overlapped or followed performance observations')
    for entry, filename in ((panel, 'lua_demand_panel.py'), (command, 'lua_demand_smoke.py')):
        argv = entry['command']
        require(isinstance(argv, list) and len(argv) >= 2
                and Path(argv[1]).parts[-2:] == ('common', filename), 'contract smoke executed another tool')
    return file_digest(saved_path)


def _audit_panel(folder, p, derived_output=None):
    folder = Path(folder)
    meta = read_json(folder / 'metadata.json')
    require(meta['schema'] == p['panel_schema'] and meta['protocol'] == p
            and meta['comparison'] in ('AA', 'AB'), 'panel protocol differs')
    identities(meta, p)
    envelope = execution_envelope(folder, meta, p)
    expected = plan(p, meta['comparison'])
    errors = []
    started = integer(meta['started_ns'], 'panel start', envelope['started_ns'])
    require(started < envelope['deadline_ns'], 'panel started after global budget')
    if read_json(folder / 'plan.json') != expected:
        errors.append('frozen plan/order differs')
    if (folder / 'partial.json').exists():
        errors.append('partial receipt retained; panel cannot be accepted or resumed')
    rows, values, observations = [], [], []
    previous_end = started
    previous_ledger = None
    source = folder / 'runs.jsonl'
    if source.exists():
        with source.open() as stream:
            for index, line in enumerate(stream):
                try:
                    row = loads(line)
                    require(index < len(expected) and all(row[key] == value for key, value in expected[index].items()),
                            'chronological row identity/order differs')
                    for key in ('cell', 'block', 'rep', 'pair_index', 'order'):
                        integer(row[key], 'planned ' + key)
                    require(row['cell_lifecycle']['start_ns'] >= previous_end,
                            'cells overlap or run out of chronological order')
                    require(row['cell_lifecycle']['end_ns'] <= envelope['deadline_ns'], 'cell exceeded global budget')
                    report, path = referenced_report(folder, row['driver_report'], f'cell-{index:04d}/driver.stdout')
                    reopened = None
                    if row['reopen'] is not None:
                        reopened, reopened_path = referenced_report(folder, row['reopen']['driver_report'],
                                                                     f'cell-{index:04d}/reopen-driver/driver.stdout')
                        command_receipt(reopened_path, row['reopen']['driver_report'], reopened, row,
                                        meta['identities'][row['role']], True, envelope['driver_cpus'])
                    command_receipt(path, row['driver_report'], report, row, meta['identities'][row['role']],
                                    cpus=envelope['server_cpus'] if row['path'] == 'embedded' else envelope['driver_cpus'])
                    if row['path'] == 'tcp':
                        server_command(row['server'], row, meta['identities'][row['role']], envelope['server_cpus'])
                        if row['reopen'] is not None:
                            server_command(row['reopen']['server'], row, meta['identities'][row['role']], envelope['server_cpus'])
                            require(row['server']['command'][-2] == row['reopen']['server']['command'][-2],
                                    'TCP reopen used another native storage directory')
                    value = validate_result(row, report, p, reopened)
                    ledger_continuity(previous_ledger, row['cell_lifecycle'])
                    previous_ledger = row['cell_lifecycle']
                    previous_end = row['cell_lifecycle']['end_ns']
                    if value['pulse'] is not None:
                        if derived_output is not None:
                            derived_output.write(json.dumps({'cell': index, 'comparison': meta['comparison'],
                                'windows': value['pulse']['windows']}, separators=(',', ':')) + '\n')
                        for window in value['pulse']['windows']:
                            for scope in ('schedule', 'service'):
                                del window[scope]['histogram_ns']
                    rows.append({key: row[key] for key in PLAN_FIELDS})
                    values.append({'metrics': value['metrics']})
                    observations.append({**expected[index], 'valid': True, **value})
                    # Only this one report/raw arrival table is resident. The
                    # pairing and observation arrays contain scalar summaries.
                    del report, reopened
                except (OSError, ValueError, KeyError, TypeError, OverflowError, StopIteration) as error:
                    errors.append(f'cell {index}: {error}')
                    if index < len(expected):
                        rows.append(expected[index]); values.append(None)
                    observations.append({'cell': index, 'valid': False, 'error': repr(error)})
    if len(observations) != len(expected):
        errors.append(f'expected {len(expected)} rows, observed {len(observations)}')
    try:
        complete = read_json(folder / 'complete.json')
        require(complete['status'] == 'complete' and complete['cells'] == len(expected)
                and complete['no_retry'] is True, 'panel completion receipt differs')
        finished = integer(complete['finished_ns'], 'panel finish', previous_end)
        require(finished <= envelope['deadline_ns'], 'panel completion exceeded global budget')
    except (OSError, ValueError, KeyError, TypeError) as error:
        finished = None
        errors.append('completion receipt: ' + repr(error))
    summaries = paired(rows, values, p, meta['comparison'])
    failures = [item['case'] for item in summaries if item['aa_passed'] is False]
    valid = not errors and all(item['complete'] for item in summaries)
    return {'schema': 'pr158.lua-demand-analysis.v1', 'directory': str(folder), 'comparison': meta['comparison'],
            'valid': valid, 'errors': errors, 'expected_rows': len(expected), 'observed_rows': len(observations),
            'started_ns': started, 'finished_ns': finished, 'global_deadline_ns': envelope['deadline_ns'],
            'private_gate_sha256': envelope['private_gate_sha256'],
            'private_audit_sha256': envelope['private_audit_sha256'],
            'cpu_topology_sha256': envelope['cpu_topology_sha256'],
            'artifact_reuse': {key: value for key, value in envelope.items() if key.startswith('reuse_')},
            'binary_sha256': {role: {name: item['sha256'] for name, item in identity['executables'].items()}
                              for role, identity in meta['identities'].items()},
            'cases': summaries, 'observations': observations,
            'aa_gate': {'ab_allowed': valid and not failures, 'failed_cases': failures,
                        'policy': 'All 54 cases/all six blocks before any AB; overall and both execution-order strata medians must pass unchanged bounds; original same-ELF pairs; no retries.'}
                       if meta['comparison'] == 'AA' else None,
            'methods': {'quantile': 'nearest rank ceil(N*p/100); all exact integer-ns frequencies retained or reconstructible from raw arrivals',
                        'pair_summary': 'all 6/24 within-pair ratios, six block medians, median/min/max; no IID assumption or bootstrap',
                        'cpu': 'Cold and activation complete-child family; steady measured unique PID CPU; alternate ledgers never added',
                        'tail': 'No cold P99; overlap and Lua event samples below 10000 descriptive only',
                        'binary_scope': 'Actual build/oracle identity receipts checked; this measurement auditor does not claim to rehash ELF bodies',
                        'decision_scope': 'No automatic Pareto adoption claim; fixed offered rate is not a throughput improvement'}}


def audit(folder, p, derived_output=None):
    """Standalone preflight audits AA only. AB requires the two-input CLI."""
    meta = read_json(Path(folder) / 'metadata.json')
    require(meta['comparison'] == 'AA', 'standalone AB audit is forbidden; re-audit AA and AB in the same invocation')
    return _audit_panel(folder, p, derived_output)


def input_order(folders):
    comparisons = [read_json(Path(folder) / 'metadata.json')['comparison'] for folder in folders]
    require(comparisons in (['AA'], ['AA', 'AB']),
            'inputs must be AA only or AA then AB; standalone AB cannot prove its prospective gate')
    return comparisons


def comparison(panels):
    require(len(panels) in (1, 2) and all(panel['valid'] for panel in panels), 'one or more panels incomplete/invalid')
    if len(panels) == 1:
        require(panels[0]['comparison'] == 'AA', 'standalone AB acceptance requires same-invocation AA re-audit')
    if len(panels) == 2:
        require([panel['comparison'] for panel in panels] == ['AA', 'AB'], 'panels must be AA then AB')
        require(panels[0]['aa_gate']['ab_allowed'] is True, 'AB exists despite failed AA')
        require(panels[0]['finished_ns'] <= panels[1]['started_ns'], 'AB began before all AA observations completed')
        require(panels[0]['binary_sha256']['parent'] == panels[1]['binary_sha256']['parent'], 'parent ELF changed between panels')
        require(panels[0]['global_deadline_ns'] == panels[1]['global_deadline_ns']
                and panels[0]['private_gate_sha256'] == panels[1]['private_gate_sha256']
                and panels[0]['private_audit_sha256'] == panels[1]['private_audit_sha256']
                and panels[0]['cpu_topology_sha256'] == panels[1]['cpu_topology_sha256'],
                'panels do not share the same experiment/gate')
        require(panels[0].get('artifact_reuse') == panels[1].get('artifact_reuse'),
                'panels do not share the same reused artifacts/contract smoke')
    return True


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--protocol', type=Path, required=True)
    parser.add_argument('--input', type=Path, action='append', required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    args.output.parent.mkdir(parents=True, exist_ok=True)
    output = {'valid': False, 'errors': [], 'panels': []}
    try:
        protocol = load_protocol(args.protocol)
        input_order(args.input)
        for index, folder in enumerate(args.input):
            derived = args.output.with_name(args.output.stem + f'.windows-{index}.jsonl')
            if index == 1:
                prior = output['panels'][0]
                require(prior['valid'] and prior['aa_gate']['ab_allowed'],
                        'AB audit blocked: the same-invocation AA re-audit did not pass all prospective gates')
            with derived.open('w') as stream:
                result = _audit_panel(folder, protocol, stream)
            result['derived_windows'] = {'path': str(derived), 'bytes': derived.stat().st_size,
                                         'sha256': file_digest(derived)}
            output['panels'].append(result)
        comparison(output['panels'])
        if len(output['panels']) == 1:
            output = output['panels'][0]
        output['valid'] = True
    except (OSError, ValueError, KeyError, TypeError, OverflowError) as error:
        output['valid'] = False
        output['errors'].append(repr(error))
    args.output.write_text(json.dumps(output, indent=2, sort_keys=True, allow_nan=False) + '\n')
    return 0 if output['valid'] else 1


if __name__ == '__main__':
    raise SystemExit(main())
