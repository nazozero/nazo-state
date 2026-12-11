"""Independent numeric reconstruction; no producer-module imports."""
from collections import Counter
from decimal import Decimal
import hashlib
import json
import math
from pathlib import Path
import re
import statistics

NS = 1_000_000_000
LIMIT = 64 * 1024 * 1024
TAIL = 10_000
FIELDS = ('family', 'path', 'mode', 'workload')
FAMILIES = ('cold', 'steady', 'activation')
WORK = {
    'cold': ('demand_cold_ping', 'demand_cold_eval', 'demand_cold_function'),
    'steady': ('demand_hot_get_unused', 'demand_hot_get_active', 'demand_hot_eval', 'demand_hot_fcall'),
    'activation': ('demand_pulse_eval', 'demand_pulse_function'),
}
BOUNDS = {
    'cold': {'first_use_cost_ns': .10, 'complete_cell_wall_ns': .10,
             'complete_cell_children_cpu_ns': .10},
    'steady': {'throughput_ops_s': .05, 'measure_unique_cpu_ns_per_ack': .05,
               'measure_p99_ns': .15},
    'activation': {'window_0_schedule_p99_ns': .15, 'window_1_schedule_p99_ns': .15,
                   'window_2_schedule_p99_ns': .15,
                   'complete_cell_children_cpu_ns_per_workload_ack': .05},
}


class Invalid(ValueError):
    pass


class Audit:
    def __init__(self):
        self.checks = 0

    def require(self, condition, message):
        self.checks += 1
        if not condition:
            raise Invalid(message)

    def integer(self, value, label, minimum=0):
        self.require(type(value) is int and value >= minimum, label + ': noninteger/out of range')
        return value


def digest(path):
    h = hashlib.sha256()
    with Path(path).open('rb') as stream:
        for part in iter(lambda: stream.read(1024 * 1024), b''):
            h.update(part)
    return h.hexdigest()


def decode(raw):
    def unique(items):
        out = {}
        for key, value in items:
            if key in out:
                raise Invalid('duplicate JSON key: ' + key)
            out[key] = value
        return out
    def bad(value):
        raise Invalid('nonfinite JSON token: ' + value)
    def finite(value):
        number = float(value)
        if not math.isfinite(number):
            raise Invalid('nonfinite JSON number: ' + value)
        return number
    return json.loads(raw, object_pairs_hook=unique, parse_constant=bad, parse_float=finite)


def read_json(path):
    path = Path(path)
    if path.stat().st_size > LIMIT:
        raise Invalid('audit size guard exceeded; input retained, never truncated: ' + str(path))
    return decode(path.read_bytes())


def referenced(a, base, value, expected):
    a.require(value['path'] == expected, 'raw reference names another cell/body')
    path = (base / value['path']).resolve()
    a.require(path.is_relative_to(base.resolve()) and path.is_file(), 'raw reference escapes or is absent')
    a.require(path.stat().st_size == a.integer(value['bytes'], 'reference bytes')
              and digest(path) == value['sha256'], 'raw body hash/size differs')
    return read_json(path)


def case_inventory():
    return [dict(zip(FIELDS, (family, path, mode, workload)))
            for family in FAMILIES for path in ('embedded', 'tcp')
            for mode in ('memory', 'write', 'sync') for workload in WORK[family]]


def schedule(comparison):
    index = 0
    for block in range(6):
        for case_id, case in enumerate(case_inventory()):
            repeat = 1 if case['family'] == 'steady' else 4
            for rep in range(repeat):
                roles = ('parent', 'peer') if (case_id + block + rep) % 2 == 0 else ('peer', 'parent')
                for order, role in enumerate(roles):
                    yield dict(case, cell=index, comparison=comparison, block=block, rep=rep,
                               pair_index=block * repeat + rep, order=order, role=role)
                    index += 1


