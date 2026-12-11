#!/usr/bin/env python3
"""Independently recompute the frozen EVALSHA measurements from the original ZIP.

No product execution, imported runner analysis, trace deletion or AA correction.
The separate source audit owns compilation, exact oracles and recovery evidence.
"""
import argparse
from collections import defaultdict
from datetime import datetime, timezone
import hashlib
import json
import math
from pathlib import Path
import random
import statistics
import zipfile


PREFIX = "lua-evalsha-performance-evidence/"
EXPECTED_ZIP = "35a4e1fdabf7a48f169003921672e3f3f0c03bbd49747e4d208b8ed0775fd413"
CHECKS = 0


def require(value, message):
    global CHECKS
    CHECKS += 1
    if not value:
        raise AssertionError(message)


def close(actual, expected, message):
    require(type(actual) in (float, int) and math.isfinite(actual)
            and math.isclose(actual, expected, rel_tol=1e-9, abs_tol=1e-6), message)


def quantile(histogram, count, percent):
    rank = math.ceil(count * percent / 100)
    accumulated = 0
    for ns, frequency in histogram:
        accumulated += frequency
        if accumulated >= rank:
            return ns / 1000
    raise AssertionError("histogram rank absent")


def planned(protocol):
    cases = [(path, mode, workload) for path in protocol['paths']
             for mode in protocol['modes'] for workload in protocol['workloads']]
    rng = random.Random(protocol['seed'])
    plan = []
    for block in range(protocol['blocks_per_panel']):
        shuffled = cases.copy()
        rng.shuffle(shuffled)
        for case in shuffled:
            order = ['parent', 'peer'] if (block + cases.index(case)) % 2 == 0 else ['peer', 'parent']
            for role in order:
                plan.append(dict(block=block, path=case[0], mode=case[1], workload=case[2],
                                 catalog_state='as-is', role=role))
    return plan


