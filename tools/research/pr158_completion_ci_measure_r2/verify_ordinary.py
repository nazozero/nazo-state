"""Post-run raw evidence checks for the unchanged unified ordinary runner."""
from collections import Counter
import math
from pathlib import Path
import signal

from artifact_import import identity, read, require, sha


def nearest_rank(histogram, percent):
    rank = (sum(histogram.values()) * percent + 99) // 100
    for ns, count in sorted(histogram.items()):
        rank -= count
        if rank <= 0:
            return ns / 1000
    raise ValueError('empty histogram')


def close(a, b):
    return math.isfinite(a) and math.isfinite(b) and math.isclose(a, b, rel_tol=1e-12, abs_tol=1e-9)


def server_evidence(path, row, plan):
    launch = read(path)
    cpus = plan['host']['service_cpus']
    limit = max(row['clients'] + 1, len(cpus))
    effective = row['mode'] if row['mode'] == 'memory' or row['clients'] == 1 else row['mode'] + '-group'
    require(launch['schema'] == 'pr158-explicit-connection-launch-r2'
            and launch['complete'] and launch['startup_ready'] and launch['body_returned']
            and launch['failure'] is None and launch['cleanup']['waited']
            and launch['cleanup']['kill_requested']
            and launch['startup_exit_code'] is None
            and launch['exit_code_before_server_cleanup'] is None
            and launch['exit_code_after_wait'] == -signal.SIGKILL
            and launch['stdout_eof_after_wait']
            and launch['service_affinity'] == launch['observed_leader_affinity'] == cpus
            and launch['connection_limit'] == limit
            and launch['measured_clients'] == row['clients']
            and launch['readiness_probe_headroom'] == 1
            and launch['requested_mode'] == row['mode'] and launch['effective_mode'] == effective,
            'TCP connection budget, affinity, effective mode or server exit evidence differs')
    argv = launch['command']
    require(argv[0] == plan['localized_binaries'][row['role']]['server']['path']
            and argv[1:3] == ['127.0.0.1:0', str(limit)]
            and ((row['mode'] == 'memory' and len(argv) == 3)
                 or (row['mode'] != 'memory' and len(argv) == 5 and argv[-1] == effective)),
            'actual server invocation differs')
    require(Path(launch['stdout_path']).is_file() and Path(launch['stderr_path']).is_file(),
            'TCP stdout/stderr preservation missing')