def summary(counts, *, tail=True):
    size = sum(counts.values())
    if not size:
        return {'count': 0, 'sum_ns': 0, 'min_ns': None, 'max_ns': None,
                'p50_ns': None, 'p99_ns': None}
    # Work with exact integer counts. Neither interpolated quantiles nor
    # averages of per-bin percentiles are used.
    ranks = [(size + 1) // 2, (99 * size + 99) // 100]
    values = []
    for rank in ranks:
        total = 0
        for value, count in sorted(counts.items()):
            total += count
            if total >= rank:
                values.append(value)
                break
    return {'count': size, 'sum_ns': sum(v * n for v, n in counts.items()),
            'min_ns': min(counts), 'max_ns': max(counts), 'p50_ns': values[0],
            'p99_ns': values[1] if tail and size >= TAIL else None}


def histogram(a, rows, count):
    a.integer(count, 'histogram count')
    a.require(isinstance(rows, list), 'histogram is not a list')
    values = Counter()
    last = -1
    for item in rows:
        a.require(isinstance(item, list) and len(item) == 2, 'bad histogram bin')
        ns, n = item
        a.integer(ns, 'latency ns'); a.integer(n, 'bin frequency', 1)
        a.require(ns > last, 'histogram bins are not unique/increasing')
        last = ns
        values[ns] = n
    a.require(sum(values.values()) == count, 'histogram sample count differs')
    return values


def span(a, value, label):
    start = a.integer(value['start_ns'], label + ' start')
    end = a.integer(value['end_ns'], label + ' end', start)
    a.require(a.integer(value['wall_ns'], label + ' wall') == end - start, label + ' wall arithmetic')
    return start, end


def cpu(a, value, path):
    owners = ('driver',) if path == 'embedded' else ('driver', 'server')
    total = 0
    result = {}
    for owner in owners:
        before = a.integer(value[owner + '_before_ns'], owner + ' CPU before')
        after = a.integer(value[owner + '_after_ns'], owner + ' CPU after', before)
        delta = a.integer(value[owner + '_ns'], owner + ' CPU delta')
        a.require(delta == after - before, owner + ' raw process-clock delta differs')
        total += delta
        result[owner] = delta
    if path == 'embedded':
        a.require(all(value['server' + suffix] is None for suffix in ('_before_ns', '_after_ns', '_ns')),
                  'Embedded duplicated itself as a server process')
        result['server'] = 0
    a.require(a.integer(value['total_ns'], 'unique process CPU') == total, 'unique process CPU was duplicated/omitted')
    result['total'] = total
    return result


def memory(a, value, path):
    a.require(isinstance(value, dict) and set(value) == {'driver', 'server'}, 'memory owners differ')
    for owner in ('driver', 'server'):
        item = value[owner]
        if owner == 'server' and path == 'embedded':
            a.require(item is None, 'Embedded memory has a duplicate server')
        else:
            a.require(isinstance(item, dict) and set(item) == {'rss_kib', 'pss_kib', 'threads'},
                      'memory field inventory differs')
            for key in ('rss_kib', 'pss_kib', 'threads'):
                a.integer(item[key], 'memory ' + key, int(key == 'threads'))


def trace(case, measured):
    """Construct the public command ledger from declared business operations."""
    family, path, mode, workload = (case[k] for k in FIELDS)
    function = workload in ('demand_cold_function', 'demand_hot_fcall', 'demand_pulse_function')
    entries = [('open', [])]
    if family == 'cold':
        first = {'demand_cold_ping': 'ping', 'demand_cold_eval': 'eval',
                 'demand_cold_function': 'function_load'}[workload]
        entries.append(('first', [first]))
        if function:
            entries.append(('business_first', ['fcall']))
    else:
        prep = ['set', 'set']
        if workload == 'demand_hot_get_active':
            prep.append('eval')
        elif workload == 'demand_hot_fcall':
            prep.append('function_load')
        entries.append(('prepare', prep))
        if family == 'steady':
            action = 'eval' if workload == 'demand_hot_eval' else 'fcall' if function else 'get'
            # Counts are represented compactly; never materialize N commands.
            entries += [('cold', Counter({action: 1})), ('warmup', Counter({action: 32})),
                        ('measure', Counter({action: measured}))]
        else:
            commands = Counter(get=30000)
            commands.update(['function_load', 'fcall', 'fcall'] if function else ['eval', 'eval'])
            entries.append(('pulse', commands))
    verify = ['get'] * (1 if family == 'cold' else 2)
    if function:
        verify.append('function_list')
    if path == 'tcp':
        verify.append('info')
    entries.append(('verify', verify))
    if path == 'embedded':
        entries.append(('native_verify', []))
    entries.append(('close', []))
    if path == 'embedded' and mode != 'memory':
        entries += [('reopen', verify), ('reopen_close', [])]
    return [(name, Counter(items)) for name, items in entries]


def phases(a, report, case):
    path, family = case['path'], case['family']
    measured = next((v['commands'] for v in report['phases'] if v['name'] == 'measure'), 0)
    a.integer(measured, 'measurement count', TAIL if family == 'steady' else 0)
    expected = trace(case, measured)
    a.require([v['name'] for v in report['phases']] == [name for name, _ in expected], 'phase order/inventory differs')
    life = report['lifecycle']
    begin, end = span(a, life, 'lifecycle')
    life_cpu = cpu(a, life['cpu'], path)
    if family == 'cold':
        a.require(life['memory_before'] is None and life.get('memory_observation') ==
                  'initial_snapshot_deferred_until_business_ack', 'cold initial memory probe was not deferred')
    else:
        memory(a, life['memory_before'], path)
        a.require('memory_observation' not in life, 'noncold lifecycle claims a deferred snapshot')
    memory(a, life['memory_after'], path)
    previous = begin
    clocks = {owner: life['cpu'][owner + '_before_ns'] for owner in ('driver', 'server') if owner == 'driver' or path == 'tcp'}
    hist, rows = {}, []
    for value, (name, kinds) in zip(report['phases'], expected):
        first, last = span(a, value, name)
        a.require(previous <= first <= last <= end, 'phases overlap or escape complete lifecycle')
        previous = last
        unique = cpu(a, value['cpu'], path)
        for owner in clocks:
            a.require(clocks[owner] <= value['cpu'][owner + '_before_ns'], 'phase process CPU clock reversed/overlapped')
            clocks[owner] = value['cpu'][owner + '_after_ns']
        if family == 'cold' and name in ('open', 'first', 'business_first'):
            a.require(value['memory_before'] is None and value['memory_after'] is None and
                      value.get('memory_observation') == 'deferred_until_business_ack', 'cold chain observed memory before ACK')
        else:
            memory(a, value['memory_before'], path); memory(a, value['memory_after'], path)
            a.require('memory_observation' not in value, 'nonquiet phase claims deferred memory')
        a.require(a.integer(value['commands'], 'phase commands') == sum(kinds.values())
                  and set(value['kinds']) == set(kinds), 'phase public command ledger differs')
        a.require(a.integer(value['business_lua_commands'], 'phase business commands') == kinds['eval'] + kinds['fcall'],
                  'business Lua count includes/excludes another operation')
        a.integer(value['retained_samples_bytes'], 'sample buffer capacity bytes', sum(kinds.values()) * 16)
        hist[name] = {}
        merged = Counter()
        for kind, n in kinds.items():
            item = value['kinds'][kind]
            a.require(a.integer(item['samples'], 'kind samples') == n == a.integer(item['checked_replies'], 'checked replies'),
                      'unverified or missing command replies')
            observed = histogram(a, item['histogram_ns'], n)
            hist[name][kind] = observed
            merged.update(observed)
        if name != 'pulse':
            a.require(summary(merged)['sum_ns'] <= value['wall_ns'], 'serial latency sum exceeds its stage')
        if name == 'measure':
            a.require(value['wall_ns'] >= 5 * NS, 'steady measure is shorter than five seconds')
        rows.append({'phase': name, 'start_ns': first, 'end_ns': last, 'wall_ns': value['wall_ns'], 'driver_cpu_ns': unique['driver'],
                     'server_cpu_ns': unique['server'], 'unique_cpu_ns': unique['total'],
                     'commands': sum(kinds.values()), 'business_lua_commands': kinds['eval'] + kinds['fcall'],
                     'retained_samples_bytes': value['retained_samples_bytes'],
                     'kind_summaries': {kind: summary(bins, tail=family != 'cold') for kind, bins in hist[name].items()},
                     'memory_before': value['memory_before'], 'memory_after': value['memory_after'],
                     **summary(merged, tail=family != 'cold')})
    for owner in clocks:
        a.require(clocks[owner] <= life['cpu'][owner + '_after_ns'], 'lifecycle CPU omits its last stage')
    return hist, rows, life_cpu


def event(a, value, kind, bracket=None):
    a.require(value['kind'] == kind and value['reply_verified'] is True, 'event kind/reply mismatch')
    start = a.integer(value['send_ns'], 'event send')
    end = a.integer(value['ack_ns'], 'event ACK', start)
    if bracket is not None:
        a.require(bracket[0] <= start <= end <= bracket[1], 'event outside its recorded phase')
    return start, end


def intersects(left, right):
    return left[0] < left[1] and right[0] < right[1] and max(left[0], right[0]) < min(left[1], right[1])


def pulse(a, value, phase, hist, workload):
    begin, end = span(a, phase, 'pulse')
    ready = a.integer(value['start_ready_ns'], 'both lanes ready', begin)
    epoch = a.integer(value['epoch_ns'], 'scheduled epoch', ready)
    a.require(a.integer(value['start_lead_ns'], 'start lead') == 20_000_000 and epoch == ready + 20_000_000,
              'readiness lead/epoch changed')
    a.require(a.integer(value['count'], 'arrival count') == 30000 and a.integer(value['interval_ns'], 'arrival interval') == 200000,
              'fixed arrival count/interval changed')
    arrivals = value['ordinary']
    a.require(isinstance(arrivals, list) and len(arrivals) == 30000, 'incomplete ordinary arrival table')
    a.integer(value['retained_arrivals_bytes'], 'arrival buffer bytes', 30000 * 32)
    events = value['events']
    function = workload == 'demand_pulse_function'
    specs = [(0, 'function_load', 0), (0, 'fcall', 1), (1, 'fcall', 2)] if function else [(0, 'eval', 1), (1, 'eval', 2)]
    a.require(isinstance(events, list) and len(events) == len(specs), 'Lua event ledger lost LOAD or a business request')
    event_hists = {}
    brackets = []
    previous = epoch
    first_start = None
    for raw, (which, kind, counter) in zip(events, specs):
        start, ack = event(a, raw, kind, (begin, end))
        planned = epoch + (which + 1) * 2 * NS
        a.require(a.integer(raw['event'], 'event index') == which and a.integer(raw['planned_ns'], 'event plan') == planned and start >= planned
                  and start >= previous, 'Lua plan/reset or serial event order changed')
        a.require(a.integer(raw['counter_after'], 'event counter') == counter == a.integer(raw['nonce'], 'event nonce'),
                  'Lua event counter/nonce prefix differs')
        event_hists.setdefault(kind, Counter())[ack - start] += 1
        if first_start is None:
            first_start = start
        if kind != 'function_load':
            brackets.append((first_start if which == 0 else start, ack))
        previous = ack
    for kind, observed in event_hists.items():
        a.require(hist[kind] == observed, 'Lua events disagree with aggregate phase histogram')
    for name, wanted in zip(('first_event', 'hot_event'), brackets):
        box = value[name]
        a.require((a.integer(box['start_ns'], 'event bracket start'), a.integer(box['end_ns'], 'event bracket end')) == wanted,
                  'event bracket omits part of its request chain')
    a.require(type(value['first_spill']) is bool and value['first_spill'] == (brackets[0][1] > epoch + 4 * NS),
              'first-event spill was hidden or invented')
    a.require(a.integer(value['hot_start_late_ns'], 'hot lateness') == brackets[1][0] - (epoch + 4 * NS), 'hot-event lateness differs')
    drained = a.integer(value['drained_ns'], 'complete drain', max(brackets[1][1], epoch))
    a.require(drained <= end, 'drain escapes pulse phase')
    window_bins = [{kind: Counter() for kind in ('schedule', 'service', 'late')} for _ in range(3)]
    window_spills = [Counter() for _ in range(3)]
    overlaps = {(event_name, interval): Counter() for event_name in ('first', 'hot')
                for interval in ('send_to_ack', 'scheduled_to_ack')}
    all_service = Counter()
    previous_ack = epoch
    for index, row in enumerate(arrivals):
        a.require(isinstance(row, list) and len(row) == 4 and all(type(x) is int for x in row), 'malformed arrival row')
        number, planned, sent, ack = row
        a.require(number == index and planned == epoch + index * 200000, 'arrival plan was reset/reordered')
        a.require(planned <= sent <= ack <= drained and previous_ack <= sent,
                  'ordinary connection is not the declared serial scheduled/ACK sequence')
        previous_ack = ack
        bins = window_bins[index // 10000]
        edge = epoch + (index // 10000 + 1) * 2 * NS
        spill = window_spills[index // 10000]
        spill['late_sends'] += int(sent > planned)
        spill['sends_at_or_after_window_end'] += int(sent >= edge)
        spill['acks_at_or_after_window_end'] += int(ack >= edge)
        bins['schedule'][ack - planned] += 1
        bins['service'][ack - sent] += 1
        bins['late'][sent - planned] += 1
        all_service[ack - sent] += 1
        for name, bracket in zip(('first', 'hot'), brackets):
            if intersects((sent, ack), bracket):
                overlaps[(name, 'send_to_ack')][ack - sent] += 1
            if intersects((planned, ack), bracket):
                overlaps[(name, 'scheduled_to_ack')][ack - planned] += 1
    a.require(all_service == hist['get'], 'raw arrivals disagree with aggregate GET histogram')
    a.require(sum(ns * n for ns, n in all_service.items()) <= phase['wall_ns'], 'serial GET lane exceeds whole phase')
    a.require(sum(ns * n for observed in event_hists.values() for ns, n in observed.items()) <= phase['wall_ns'],
              'serial Lua lane exceeds whole phase')
    windows = []
    for index, kinds in enumerate(window_bins):
        for kind, values in kinds.items():
            item = summary(values)
            a.require(item['count'] == TAIL, 'fixed window lost observations')
            windows.append({'window': index, 'latency': kind, **item, **window_spills[index]})
    overlap_rows = [{'event': name, 'interval': interval, **summary(values)}
                    for (name, interval), values in overlaps.items()]
    metrics = {'pulse_actual_workload_acks': 30000 + len(events),
               'pulse_schedule_to_last_ack_ns': arrivals[-1][3] - epoch,
               'pulse_drain_after_last_schedule_ns': drained - arrivals[-1][1],
               'pulse_first_event_ns': brackets[0][1] - brackets[0][0],
               'pulse_hot_event_ns': brackets[1][1] - brackets[1][0],
               'pulse_first_spill': int(value['first_spill']),
               'pulse_hot_start_late_ns': value['hot_start_late_ns']}
    for item in windows:
        metrics[f"window_{item['window']}_{item['latency']}_p99_ns"] = item['p99_ns']
    return metrics, windows, overlap_rows


def resp(raw):
    if not isinstance(raw, str) or re.fullmatch(r'(?:[0-9a-f]{2})*', raw) is None:
        raise Invalid('malformed retained RESP hex')
    data = bytes.fromhex(raw)
    offset = 0
    def item(depth):
        nonlocal offset
        if depth > 16 or offset >= len(data):
            raise Invalid('RESP depth/truncation')
        kind = data[offset:offset + 1]; offset += 1
        stop = data.find(b'\r\n', offset)
        if stop < 0:
            raise Invalid('RESP line terminator missing')
        line = data[offset:stop]; offset = stop + 2
        if kind == b'+':
            return line
        if kind == b':':
            return int(line)
        if kind not in (b'$', b'*'):
            raise Invalid('unexpected retained RESP type')
        count = int(line)
        if count == -1:
            return None
        if count < 0 or count > LIMIT:
            raise Invalid('RESP length out of bounds')
        if kind == b'*':
            if count > 1000:
                raise Invalid('terminal RESP array exceeds frozen driver scope')
            return [item(depth + 1) for _ in range(count)]
        value = data[offset:offset + count]
        offset += count
        if len(value) != count or data[offset:offset + 2] != b'\r\n':
            raise Invalid('truncated retained bulk')
        offset += 2
        return value
    value = item(0)
    if offset != len(data):
        raise Invalid('extra retained RESP packet')
    return value


def pair_fields(a, value):
    a.require(isinstance(value, list) and len(value) % 2 == 0, 'function metadata is not key/value pairs')
    out = {}
    for index in range(0, len(value), 2):
        key = value[index]
        a.require(isinstance(key, bytes) and key not in out, 'duplicate/nonbulk function property')
        out[key] = value[index + 1]
    return out


def terminal(a, value, case, counter, protocol):
    present = case['workload'] != 'demand_cold_ping'
    ordinary = case['family'] != 'cold'
    function = case['workload'].endswith(('function', 'fcall'))
    a.require(type(value['counter']) is int and value['counter'] == counter, 'terminal native count differs')
    for key, wanted in (('counter_present', present), ('ordinary_present', ordinary), ('function_present', function)):
        a.require(type(value[key]) is bool and value[key] == wanted, 'terminal presence flag differs: ' + key)
    a.require(resp(value['counter_reply_hex']) == (str(counter).encode() if present else None), 'actual terminal counter reply differs')
    a.require((resp(value['ordinary_reply_hex']) if ordinary else value['ordinary_reply_hex']) ==
              (b'0123456789abcdef0123456789abcdef' if ordinary else None), 'actual terminal ordinary reply differs')
    if function:
        libraries = resp(value['function_reply_hex'])
        a.require(isinstance(libraries, list) and len(libraries) == 1, 'wrong persisted library inventory')
        fields = pair_fields(a, libraries[0])
        for key, wanted in ((b'library_name', protocol['sources']['function_library'].encode()),
                            (b'engine', b'LUA'), (b'library_code', protocol['sources']['function'].encode())):
            a.require(fields.get(key) == wanted, 'actual persisted function identity/source differs')
        functions = fields.get(b'functions')
        a.require(isinstance(functions, list) and len(functions) == 1, 'wrong persisted function count')
        function_fields = pair_fields(a, functions[0])
        a.require(function_fields.get(b'name') == protocol['sources']['function_name'].encode()
                  and function_fields.get(b'flags') == [], 'actual function name/flags differ')
    else:
        a.require(value['function_reply_hex'] is None, 'unrequested function catalog probing')
    a.require(type(value['native_verified']) is bool and value['native_verified'] == (case['path'] == 'embedded'),
              'native verification scope differs')


def process_ids(a, report, path, server):
    pid = report['pids']
    a.integer(pid['driver'], 'driver PID', 1)
    if path == 'embedded':
        a.require(pid['server'] is None and server is None, 'Embedded has an external measured PID')
    else:
        a.integer(pid['server'], 'server PID', 1)
        a.require(pid['server'] == server['pid'] and pid['server'] != pid['driver'], 'TCP CPU owner PID differs')


def server_span(a, value, cold):
    a.integer(value['pid'], 'owned server PID', 1)
    a.require(value['status'] == 'closed' and value['normal_shutdown'] is True and
              type(value['exit_code']) is int and value['exit_code'] == 0 and
              value['shutdown_eof'] is True and value['shutdown_reply_hex'] == '' and
              not value.get('forced_kill', False) and 'shutdown_error' not in value and
              value['exit_before_shutdown'] is None, 'server did not complete normal owned shutdown')
    a.require(value['readiness'] == 'stdout-listener-line' and type(value['readiness_public_commands']) is int
              and value['readiness_public_commands'] == 0 and 'ping_reply_hex' not in value,
              'server startup was prewarmed by a public command')
    a.require(resp(value['shutdown_request_hex']) == [b'SHUTDOWN', b'NOW'], 'wrong shutdown operation')
    timeline = [a.integer(value[k], k) for k in
                ('before_spawn_ns', 'after_spawn_ns', 'ready_ns', 'before_shutdown_ns', 'closed_ns')]
    a.require(timeline == sorted(timeline), 'server lifecycle reversed')
    a.require(a.integer(value['spawn_to_stdout_ready_ns'], 'server startup ns') == timeline[2] - timeline[0] and
              a.integer(value['shutdown_ns'], 'server shutdown ns') == timeline[4] - timeline[3], 'server duration arithmetic differs')
    if cold:
        a.require(value['smaps_after_ready'] is None and value['status_after_ready'] is None and
                  value['ready_memory_observation'] == 'deferred_until_business_ack', 'cold server made a ready-memory probe')
    return timeline


def seconds(a, value, label):
    a.require(type(value) in (int, float) and math.isfinite(value) and value >= 0, label + ': invalid CPU seconds')
    return Decimal(str(value))


def outer_cpu(a, value, minimum_inner):
    before, after = value['children_cpu_before'], value['children_cpu_after']
    delta = Decimal(0)
    for name in ('user_seconds', 'system_seconds'):
        b, e = seconds(a, before[name], 'child CPU before'), seconds(a, after[name], 'child CPU after')
        a.require(e >= b, 'waited-child CPU went backwards')
        delta += e - b
    child = float(delta * NS)
    a.require(math.isfinite(child), 'complete family CPU overflows its numeric representation')
    a.require(child + 1_000_000 >= minimum_inner, 'complete family CPU omits measured process work')
    parent_before = a.integer(value['parent_cpu_before_ns'], 'controller CPU before')
    parent_after = a.integer(value['parent_cpu_after_ns'], 'controller CPU after', parent_before)
    return child, parent_after - parent_before


def continuity(a, previous, current):
    if previous is not None:
        a.require(current['children_cpu_before'] == previous['children_cpu_after'], 'waited-child CPU duplicated or omitted between cells')
        a.require(current['parent_cpu_before_ns'] >= previous['parent_cpu_after_ns'], 'controller CPU reset between cells')


def memory_values(prefix, value):
    if value is None:
        return {}
    return {prefix + '.' + owner + '.' + key: amount
            for owner, fields in value.items() if fields is not None for key, amount in fields.items()}


def recovery(a, report, case, expected_counter, protocol, server):
    """A TCP persistence check has its own process clocks and normal close."""
    a.require(report['schema'] == 'pr158.lua-demand-reopen.v1' and report['status'] == 'ok'
              and report['verified'] is True and report['all_replies_verified'] is True
              and report['path'] == 'tcp' and report['mode'] == case['mode']
              and report['workload'] == case['workload'] and report['protocol'] == 'RESP2'
              and report['clock'] == 'CLOCK_MONOTONIC', 'normal reopen identity/replies differ')
    process_ids(a, report, 'tcp', server)
    terminal(a, report['terminal'], case, expected_counter, protocol)
    first, last = span(a, report['lifecycle'], 'reopen lifecycle')
    total = cpu(a, report['lifecycle']['cpu'], 'tcp')
    memory(a, report['lifecycle']['memory_before'], 'tcp'); memory(a, report['lifecycle']['memory_after'], 'tcp')
    a.require('memory_observation' not in report['lifecycle'], 'reopen is not a deferred cold first use')
    values = report['phases']
    a.require([v['name'] for v in values] == ['reopen', 'reopen_close'], 'normal reopen phase inventory differs')
    verification = dict(trace(case, 0))['verify']
    previous = first
    clocks = {owner: report['lifecycle']['cpu'][owner + '_before_ns'] for owner in ('driver', 'server')}
    output = []
    for value, kinds in zip(values, (verification, Counter())):
        begin, end = span(a, value, 'reopen phase')
        a.require(previous <= begin <= end <= last, 'reopen phases overlap/escape lifecycle'); previous = end
        unique = cpu(a, value['cpu'], 'tcp')
        for owner in clocks:
            a.require(clocks[owner] <= value['cpu'][owner + '_before_ns'], 'reopen CPU ledger overlaps')
            clocks[owner] = value['cpu'][owner + '_after_ns']
        memory(a, value['memory_before'], 'tcp'); memory(a, value['memory_after'], 'tcp')
        a.require('memory_observation' not in value, 'reopen phase defers its actual snapshot')
        count = sum(kinds.values())
        a.require(a.integer(value['commands'], 'reopen commands') == count
                  and a.integer(value['business_lua_commands'], 'reopen business commands') == 0
                  and set(value['kinds']) == set(kinds), 'reopen command ledger differs')
        a.integer(value['retained_samples_bytes'], 'reopen buffer capacity', count * 16)
        merged, summaries = Counter(), {}
        for name, count in kinds.items():
            item = value['kinds'][name]
            a.require(a.integer(item['samples'], 'reopen samples') == count == a.integer(item['checked_replies'], 'reopen checked'),
                      'unchecked reopen replies')
            bins = histogram(a, item['histogram_ns'], count); merged.update(bins)
            summaries[name] = summary(bins, tail=False)
        a.require(sum(t * n for t, n in merged.items()) <= value['wall_ns'], 'reopen serial latency exceeds phase')
        output.append({'phase': 'tcp_' + value['name'], 'start_ns': begin, 'end_ns': end, 'wall_ns': end - begin,
                       'driver_cpu_ns': unique['driver'], 'server_cpu_ns': unique['server'], 'unique_cpu_ns': unique['total'],
                       'commands': sum(kinds.values()), 'business_lua_commands': 0,
                       'retained_samples_bytes': value['retained_samples_bytes'], 'kind_summaries': summaries,
                       'memory_before': value['memory_before'], 'memory_after': value['memory_after'], **summary(merged, tail=False)})
    for owner in clocks:
        a.require(clocks[owner] <= report['lifecycle']['cpu'][owner + '_after_ns'], 'reopen lifecycle omits CPU')
    return total, output


def cell(a, row, report, protocol, reopened=None):
    """Reconstruct one successful observation from its raw clocks and replies."""
    a.require(row['schema'] == 'pr158.lua-demand-row.v1' and row['status'] == 'ok', 'partial/failed row is not an accepted sample')
    a.require(report['schema'] == 'pr158.lua-demand-bench.v1' and report['status'] == 'ok', 'driver did not finish')
    case = {key: row[key] for key in FIELDS}
    a.require(case in case_inventory() and all(report[key] == value for key, value in case.items()), 'undeclared/changed cell identity')
    family, path, mode, workload = (case[key] for key in FIELDS)
    a.require(report['protocol'] == 'RESP2' and report['clock'] == 'CLOCK_MONOTONIC'
              and report['all_replies_verified'] is True, 'driver protocol/clock/reply verification differs')
    expected_settings = {'seconds': 5, 'min_commands': 10000, 'warmup': 32, 'rate': 5000,
                         'window_commands': 10000, 'window_ns': 2 * NS, 'seed': 15807, 'start_lead_ns': 20000000}
    settings = report['settings']
    a.require(isinstance(settings, dict) and set(settings) == set(expected_settings), 'actual driver settings field inventory differs')
    for name, expected in expected_settings.items():
        if name == 'seconds':
            a.require(type(settings[name]) in (int, float) and settings[name] == expected, 'actual duration differs')
        else:
            a.require(a.integer(settings[name], 'setting ' + name) == expected, 'actual setting differs: ' + name)
    process_ids(a, report, path, row['server'])
    hist, stages, life_cpu = phases(a, report, case)
    raw = {v['name']: v for v in report['phases']}
    measured = raw['measure']['commands'] if family == 'steady' else 0
    business = sum(v['business_lua_commands'] for v in stages)
    wanted = (0 if workload in ('demand_cold_ping', 'demand_hot_get_unused') else
              1 if workload in ('demand_cold_eval', 'demand_cold_function', 'demand_hot_get_active') else
              measured + 33 if family == 'steady' else 2)
    a.require(business == wanted == a.integer(report['final_nonce'], 'final nonce'), 'Lua prefix/final nonce differs')
    terminal(a, report['terminal'], case, wanted, protocol)
    has_embedded_reopen = path == 'embedded' and mode != 'memory'
    a.require((report['reopen_terminal'] is not None) == has_embedded_reopen, 'embedded persistence scope differs')
    if has_embedded_reopen:
        terminal(a, report['reopen_terminal'], case, wanted, protocol)
        a.require(report['reopen_terminal'] == report['terminal'], 'normal embedded reopen changed acknowledged state')
    life = report['lifecycle']
    constructor = a.integer(report['constructor_start_ns'], 'constructor start')
    a.require(constructor == raw['open']['start_ns'], 'constructor marker omits its open stage')
    metrics = {'driver_lifecycle_wall_ns': life['wall_ns'], 'driver_lifecycle_unique_cpu_ns': life_cpu['total'],
               'all_phase_public_acks': sum(v['commands'] for v in stages), 'all_phase_business_lua_acks': business}
    for value in stages:
        name = value['phase']
        for field in ('wall_ns', 'driver_cpu_ns', 'server_cpu_ns', 'unique_cpu_ns', 'retained_samples_bytes'):
            metrics[name + '.' + field] = value[field]
        for observation in ('memory_before', 'memory_after'):
            metrics.update(memory_values(name + '.' + observation, value[observation]))
    for observation in ('memory_before', 'memory_after'):
        metrics.update(memory_values('driver_lifecycle.' + observation, life[observation]))
    windows, overlaps = [], []
    if family == 'cold':
        kind = 'ping' if workload.endswith('ping') else 'eval' if workload.endswith('eval') else 'function_load'
        sent, ack = event(a, report['first_request'], kind, span(a, raw['first'], 'first'))
        a.require(hist['first'][kind] == Counter({ack - sent: 1}), 'cold request/histogram arithmetic differs')
        business_ack = ack
        if workload == 'demand_cold_function':
            last_sent, business_ack = event(a, report['business_first_request'], 'fcall', span(a, raw['business_first'], 'business first'))
            a.require(ack <= last_sent and hist['business_first']['fcall'] == Counter({business_ack - last_sent: 1}),
                      'function first result omits or reorders LOAD')
            metrics['business_first_request_ns'] = business_ack - last_sent
        else:
            a.require('business_first_request' not in report, 'undeclared first business request')
        observed = report['cold_after_memory']
        observation = a.integer(observed['observed_ns'], 'deferred cold memory')
        phase_end = raw['business_first' if workload == 'demand_cold_function' else 'first']['end_ns']
        a.require(max(phase_end, business_ack) <= observation <= raw['verify']['start_ns'], 'cold observer moved inside first-use chain')
        memory(a, observed['memory'], path)
        origin = constructor if path == 'embedded' else a.integer(row['server']['before_spawn_ns'], 'TCP process construction start')
        a.require(origin <= constructor <= sent <= ack <= business_ack, 'first-use clock order differs')
        metrics.update(first_use_cost_ns=business_ack - origin, constructor_to_first_ack_ns=ack - origin,
                       first_request_ns=ack - sent, cold_memory_observation_after_business_ack_ns=observation - business_ack)
        metrics.update(memory_values('cold_after_memory', observed['memory']))
    else:
        a.require(all(key not in report for key in ('first_request', 'business_first_request', 'cold_after_memory')),
                  'noncold report contains first-use observations')
    if family == 'steady':
        sample = summary(next(iter(hist['measure'].values())))
        a.require(sample['count'] == measured and sample['p99_ns'] is not None, 'steady tail population insufficient')
        unique = cpu(a, raw['measure']['cpu'], path)
        metrics.update(throughput_ops_s=measured * NS / raw['measure']['wall_ns'],
                       measure_p99_ns=sample['p99_ns'], measure_actual_acks=measured,
                       measure_unique_cpu_ns_per_ack=unique['total'] / measured,
                       measure_driver_cpu_ns_per_ack=unique['driver'] / measured,
                       measure_target_cpu_ns_per_ack=unique['driver' if path == 'embedded' else 'server'] / measured)
    if family == 'activation':
        extra, windows, overlaps = pulse(a, report['pulse'], raw['pulse'], hist['pulse'], workload)
        metrics.update(extra)
        unique = cpu(a, raw['pulse']['cpu'], path)
        metrics['pulse_unique_cpu_ns_per_workload_ack'] = unique['total'] / extra['pulse_actual_workload_acks']
        for name in ('first_after_memory', 'hot_after_memory'):
            memory(a, report['pulse'][name], path); metrics.update(memory_values('pulse.' + name, report['pulse'][name]))
    else:
        a.require('pulse' not in report, 'nonactivation report contains a pulse')
    outer = row['cell_lifecycle']
    begin, end = span(a, outer, 'complete cell')
    a.require(begin <= life['start_ns'] <= life['end_ns'] <= end and end - begin <= 180 * NS,
              'complete cell omits driver work or exceeds its fixed timeout')
    reopen_cpu = 0
    if path == 'tcp':
        timeline = server_span(a, row['server'], family == 'cold')
        a.require(begin <= timeline[0] <= timeline[2] <= life['start_ns'] <= life['end_ns']
                  <= timeline[3] <= timeline[4] <= end, 'server lifecycle does not enclose the driver')
        metrics.update(server_spawn_to_ready_ns=timeline[2] - timeline[0], server_shutdown_ns=timeline[4] - timeline[3],
                       server_whole_wall_ns=timeline[4] - timeline[0])
        if mode != 'memory':
            opened = row['reopen']
            a.require(opened is not None and opened['verified'] is True and reopened is not None, 'TCP durability proof absent')
            reopened_cpu, reopened_stages = recovery(a, reopened, case, wanted, protocol, opened['server'])
            reopen_cpu = reopened_cpu['total']; stages.extend(reopened_stages)
            a.require(reopened['terminal'] == report['terminal'], 'normal TCP reopen changed acknowledged state')
            other = server_span(a, opened['server'], False)
            a.require(timeline[4] <= other[0] <= other[2] <= reopened['lifecycle']['start_ns']
                      <= reopened['lifecycle']['end_ns'] <= other[3] <= other[4] <= end, 'normal reopen escapes complete lifecycle')
            metrics.update(reopen_driver_lifecycle_wall_ns=reopened['lifecycle']['wall_ns'],
                           reopen_driver_lifecycle_unique_cpu_ns=reopen_cpu,
                           reopen_server_whole_wall_ns=other[4] - other[0], reopen_server_shutdown_ns=other[4] - other[3])
            metrics['all_phase_public_acks'] += sum(value['commands'] for value in reopened_stages)
            for value in reopened_stages:
                name = value['phase']
                for field in ('wall_ns', 'driver_cpu_ns', 'server_cpu_ns', 'unique_cpu_ns', 'retained_samples_bytes'):
                    metrics[name + '.' + field] = value[field]
                for observation in ('memory_before', 'memory_after'):
                    metrics.update(memory_values(name + '.' + observation, value[observation]))
            for observation in ('memory_before', 'memory_after'):
                metrics.update(memory_values('reopen_driver_lifecycle.' + observation, reopened['lifecycle'][observation]))
        else:
            a.require(row['reopen'] is None and reopened is None, 'Memory TCP cell invents durable recovery')
    else:
        a.require(row['reopen'] is None and reopened is None, 'Embedded cell has an external TCP reopen')
    children, controller = outer_cpu(a, outer, life_cpu['total'] + reopen_cpu)
    metrics.update(complete_cell_wall_ns=end - begin, complete_cell_children_cpu_ns=children,
                   complete_cell_parent_cpu_ns=controller, complete_cell_all_cpu_ns=children + controller)
    if family == 'activation':
        metrics['complete_cell_children_cpu_ns_per_workload_ack'] = children / metrics['pulse_actual_workload_acks']
    return {'metrics': metrics, 'phases': stages, 'windows': windows, 'overlaps': overlaps,
            'main_inner_cpu_ns': life_cpu['total'], 'reopen_inner_cpu_ns': reopen_cpu,
            'terminal_counter': wanted, 'cpu_ledgers_are_alternate': True}