def validate(row, protocol):
    r = row['result']
    n = r['samples']
    require(row['exit_code'] == 0 and r['status'] == 'ok', 'failed cell')
    require(type(n) is int and n >= protocol['min_samples_per_cell'], 'sample minimum')
    require(r['seconds'] >= protocol['seconds_per_cell'], 'duration minimum')
    for key in ('path', 'mode', 'workload', 'catalog_state'):
        require(r[key] == row[key], 'cell identity ' + key)
    require(r['protocol'] == 'RESP2' and r['connections'] == 1 and r['pipeline'] == 1,
            'public connection contract')
    require(r['requested_seconds'] == protocol['seconds_per_cell']
            and r['requested_min_samples'] == protocol['min_samples_per_cell'], 'requested limits')
    require(r['warmup_samples'] == protocol['warmup_samples'] and r['cold_samples'] == 1,
            'warmup/cold scope')
    require(r['validated_measured_commands'] == n and r['validated_cold_commands'] == 1
            and r['validated_warmup_commands'] == protocol['warmup_samples'], 'validation counts')
    require(r['all_replies_verified'] is True and r['final_state_verified'] is True,
            'reply/terminal verification')
    close(r['commands_per_second'], n / r['seconds'], 'throughput formula')
    hist = r['latency_histogram_ns_count']
    require(bool(hist), 'histogram empty')
    last = -1
    total = 0
    time_sum = 0
    for ns, frequency in hist:
        require(type(ns) is int and ns > last and type(frequency) is int and frequency > 0,
                'sorted unique histogram with positive frequencies')
        last = ns
        total += frequency
        time_sum += ns * frequency
    require(total == n, 'histogram count')
    require(time_sum <= math.ceil(r['seconds'] * 1e9) + 1, 'latency sum within elapsed')
    for percent, field in ((50, 'p50_us'), (99, 'p99_us'), (100, 'max_us')):
        close(r[field], quantile(hist, n, percent), field + ' nearest rank')
    require(r['p99_report_min_samples'] == 10000 and r['p99_sample_count_gate'] == (n >= 10000),
            'P99 sample qualification')
    clocks = r['process_cpu_samples_ns']
    for owner in ('target', 'driver'):
        before, after = clocks[owner + '_before'], clocks[owner + '_after']
        require(type(before) is int and type(after) is int and 0 <= before <= after,
                owner + ' CPU chronology')
        require(r[owner + '_cpu_ns'] == after - before, owner + ' CPU delta')
    close(r['cpu_ns_per_op'], r['target_cpu_ns'] / n, 'target CPU/op')
    close(r['driver_cpu_ns_per_op'], r['driver_cpu_ns'] / n, 'driver CPU/op')
    for phase in ('memory_before', 'memory_after', 'driver_memory_before', 'driver_memory_after'):
        memory = r[phase]
        require(type(memory['rss_kib']) is int and type(memory['pss_kib']) is int
                and memory['rss_kib'] >= memory['pss_kib'] > 0, phase + ' observed RSS/PSS')
    if row['path'] == 'embedded':
        require(r['driver_pid'] == r['target_pid'], 'embedded CPU owner')
    else:
        require(r['driver_pid'] != r['target_pid'] and r['tcp_pid_verified_by_info'] is True,
                'TCP owned server identity')
    identity = r.get('evalsha_identity')
    if row['workload'].startswith('evalsha_'):
        expected = protocol['sources'][row['workload']]
        require(identity == expected, 'frozen generated script and payload identity')
        source = identity['source_utf8'].encode()
        require(len(source) == identity['source_bytes']
                and hashlib.sha1(source).hexdigest() == identity['source_sha1'], 'source bytes/SHA1')
        checksum = identity['seed']
        for i in range(1, identity['semantic_steps'] + 1):
            checksum = (checksum * 33 + i) % 1000003
        require(checksum == identity['expected_checksum'], 'independent recurrence checksum')
        require(identity['script_exists_before_cold'] is True, 'cache established before observed call')
    else:
        require(identity is None, 'control is not a cached-script target')
    started, finished = datetime.fromisoformat(row['started']), datetime.fromisoformat(row['finished'])
    require(finished >= started, 'cell chronology')
    return started, finished