def verify_panel(panel, plan):
    import json
    metadata = read(panel / 'metadata.json')
    rows = [json.loads(line) for line in (panel / 'runs.jsonl').read_text().splitlines()]
    require(len(rows) == plan['expected_cells'], 'panel is partial; do not stitch retries')
    require([[r['block'], r['role'], r['surface'], r['mode'], r['workload']] for r in rows]
            == plan['order'], 'actual randomized order differs')
    require(metadata['measurement_adapter'] == 'pr158-unified-measure-r1'
            and metadata['harness_sha256'] == {key: value for key, value in plan['measurement_sources'].items()
                                               if key != 'driver.rs'}
            and metadata['cases'] == plan['cases'], 'runner identity or original case exclusions differ')
    arguments = metadata['arguments']
    for key, value in plan['parameters'].items():
        require(arguments[key] == value, 'actual runner parameter differs: ' + key)
    require(arguments['surfaces'] == plan['surfaces'] and arguments['modes'] == plan['modes']
            and arguments['workloads'] == plan['workloads']
            and arguments['server_cpus'] == plan['host']['service_cpus']
            and arguments['client_cpus'] == plan['host']['client_cpus']
            and arguments['resident_keys'] is None and arguments['shared_reads'] is False,
            'surface/mode/affinity or residency contract changed')
    require(set(metadata['native_shards']) == set(plan['localized_binaries'])
            and len(set(metadata['native_shards'].values())) == 1,
            'shard-count equivalence was not observed')
    for role, manifest in metadata['manifests'].items():
        require(manifest == read(plan['localized_manifests'][role]), 'runtime manifest differs from frozen path view')
    has_tcp = any(surface.startswith('tcp') for surface in plan['surfaces'])
    require(metadata['shared_wire_sha256'] == (plan['localized_binaries']['p0']['wire-driver']['sha256'] if has_tcp else None),
            'shared wire client is not the declared reference ELF')
    counts = dict(rows=0, client_histograms=0, client_summaries=0, tcp_launches=0, reopened_cells=0)
    for row in rows:
        scalar = row['workload'] not in ('push', 'queue8', 'queue8192')
        expected_clients = 4 if row['surface'] == 'tcp4' else 1
        tcp = row['surface'].startswith('tcp')
        durable = row['mode'] != 'memory'
        expected_mode = row['mode'] + '-group' if durable and expected_clients == 4 else row['mode']
        require(row['clients'] == expected_clients and row['effective_mode'] == expected_mode
                and row['value_bytes'] == 32 and row['keys_per_client'] == row['resident_keys_per_client'] == 64
                and row['key_bytes'] == 8 and row['pipeline'] == (16 if scalar else 33 if row['workload'] == 'push' else 64)
                and row['measurement_adapter'] == 'pr158-unified-measure-r1'
                and row['final_state_verified'] is True and row['minimum_batches_met'] is True
                and row['time_target_met'] is True and row['reopen_verified'] is durable,
                'cell semantic/sample/time/shape/mode contract failed')
        expected_reopen = ('service SIGKILL then open' if tcp else 'driver normal exit then open') if durable else None
        require(row['reopen_kind'] == expected_reopen, 'durability reopen boundary changed')
        bound = plan['case_budgets']['/'.join((row['surface'], row['mode'], row['workload']))]
        require(row['batch_cap_per_client'] == bound['batch_cap_per_client']
                and row['wal_bound_per_batch_per_client'] == bound['wal_bound_per_batch_per_client']
                and row['wal_setup_bound_per_client'] == bound['wal_setup_bound_per_client'],
                'ordinary WAL cap differs from prospectively frozen original-formula budget')
        evidence = Path(row['process_evidence_directory'])
        expected_evidence = panel / 'cells' / ('%03d-%s-%s-%s-%s' %
                                             (row['block'], row['role'], row['surface'], row['mode'], row['workload']))
        require(evidence == expected_evidence and evidence.is_dir(), 'cell evidence path differs')
        exits = read(evidence / 'driver-exits.json')
        require(len(exits) == expected_clients
                and [item['client'] for item in exits] == list(range(expected_clients))
                and all(item['waited'] and item['exit_code_before_cleanup'] == 0
                        and item['exit_code_after_wait'] == 0 and not item['kill_requested'] for item in exits),
                'successful cell driver exit evidence differs')
        protocol = read(evidence / 'driver-protocol.json')
        samples = row['samples']
        require(protocol['result'] == samples and protocol['ready'] ==
                [dict(client=i, value={'phase': 'ready'}) for i in range(expected_clients)]
                and len(samples) == expected_clients, 'retained driver protocol differs')
        commands = read(evidence / 'commands.json')
        expected_binary = (plan['localized_binaries']['p0']['wire-driver']['path'] if tcp else
                           plan['localized_binaries'][row['role']]['native-driver' if row['surface'] == 'native' else 'commands-driver']['path'])
        require(len(commands) == expected_clients and all(len(cmd) == 5 and cmd[0] == expected_binary
                and cmd[1] == ('tcp' if tcp else row['mode'])
                and cmd[-2:] == [row['workload'], '500'] for cmd in commands), 'driver command differs')
        histogram = Counter()
        records = row['histograms']
        require(len(records) == expected_clients, 'raw histogram count differs')
        ops = 16 if scalar else 32 if row['workload'] == 'push' else 64
        for index, (sample, record) in enumerate(zip(samples, records)):
            path = panel / 'histograms' / expected_evidence.name / str(index)
            require(record == identity(path), 'raw histogram path/length/hash changed')
            hist = Counter()
            for line in path.read_text().splitlines():
                ns, count = map(int, line.split())
                require(ns >= 0 and count > 0, 'invalid retained histogram')
                hist[ns] += count
            require(sum(hist.values()) == sample['batches'] >= 1000
                    and sample['commands'] == sample['batches'] * ops
                    and sample['minimum_batches_met'] is True and sample['final_state_verified'] is True
                    and sample['debug_assertions'] is False and sample['seconds'] >= 0.5,
                    'driver count/final/minimum/time/optimized-build result differs')
            require(close(sample['commands_per_second'], sample['commands'] / sample['seconds'])
                    and close(sample['p50_us'], nearest_rank(hist, 50))
                    and close(sample['p99_us'], nearest_rank(hist, 99)), 'per-client histogram or throughput differs')
            require((evidence / ('driver-%d.log' % index)).is_file(), 'driver stderr missing')
            histogram.update(hist)
            if durable:
                reopened = read(evidence / ('reopen-%d.json' % index))
                require(reopened['exit_code'] == 0 and reopened['successful_check_output_waited'] is True
                        and read(evidence / ('reopen-%d.stdout.log' % index)) == {'reopen_verified': True},
                        'durable reopen result was not retained or did not pass')
            counts['client_histograms'] += 1
            counts['client_summaries'] += 1
        require(row['commands'] == sum(sample['commands'] for sample in samples)
                and row['batches'] == sum(sample['batches'] for sample in samples) == sum(histogram.values())
                and row['seconds'] > 0 and close(row['commands_per_second'], row['commands'] / row['seconds'])
                and close(row['p50_us'], nearest_rank(histogram, 50))
                and close(row['p99_us'], nearest_rank(histogram, 99)), 'aggregate counts/throughput/pooled histogram differ')
        if expected_clients == 1:
            require(row['seconds'] == samples[0]['seconds'], 'single-client elapsed denominator changed')
        before, after = row['process_before'], row['process_after']
        require(set(before) == set(after) == {'cpu_ns', 'rss_kib', 'pss_kib', 'peak_rss_kib'}
                and after['cpu_ns'] >= before['cpu_ns']
                and close(row['cpu_ns'], (after['cpu_ns'] - before['cpu_ns']) / row['commands'])
                and all(row[key] == after[key] >= 0 for key in ('rss_kib', 'pss_kib', 'peak_rss_kib')),
                'raw process samples disagree with CPU/RSS/PSS metrics')
        if tcp:
            server_evidence(evidence / 'server-initial.json', row, plan)
            counts['tcp_launches'] += 1
            if durable:
                server_evidence(evidence / 'server-reopen.json', row, plan)
                counts['tcp_launches'] += 1
        if durable:
            require(type(row['wal_file_bytes']) is int and 0 <= row['wal_file_bytes'] <= plan['parameters']['max_wal_mib'] * 1024 * 1024,
                    'durable cell lacks its ordinary WAL size observation')
            counts['reopened_cells'] += 1
        counts['rows'] += 1
    return dict(complete=True, counts=counts, exact_order=True, all_raw_histograms_verified=True,
                all_driver_reply_and_final_state_checks=True, minimum_1000_per_client=True,
                time_target_500ms_each_client=True, cpu_rss_pss_recomputed_from_numeric_proc=True,
                durable_reopen_kind_preserved=True, feature_markers_removed=False,
                tcp4_elapsed_scope='Original recorded coordinator wall interval; no independent raw monotonic endpoints were added.',
                p99_scope='Pooled nearest-rank whole-batch latency; push denominator remains 32 LPUSH with the reset DEL still timed.',
                performance_accepted=False)
