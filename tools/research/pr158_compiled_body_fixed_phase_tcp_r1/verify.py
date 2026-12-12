"""Offline checks and descriptive paired costs for fixed-call TCP diagnostics."""
import hashlib
import json
from pathlib import Path
from statistics import median

HERE = Path(__file__).resolve().parent


def require(value, message):
    if not value:
        raise ValueError(message)


def strict_json(text):
    def object_pairs(pairs):
        value = {}
        for key, item in pairs:
            require(key not in value, 'duplicate JSON key: ' + key)
            value[key] = item
        return value

    def bad_constant(value):
        raise ValueError('non-finite JSON number: ' + value)

    return json.loads(text, object_pairs_hook=object_pairs, parse_constant=bad_constant)


def read(path):
    return strict_json(Path(path).read_text())


def rows(path):
    return [strict_json(line) for line in Path(path).read_text().splitlines()]


def digest(value):
    return hashlib.sha256(value.encode()).hexdigest()


def configuration():
    plan = read(HERE / 'plan.json')
    reference = read(HERE / 'reference-vectors.json')['plans']
    refs = {(row['scenario'], row['method']): row for row in reference}
    require(plan['mode'] == 'memory' and plan['clients'] == 1
            and plan['blocks'] == 3 and plan['expected_cells'] == 108,
            'fixed TCP Memory cell contract changed')
    require(plan['roles'] == {'p0': 'parent', 'c0': 'body', 'p1': 'parent'}
            and plan['role_order'] == ['p0', 'c0', 'p1'], 'roles differ')
    require(len(plan['cases']) == 12 and len(refs) == 12, 'case/reference roster differs')
    for case in plan['cases']:
        ref = refs[(case['scenario'], case['method'])]
        for a, b in (('expected_steps', 'planned_steps'),
                     ('expected_commands', 'planned_commands'),
                     ('expected_request_bytes', 'planned_request_bytes'),
                     ('expected_reply_bytes', 'planned_reply_bytes')):
            require(case[a] == ref[b], 'case and reference arithmetic differ')
        require(len(ref['steps']) == ref['planned_steps'], 'reference step count differs')
        require(len({step['name'] for step in ref['steps']}) == len(ref['steps']),
                'step names are not unique')
        for field, total in (('commands', 'planned_commands'), ('request_bytes', 'planned_request_bytes'),
                             ('reply_bytes', 'planned_reply_bytes')):
            require(sum(step[field] for step in ref['steps']) == ref[total],
                    'reference total differs')
    seed = plan['order']['seed']
    expected = []
    for block in range(3):
        cases = sorted(plan['cases'], key=lambda case: digest(seed + ':case:' + str(block) + ':' + case['id']))
        for case in cases:
            initial = sorted(plan['role_order'], key=lambda role: digest(seed + ':role:' + case['id'] + ':' + role))
            rotated = initial[block:] + initial[:block]
            for role in rotated:
                expected.append(dict(sequence=len(expected), block=block, role=role, case_id=case['id']))
    require(expected == read(HERE / 'expected-orders.json') and len(expected) == 108,
            'predeclared portable complete order differs')
    require(sum(case['kind'] == 'ordinal' for case in plan['cases']) * 9 == 72
            and sum(case['kind'] == 'lifecycle' for case in plan['cases']) * 9 == 36,
            'ordinal/lifecycle counts differ')
    return plan, refs, expected


def phase_names(ref):
    return ['harness_ready', 'transport_connected'] + [step['name'] for step in ref['steps']] + [
        'transport_dropped', 'complete']