def aggregate(rows):
    groups = defaultdict(lambda: defaultdict(dict))
    for row in rows:
        key = (row['path'], row['mode'], row['workload'])
        pair = groups[key][row['block']]
        require(row['role'] not in pair, 'duplicate role')
        pair[row['role']] = row['result']
    records = []
    for key, blocks in sorted(groups.items()):
        require(set(blocks) == set(range(6)), 'six complete blocks')
        ratios = defaultdict(list)
        observations = []
        for block, pair in sorted(blocks.items()):
            require(set(pair) == {'parent', 'peer'}, 'both pair roles')
            parent, peer = pair['parent'], pair['peer']
            for metric in ('commands_per_second', 'cpu_ns_per_op', 'p99_us'):
                ratios[metric].append(peer[metric] / parent[metric])
            for metric in ('rss_kib', 'pss_kib'):
                ratios[metric].append(peer['memory_after'][metric] / parent['memory_after'][metric])
            driver_weight = 1 if key[0] == 'tcp' else 0
            ratios['total_cpu_ns_per_op'].append(
                (peer['cpu_ns_per_op'] + driver_weight * peer['driver_cpu_ns_per_op']) /
                (parent['cpu_ns_per_op'] + driver_weight * parent['driver_cpu_ns_per_op']))
            observations.append({'block': block, 'parent_samples': parent['samples'],
                                 'peer_samples': peer['samples']})
        medians = {k: statistics.median(v) for k, v in ratios.items()}
        records.append({'path': key[0], 'mode': key[1], 'workload': key[2],
                        'paired_ratios': dict(ratios), 'paired_medians': medians,
                        'faster_pairs': sum(x > 1 for x in ratios['commands_per_second']),
                        'less_cpu_pairs': sum(x < 1 for x in ratios['cpu_ns_per_op']),
                        'sample_counts': observations,
                        'all_samples_at_least_10000': all(min(x['parent_samples'], x['peer_samples']) >= 10000
                                                         for x in observations)})
    return records


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--archive', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    report = {'valid': False, 'checks': 0, 'errors': [], 'scope': 'original measurements and chronological gates only'}
    try:
        with args.archive.open('rb') as f:
            digest = hashlib.file_digest(f, 'sha256').hexdigest()
        require(digest == EXPECTED_ZIP, 'original archive SHA256')
        with zipfile.ZipFile(args.archive) as z:
            require(z.testzip() is None, 'all member CRCs')
            require(len(z.namelist()) == len(set(z.namelist())), 'unique member paths')
            manifest = json.loads(z.read(PREFIX + 'manifest.json'))
            p = manifest['evalsha_protocol']
            require(manifest['status'] == 'complete' and manifest['evalsha_ab_started'] is True,
                    'completed run with AB')
            require(p['paths'] == ['embedded', 'tcp'] and p['modes'] == ['memory']
                    and p['blocks_per_panel'] == 6 and p['seconds_per_cell'] == 1.5
                    and p['min_samples_per_cell'] == 1000 and p['seed'] == 15804,
                    'frozen experiment parameters')
            plan = planned(p)
            require(len(plan) == 240, '20 cases x six pairs')
            panels = {}
            bounds = p['aa_bounds_peer_over_parent']
            for comparison in ('aa', 'ab'):
                root = PREFIX + 'evalsha-' + comparison + '/'
                require(json.loads(z.read(root + 'plan.json')) == plan, 'frozen balanced randomized plan')
                rows = [json.loads(line) for line in z.read(root + 'runs.jsonl').splitlines()]
                require(len(rows) == 240, 'all planned measurements retained')
                chronology = []
                for index, (row, expected) in enumerate(zip(rows, plan)):
                    require(row['cell'] == index and all(row[k] == v for k, v in expected.items()),
                            'exact chronological cell identity')
                    chronology.append(validate(row, p))
                require(all(a[1] <= b[0] for a, b in zip(chronology, chronology[1:])),
                        'measurement cells do not overlap')
                records = aggregate(rows)
                require(len(records) == 20, 'complete case inventory')
                panels[comparison] = {'cells': len(rows), 'first': rows[0]['started'],
                                      'last': rows[-1]['finished'], 'cases': records,
                                      'windows_below_10000': sum(row['result']['samples'] < 10000 for row in rows)}
            require(datetime.fromisoformat(panels['aa']['last']) <= datetime.fromisoformat(panels['ab']['first']),
                    'all AA measurements finish before AB')
            failures = []
            for case in panels['aa']['cases']:
                for metric, (lower, upper) in bounds.items():
                    value = case['paired_medians'][metric]
                    if not lower <= value <= upper:
                        failures.append({'path': case['path'], 'workload': case['workload'], 'metric': metric,
                                         'median': value, 'lower': lower, 'upper': upper})
            require(not failures, 'all 20 AA cases meet prospectively declared bounds')
            require(manifest['evalsha_aa_gate']['passed'] is True and manifest['evalsha_aa_gate']['aa_cells'] == 240,
                    'runner AA record matches independently recomputed gate')
            report.update(valid=True, archive_sha256=digest, member_count=len(z.namelist()), panels=panels,
                          aa_gate={'passed': not failures, 'failures': failures},
                          interpretation='Embedded and TCP must both be assessed; low-count P99 is descriptive. '
                                         'No pooled A/A correction or deletion of adverse pairs. '
                                         'CPU total is server+driver only for TCP, not double-counted for Embedded.')
    except BaseException as error:
        report['errors'].append(repr(error))
    report['checks'] = CHECKS
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(report, indent=2) + '\n')
    print(json.dumps({k: report[k] for k in ('valid', 'checks', 'errors')}))
    return 0 if report['valid'] else 1


if __name__ == '__main__':
    raise SystemExit(main())
