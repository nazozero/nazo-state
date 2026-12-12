"""Raw post-run checks; no product is invoked and no short sample is accepted."""
from collections import Counter
import json
from pathlib import Path

from artifact_import import builder_common, read, require
from verify_ordinary import close, nearest_rank, server_evidence


def verify_panel(panel, plan):
    metadata = read(panel / 'metadata.json')
    rows = [json.loads(line) for line in (panel / 'runs.jsonl').read_text().splitlines()]
    require(metadata['complete'] is True and len(rows) == plan['expected_cells']
            and [[r['block'], r['role'], r['case']['id']] for r in rows] == plan['order'],
            'Lua panel is partial or its actual order differs; no retry stitching')
    require(metadata['source_hashes'] == builder_common.hashes()
            and metadata['measurement_adapter']['schema'] == 'pr158-memory-route-default-lua-explicit-connection-runner-r1'
            and metadata['measurement_adapter']['sources'] == plan['measurement_sources']
            and metadata['measurement_adapter']['connection_limit'] == 'max(measured_clients + 1, len(service_cpus))'
            and metadata['measurement_adapter']['driver_and_timed_loop_unchanged'] is True
            and metadata['feature_compatibility']['policy'] == builder_common.COMPATIBILITY_POLICY
            and metadata['cases'] == plan['cases'], 'Lua source, closure, launcher or case contract differs')
    arguments = metadata['arguments']
    for key, value in plan['parameters'].items():
        require(arguments[key] == value, 'Lua argument differs: ' + key)
    require(arguments['server_cpus'] == plan['host']['service_cpus']
            and arguments['client_cpus'] == plan['host']['client_cpus']
            and arguments['smoke'] is False and arguments['case'] is None,
            'Lua affinity or full-panel selection differs')
    require(set(metadata['native_shards']) == set(plan['localized_binaries'])
            and len(set(metadata['native_shards'].values())) == 1,
            'actual shard counts differ')
    for role, manifest in metadata['manifests'].items():
        require(manifest == read(plan['localized_manifests'][role]), 'Lua manifest changed at runtime')
        require(metadata['feature_compatibility']['comparable_contracts'][role]
                == builder_common.comparison_contract(manifest), 'normal feature/profile contract was normalized')
    require(metadata['shared_wire_sha256'] == plan['localized_binaries']['p0']['wire-driver']['sha256'],
            'Lua wire client is not the declared parent ELF')
    phases = ['prepare_ready', 'prepared', 'first_measured', 'ready', 'measured']
    counts = dict(rows=0, client_histograms=0, client_summaries=0, tcp_launches=0, reopened_cells=0)
    for row in rows:
        case = row['case']
        require(case in plan['cases'], 'unexpected Lua case')
        tcp = case['surface'].startswith('tcp')
        clients = 4 if case['surface'] == 'tcp4' else 1
        durable = case['mode'] != 'memory'
        effective = case['mode'] + '-group' if durable and clients == 4 else case['mode']
        require(row['clients'] == clients and row['effective_mode'] == effective
                and row['smoke'] is False and row['minimum_batches_met'] is True
                and row['time_target_met'] is True and row['p99_reportable'] is True
                and row['final_state_verified'] is True and row['reopen_verified'] is durable,
                'Lua semantic, sample, time or persistence contract failed')
        require(row['reopen_kind'] == (('service SIGKILL then open' if tcp else 'driver normal exit then open') if durable else None)
                and row['function_definition_reopen_checked'] is (durable and case['method'] == 'fcall'),
                'Lua reopen boundary differs')
        evidence = Path(row['evidence_directory'])
        require(evidence == panel / 'cells' / f'{row["block"]:04d}-{row["role"]}-{case["id"]}'
                and read(evidence / 'result.json') == row, 'Lua result file identity differs')
        samples = row['samples']
        require(len(samples) == clients and read(evidence / 'samples.json') == samples
                and read(evidence / 'resources.json') == row['resources'], 'Lua phase/sample records differ')
        protocol = [json.loads(line) for line in (evidence / 'protocol.jsonl').read_text().splitlines()]
        expected = [dict(client=i, value={'phase': phase}) for phase in phases for i in range(clients)]
        expected += [dict(client=i, value=sample) for i, sample in enumerate(samples)]
        require(protocol == expected, 'Lua phase order or final protocol differs')
        exits = read(evidence / 'driver-exits.json')
        require([item['client'] for item in exits] == list(range(clients))
                and all(item['waited'] and item['exit_code_before_cleanup'] == 0
                        and item['exit_code_after_wait'] == 0 and not item['kill_requested'] for item in exits),
                'Lua driver exit/wait evidence differs')
        request = read(evidence / 'request.json')
        limits = plan['case_budgets'][case['id']]['limits']
        require(row['limits'] == request['limits'] == limits and request['case'] == case
                and request['role'] == row['role'] and request['block'] == row['block'],
                'Lua request/budget record differs from the predeclared original-formula cap')
        commands = read(evidence / 'commands.json')
        binary = (plan['localized_binaries']['p0']['wire-driver']['path'] if tcp
                  else plan['localized_binaries'][row['role']]['commands-driver']['path'])
        require(len(commands) == clients and all(len(command) == 6 and command[0] == binary
                and command[1] == ('tcp' if tcp else case['mode'])
                and command[3:] == [case['method'], case['workload'], '500'] for command in commands),
                'Lua command or measured duration differs')
        histogram = Counter()
        per_unit = {'read': 1, 'write_read': 2, 'set_value': 1, 'compute': 0}[case['workload']]
        for index, sample in enumerate(samples):
            local = Counter()
            for line in (evidence / 'hist' / str(index)).read_text().splitlines():
                ns, count = map(int, line.split())
                require(ns >= 0 and count > 0, 'invalid Lua histogram bin')
                local[ns] += count
            require(sum(local.values()) == sample['batches'] >= 1000
                    and sample['batches'] <= limits['batch_cap_per_client']
                    and sample['units'] == sample['batches'] * case['pipeline']
                    and sample['version'] == builder_common.VERSION and sample['debug_assertions'] is False
                    and sample['minimum_batches_met'] is True and sample['time_target_met'] is True
                    and sample['final_state_verified'] is True and sample['seconds'] >= 0.5,
                    'Lua sample, batch count, final state, release or time threshold failed')
            require(close(sample['p50_us'], nearest_rank(local, 50))
                    and close(sample['p99_us'], nearest_rank(local, 99))
                    and close(sample['units_per_second'], sample['units'] / sample['seconds'])
                    and sample['outer_commands'] == sample['units'] * (per_unit if case['method'] == 'kv' else 1)
                    and sample['bridge_calls'] == (0 if case['method'] == 'kv' else sample['units'] * per_unit)
                    and sample['preparation_commands'] == int(index == 0 and case['method'] in ('evalsha', 'fcall')),
                    'Lua request/reply denominator, preparation ownership or raw percentile differs')
            require(0 <= sample['request_bytes'] <= plan['parameters']['max_request_mib'] * 1024 * 1024,
                    'actual Lua request limit exceeded')
            knobs = request['knobs'][index]
            for key, value in dict(OWNER=f'c{index}:', KEYS=str(case['keys']), VALUE_BYTES=str(case['value_bytes']),
                                   KEY_BYTES=str(case['key_bytes']), PIPELINE=str(case['pipeline']),
                                   LEADER='1' if index == 0 else '0',
                                   BATCH_LIMIT=str(limits['batch_cap_per_client']),
                                   REQUEST_BYTE_LIMIT=str(plan['parameters']['max_request_mib'] * 1024 * 1024),
                                   MIN_BATCHES='1000', MAX_MS='60000',
                                   COMMAND_API='request' if case['surface'] == 'request' else 'command').items():
                require(knobs[key] == value, 'Lua environment knob differs: ' + key)
            require((evidence / f'driver-{index}.log').is_file(), 'Lua driver stderr missing')
            if durable:
                require(read(evidence / f'reopen-{index}.json') == {'reopen_verified': True}
                        and (evidence / f'reopen-{index}.log').is_file(), 'Lua acknowledged data/function reopen failed')
            histogram.update(local)
            counts['client_histograms'] += 1
            counts['client_summaries'] += 1
        require(row['batches'] == sum(s['batches'] for s in samples) == sum(histogram.values())
                and row['units'] == sum(s['units'] for s in samples)
                and row['outer_commands'] == sum(s['outer_commands'] for s in samples)
                and row['bridge_calls'] == sum(s['bridge_calls'] for s in samples)
                and row['request_bytes'] == sum(s['request_bytes'] for s in samples)
                and row['reply_bytes'] == sum(s['reply_bytes'] for s in samples)
                and close(row['units_per_second'], row['units'] / row['seconds'])
                and close(row['p50_us'], nearest_rank(histogram, 50))
                and close(row['p99_us'], nearest_rank(histogram, 99)), 'Lua aggregate/pooled histogram differs')
        require(row['seconds'] == (samples[0]['seconds'] if clients == 1 else row['phase_wall_ns']['warm'] / 1e9),
                'Lua elapsed-time denominator changed')
        resources = row['resources']
        require(set(resources) == set(phases)
                and [resources[p]['observed_monotonic_ns'] for p in phases]
                    == sorted(resources[p]['observed_monotonic_ns'] for p in phases)
                and all(resources[p]['cpu_ns'] >= 0 and resources[p]['rss_kib'] >= 0
                        and resources[p]['pss_kib'] >= 0 and resources[p]['thread_count'] == len(resources[p]['thread_names']) >= 1 for p in phases),
                'Lua actual resource phases are incomplete or invalid')
        cpu = resources['measured']['cpu_ns'] - resources['ready']['cpu_ns']
        preparation = resources['prepared']['cpu_ns'] - resources['prepare_ready']['cpu_ns']
        first = resources['first_measured']['cpu_ns'] - resources['prepared']['cpu_ns']
        require(min(cpu, preparation, first) >= 0 and close(row['cpu_ns_per_unit'], cpu / row['units'])
                and row['preparation_cpu_ns'] == preparation and row['first_cpu_ns'] == first
                and row['cold_lifecycle_cpu_ns'] == preparation + first,
                'Lua phase CPU arithmetic differs from retained process samples')
        if durable:
            require(type(row['wal_file_bytes']) is int and 0 <= row['wal_file_bytes'] <= limits['wal_budget_bytes'],
                    'Lua actual WAL observation exceeds the shared cap')
            counts['reopened_cells'] += 1
        if tcp:
            simple = dict(role=row['role'], clients=clients, mode=case['mode'])
            server_evidence(evidence / 'server-initial.json', simple, plan)
            counts['tcp_launches'] += 1
            if durable:
                server_evidence(evidence / 'server-reopen.json', simple, plan)
                counts['tcp_launches'] += 1
        counts['rows'] += 1
    return dict(complete=True, counts=counts, exact_order=True, all_raw_histograms_verified=True,
                reply_and_terminal_state_verified=True, min_1000_per_client=True, target_500ms_per_client=True,
                cold_first_and_warm_phases_preserved=True, WAL_and_request_caps_preserved=True,
                reopen_scope='Original check_output waits for exit0 and records its exact JSON/stderr; TCP service SIGKILL versus embedded normal exit remains distinct. No physical power-loss claim.',
                cpu_scope='TCP service process; Commands/request embedded driver process. Cold single observations are not P99.',
                performance_accepted=False)