def check_checkpoint(value, ref, position, previous):
    phases = phase_names(ref)
    phase = phases[position]
    keys = {'version', 'phase', 'scenario', 'method', 'debug_assertions', 'fixed_calls_only',
            'p99_reportable', 'boundary_wall_ns', 'planned_steps', 'planned_commands',
            'planned_request_bytes', 'batch_request_payload_bytes_stored', 'records', 'complete'}
    require(set(value) == keys, 'driver checkpoint keys differ')
    require(value['version'] == 'pr158-compiled-body-fixed-phases-draft-r1'
            and value['phase'] == phase and value['scenario'] == ref['scenario']
            and value['method'] == ref['method'] and value['debug_assertions'] is False
            and value['fixed_calls_only'] is True and value['p99_reportable'] is False,
            'driver phase/source/configuration differs')
    require(value['complete'] is (phase == 'complete'), 'terminal status differs')
    for key in ('planned_steps', 'planned_commands', 'planned_request_bytes'):
        require(type(value[key]) is int and value[key] == ref[key], 'declared total differs')
    boundary = value['boundary_wall_ns']
    if phase in ('transport_connected', 'transport_dropped'):
        require(type(boundary) is int and boundary >= 0, 'invalid transport wall interval')
    else:
        require(boundary is None, 'unexpected boundary wall interval')
    require(type(value['batch_request_payload_bytes_stored']) is int
            and value['batch_request_payload_bytes_stored'] > 0, 'invalid prepared payload count')
    count = min(max(position - 1, 0), len(ref['steps']))
    require(len(value['records']) == count, 'cumulative step record count differs')
    if previous is not None:
        require(value['records'][:len(previous['records'])] == previous['records']
                and value['batch_request_payload_bytes_stored'] == previous['batch_request_payload_bytes_stored'],
                'earlier records or prepared payload changed')
    for index, row in enumerate(value['records']):
        step = ref['steps'][index]
        require(set(row) == {'step', 'name', 'wall_ns', 'complete', 'planned_commands',
                            'planned_request_bytes', 'planned_reply_bytes', 'completed_commands', 'error'},
                'step record keys differ')
        require(row['step'] == index and row['name'] == step['name']
                and row['complete'] is True and row['error'] is None
                and type(row['wall_ns']) is int and row['wall_ns'] >= 0,
                'step failure, order or wall interval differs')
        for a, b in (('planned_commands', 'commands'), ('completed_commands', 'commands'),
                     ('planned_request_bytes', 'request_bytes'), ('planned_reply_bytes', 'reply_bytes')):
            require(type(row[a]) is int and row[a] == step[b], 'completed command/byte count differs')


def proc_start_ticks(raw):
    # comm may contain spaces or parentheses. Fields after the last ')' start at state (3).
    return int(raw[raw.rfind(')') + 2:].split()[19])


def raw_kib(raw, name):
    matches = [line.split() for line in raw.splitlines() if line.startswith(name + ':')]
    require(len(matches) == 1 and matches[0][-1] == 'kB', 'missing/ambiguous raw process field ' + name)
    return int(matches[0][1])


def check_snapshot(snapshot, cpus):
    require(snapshot['started_ns'] <= snapshot['cpu_observed_ns'] <= snapshot['ended_ns'],
            'CPU sample outside raw capture bounds')
    require(type(snapshot['cpu_ns']) is int and snapshot['cpu_ns'] >= 0
            and snapshot['clock_id'] == ((~snapshot['pid'] << 3) | 2)
            and snapshot['clock_resolution_seconds'] > 0, 'invalid process CPU clock')
    require(snapshot['start_ticks'] == proc_start_ticks(snapshot['stat_raw']),
            'process start identity differs')
    for key, raw, name in (('rss_kib', 'status_raw', 'VmRSS'),
                           ('hwm_kib', 'status_raw', 'VmHWM'), ('pss_kib', 'smaps_raw', 'Pss')):
        require(snapshot[key] == raw_kib(snapshot[raw], name), 'raw process memory differs')
    status_threads = [line for line in snapshot['status_raw'].splitlines() if line.startswith('Threads:')]
    require(len(status_threads) == 1 and snapshot['threads'] == int(status_threads[0].split()[1]),
            'raw Threads field differs')
    require(set(snapshot['leader_affinity']) and set(snapshot['leader_affinity']) <= set(cpus),
            'leader affinity outside declared mask')
    for item in snapshot['tasks']:
        if item['disappeared']:
            require(item.get('error'), 'unexplained disappearing task')
        else:
            require(set(item['affinity']) and set(item['affinity']) <= set(cpus),
                    'surviving task affinity outside declared mask')
            require(item['start_ticks'] == proc_start_ticks(item['stat_raw']), 'task start identity differs')
    require(snapshot['pid'] in snapshot['task_ids_before']
            and snapshot['pid'] in snapshot['task_ids_after'], 'process leader missing from task roster')
    require(snapshot['task_roster_stable'] ==
            (snapshot['task_ids_before'] == snapshot['task_ids_after']), 'task stability label differs')


def verify_panel(panel):
    panel = Path(panel)
    spec, refs, expected = configuration()
    plan = read(panel / 'plan.json')
    require(plan['order'] == expected and plan['specification'] == spec, 'runtime plan differs')
    run = read(panel / 'run.json')
    require(run['complete'] is True and run['failure'] is None and run['cells_completed'] == 108,
            'runner completion receipt differs')
    require(set(plan['roles']) == {'p0', 'c0', 'p1'}
            and all(plan['roles'][role]['product'] == spec['roles'][role] for role in spec['roles'])
            and plan['roles']['p0']['stat']['server'] == plan['roles']['p1']['stat']['server']
            and all(plan['roles'][role]['stat']['driver'] == plan['roles']['p0']['stat']['driver']
                    for role in spec['roles']), 'runtime role/AA identities differ')
    actual = rows(panel / 'runs.jsonl')
    require(len(actual) == 108 and [row['cell'] for row in actual] == expected,
            'complete raw cell count/order differs')
    all_metrics = {}
    for row in actual:
        require(row['complete'] is True and row['failure'] is None, 'cell incomplete')
        cell = row['cell']
        directory = panel / row['directory']
        case = next(case for case in spec['cases'] if case['id'] == cell['case_id'])
        ref = refs[(case['scenario'], case['method'])]
        protocol = rows(directory / 'protocol.jsonl')
        raw_lines = (directory / 'client.stdout.jsonl').read_bytes().splitlines(keepends=True)
        values = [strict_json(line.decode('utf-8')) for line in raw_lines]
        require(len(values) == len(phase_names(ref)), 'missing/extra raw checkpoint')
        received = [event for event in protocol if event['event'] == 'received']
        ack_begin = [event for event in protocol if event['event'] == 'ack_begin']
        ack_end = [event for event in protocol if event['event'] == 'ack_end']
        require(len(protocol) == len(values) * 3 - 2, 'unexpected protocol event count')
        require(len(received) == len(values) and len(ack_begin) == len(values) - 1
                and len(ack_end) == len(ack_begin), 'ACK/checkpoint count differs')
        previous = None
        for index, (value, line) in enumerate(zip(values, raw_lines)):
            check_checkpoint(value, ref, index, previous)
            require(received[index]['index'] == index and received[index]['expected_phase'] == value['phase']
                    and received[index]['bytes'] == len(line)
                    and received[index]['sha256'] == hashlib.sha256(line).hexdigest(),
                    'raw stdout differs from received evidence')
            previous = value
        snapshots = rows(directory / 'resources.jsonl')
        require(len(snapshots) == len(values) - 1, 'resource checkpoint count differs')
        metrics = {}
        prior = None
        for index, captured in enumerate(snapshots):
            phase = values[index]['phase']
            require(captured['index'] == index and captured['phase'] == phase, 'resource phase order differs')
            require(ack_begin[index]['index'] == index and ack_end[index]['index'] == index
                    and ack_begin[index]['bytes'] == ack_end[index]['bytes'] == 3,
                    'ACK identity differs')
            for owner, cpus in (('server', plan['service_cpus']), ('client', [plan['client_cpu']])):
                snap = captured[owner]
                check_snapshot(snap, cpus)
                require(received[index]['observed_ns'] <= snap['started_ns']
                        and snap['ended_ns'] <= ack_begin[index]['observed_ns']
                        <= ack_end[index]['observed_ns'], 'sample/ACK ordering differs')
                for field in ('rss_kib', 'pss_kib', 'hwm_kib', 'threads'):
                    metrics[phase + '/' + owner + '/' + field] = snap[field]
                if prior is not None:
                    old = prior[owner]
                    require((snap['pid'], snap['start_ticks']) == (old['pid'], old['start_ticks'])
                            and snap['cpu_ns'] >= old['cpu_ns'], 'process identity/CPU went backwards')
                    metrics[phase + '/' + owner + '/checkpoint_cpu_ns'] = snap['cpu_ns'] - old['cpu_ns']
                    metrics[phase + '/' + owner + '/checkpoint_elapsed_ns'] = snap['cpu_observed_ns'] - old['cpu_observed_ns']
                    for field in ('rss_kib', 'pss_kib', 'threads'):
                        metrics[phase + '/' + owner + '/delta_' + field] = snap[field] - old[field]
            prior = captured
        for record in values[-1]['records']:
            metrics[record['name'] + '/driver/call_wall_ns'] = record['wall_ns']
        for value in values:
            if value['boundary_wall_ns'] is not None:
                metrics[value['phase'] + '/driver/boundary_wall_ns'] = value['boundary_wall_ns']
        require(row['server_ready']['pid'] == snapshots[0]['server']['pid']
                and row['server_after_client_exit']['pid'] == snapshots[-1]['server']['pid']
                and row['client_pid'] == snapshots[0]['client']['pid'], 'cell PID linkage differs')
        for owner, cpus in (('server_ready', plan['service_cpus']),
                             ('server_after_client_exit', plan['service_cpus'])):
            check_snapshot(row[owner], cpus)
        role = plan['roles'][cell['role']]
        require(row['before_stat'] == row['after_stat'] == role['stat'], 'raw role stats changed')
        launch = read(directory / 'server-launch.json')
        require(row['client_command'] == [role['driver'], 'tcp', str(launch['port']),
                                          case['scenario'], case['method']]
                and launch['command'] == [role['server'], '127.0.0.1:0',
                                          str(max(2, len(plan['service_cpus'])))],
                'actual client/server argv differs')
        require(launch['complete'] is True and launch['startup_ready'] is True
                and launch['body_returned'] is True and launch['failure'] is None
                and launch['measured_clients'] == 1 and launch['requested_mode'] == 'memory'
                and launch['connection_limit'] == max(2, len(plan['service_cpus']))
                and launch['exit_code_before_server_cleanup'] is None
                and launch['cleanup']['kill_requested'] is True
                and launch['cleanup']['waited'] is True and launch['exit_code_after_wait'] == -9,
                'service exit/connection/ownership contract differs')
        require(row['client_exit']['waited'] is True and row['client_exit']['exit_code'] == 0
                and row['client_exit']['killed'] is False and row['client_stdout_eof'] is True,
                'client exit/stdout completion differs')
        require(row['server_ready']['start_ticks'] == snapshots[0]['server']['start_ticks']
                == row['server_after_client_exit']['start_ticks']
                and row['server_ready']['cpu_ns'] <= snapshots[0]['server']['cpu_ns']
                and snapshots[-1]['server']['cpu_ns'] <= row['server_after_client_exit']['cpu_ns'],
                'service startup/final CPU or PID identity differs')
        usage = row['children_usage']
        for owner, left, right in (('client', 'before_client', 'after_client'),
                                    ('server', 'after_client', 'after_server')):
            for name in ('utime', 'stime'):
                delta = usage[right][name] - usage[left][name]
                require(delta >= 0, 'waited-child CPU decreased')
                metrics['lifetime/' + owner + '/' + name + '_ns'] = delta * 1_000_000_000
        metrics['startup/server/cpu_ns'] = row['server_ready']['cpu_ns']
        metrics['startup/client/cpu_ns'] = snapshots[0]['client']['cpu_ns']
        all_metrics[(cell['case_id'], cell['block'], cell['role'])] = metrics
    summaries = []
    for case in sorted(case['id'] for case in spec['cases']):
        for candidate, baseline in (('c0', 'p0'), ('c0', 'p1'), ('p1', 'p0')):
            blocks = []
            for block in range(3):
                left = all_metrics[(case, block, baseline)]
                right = all_metrics[(case, block, candidate)]
                require(set(left) == set(right), 'paired metric roster differs')
                blocks.append(dict(block=block, baseline=left, candidate=right))
            comparison = {}
            for metric in blocks[0]['baseline']:
                pairs = [dict(block=block['block'], baseline=block['baseline'][metric],
                              candidate=block['candidate'][metric],
                              difference=block['candidate'][metric] - block['baseline'][metric],
                              ratio=(block['candidate'][metric] / block['baseline'][metric]
                                     if block['baseline'][metric] > 0 and block['candidate'][metric] >= 0 else None))
                         for block in blocks]
                ratios = [pair['ratio'] for pair in pairs]
                comparison[metric] = dict(blocks=pairs,
                    median_difference=median(pair['difference'] for pair in pairs),
                    median_ratio=median(ratios) if all(ratio is not None for ratio in ratios) else None,
                    higher_blocks=sum(pair['difference'] > 0 for pair in pairs),
                    lower_blocks=sum(pair['difference'] < 0 for pair in pairs))
            summaries.append(dict(case=case, candidate=candidate, baseline=baseline,
                exact_ELF_AA=(candidate, baseline) == ('p1', 'p0'), metrics=comparison))
    return dict(schema='pr158-compiled-body-fixed-phase-offline-review-r1', complete=True,
        cells=108, ordinal_cells=72, lifecycle_cells=36, comparisons=summaries,
        performance_accepted=False, p99_reportable=False, cache_branch_observed=False,
        CPU_scope='Per-process CPU clock at every blocked checkpoint, including all threads; waited-child user/system CPU separately covers the full serial lifetime. Between-checkpoint costs include ACK/protocol/scheduling and product epilogue, not just compilation.',
        memory_scope='Live process samples and signed changes, not allocator counts or destructor balances; service shutdown is planned SIGKILL.',
        scope='Author verifier over all raw evidence; independent review still required. All three pairs and every signed adverse value retained; three blocks are descriptive. No pooling with1377 or historical hosts.')
