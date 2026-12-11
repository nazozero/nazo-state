#!/usr/bin/env python3
"""Independent offline arithmetic/provenance review of the frozen 18+6 controls.

No producer summary implementation is imported. No product/build is executed.
Original JSONL, per-invocation results and histograms are the numeric inputs.
The main independent protocol review supplies previously verified source/ELF
provenance; --check-bodies optionally rehashes each shared ELF path once, only
after every experiment has stopped. Output must be new and outside inputs.
"""
import argparse
import collections
import datetime
import hashlib
import json
import math
from pathlib import Path
import statistics
import sys
import traceback

BASE = '6d3a294a5842630c5371b8abed2e6cbaa12bdd24'
CANDIDATE = '8c6b5d27d3cb7fa3b68932164bafcab8c4f77fe6'
CONTRACTS = {
    'pr158.g.packed-ordinary-controls.v1': ('755b72817db8ec169e4782a7c054f1c75694bb2567f537213a9a0195c539a8df', ['native', 'commands'], ['kv-get', 'kv-set', 'ts-range-regular']),
    'pr158.g.packed-idle-tcp-controls.v1': ('91b239c43b2cda3a0d1f48edb1949067a4c3d3bf2d418c41334e6214ff28847a', ['tcp'], ['kv-get', 'kv-set']),
}
FIELDS = ('commands_per_second', 'primary_commands_per_second', 'cpu_ns_per_command', 'p99_us', 'rss_kib', 'pss_kib')
BOUNDS = {k: [.85, 1.15] if k == 'p99_us' else [.95, 1.05] for k in FIELDS if k != 'primary_commands_per_second'}
PAIR_ORDER = [['control', 'candidate'], ['candidate', 'control'], ['control', 'candidate'], ['candidate', 'control']]


def digest(path):
    h = hashlib.sha256()
    with Path(path).open('rb') as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b''):
            h.update(block)
    return h.hexdigest()


def load(path):
    return json.loads(Path(path).read_text())


def finite(value):
    return isinstance(value, (int, float)) and not isinstance(value, bool) and math.isfinite(value)


def safe_ratio(after, before):
    return after / before if finite(after) and finite(before) and min(after, before) > 0 else None


def equal(a, b):
    return (a is None and b is None) or (finite(a) and finite(b) and math.isclose(a, b, rel_tol=1e-12, abs_tol=1e-10))


def paired(rows):
    """Independent fixed four-pair calculation; unknown never deletes a pair."""
    pairs = []
    for block in range(4):
        members = [r for r in rows if r['block'] == block]
        by_role = {r['role']: r for r in members}
        if len(members) != 2 or set(by_role) != {'control', 'candidate'}:
            pairs.append({'block': block, 'valid': False, 'reason': 'missing/duplicate pair'})
            continue
        a, b = by_role['control'], by_role['candidate']
        ratios = {k: safe_ratio(b[k], a[k]) for k in FIELDS}
        valid = all(r['minimum_samples_met'] and r['time_target_met'] and r['p99_reportable'] for r in members)
        valid = valid and all(ratios[k] is not None for k in BOUNDS)
        pairs.append({'block': block, 'valid': valid, 'ratios': ratios,
                      'control': {k: a[k] for k in FIELDS}, 'candidate': {k: b[k] for k in FIELDS},
                      'samples': {role: by_role[role]['samples'] for role in by_role}})
    ratios = {k: [p.get('ratios', {}).get(k) for p in pairs] for k in FIELDS}
    medians = {k: statistics.median(values) if all(v is not None for v in values) else None for k, values in ratios.items()}
    valid = len(rows) == 8 and all(p['valid'] for p in pairs)
    failed = [k for k, (low, high) in BOUNDS.items() if medians[k] is None or not low <= medians[k] <= high]
    adverse = [k for k, (low, high) in BOUNDS.items() if medians[k] is not None and
               (medians[k] < low if k == 'commands_per_second' else medians[k] > high)]
    directions = [k for k, v in medians.items() if v is not None and
                  (v < 1 if k in ('commands_per_second', 'primary_commands_per_second') else v > 1)]
    return {'valid': valid, 'aa_passed': valid and not failed, 'aa_failed_metrics': failed,
            'ratios': ratios, 'paired_medians': medians, 'pairs': pairs,
            'unknown_metrics': [k for k, v in medians.items() if v is None],
            'adverse_metrics_if_valid_ab': adverse if valid else [],
            'observed_adverse_even_if_invalid': adverse, 'all_unfavorable_median_directions': directions,
            'absolute_medians': {role: {k: statistics.median([r[k] for r in rows if r['role'] == role])
                                       for k in FIELDS} for role in ('control', 'candidate')}}


class Review:
    def __init__(self, args):
        self.args, self.manifests, self.body_cache = args, {}, {}
        self.proof = load(args.protocol_review)
        self.original_products = Path(self.proof['root'])
        self.report = {'schema': 'pr158.g.packed-controls-independent-review.v1',
                       'complete_inputs': False, 'data_integrity_passed': False, 'automatic_adoption': False,
                       'checks': 0, 'errors': [], 'panels': [], 'body_checks': {},
                       'main_proof': {'path': str(args.protocol_review), 'sha256': digest(args.protocol_review)},
                       'body_policy': 'Each actual ELF path rehashed once' if args.check_bodies else 'Reuse original independent protocol ELF/body proof; no post-controls rehash claimed',
                       'limitations': [
                           'Native AB with identical actual executable hashes is a same-ELF negative control; differences cannot be attributed to product changes.',
                           'Full-feature KV-only data/requests do not mean feature-off or zero initialization allocations. Empty capability coordinators can exist.',
                           'Native/Commands counters cover their process; TCP CPU/RSS/PSS cover only the server, not the client or whole host.',
                           'P99 is one complete closed-loop batch; KV SET batches have two commands. No open-loop or peak-concurrency claim.',
                           'Original runner checks WAL magic before temporary storage cleanup; the absent WAL body cannot be independently rehashed here.',
                           'Final/reopen checks are the frozen driver oracle and completed process receipts, not power-loss durability proof.',
                           'RSS/PSS snapshots and lifetime VmHWM cannot attribute anonymous heap, file mappings or shared pages.',
                           'Logical affinity and the cooperative lock do not prove exclusive physical host resources.',
                       ]}

    def ck(self, value, label):
        self.report['checks'] += 1
        if not value:
            self.report['errors'].append(label)

    def section(self, label, function):
        try:
            return function()
        except Exception as exc:
            self.report['errors'].append(f'{label}: {type(exc).__name__}: {exc}')
            self.report.setdefault('exceptions', []).append({'section': label, 'traceback': traceback.format_exc()})

    def product_path(self, recorded):
        return self.args.products_root / Path(recorded).relative_to(self.original_products)

    def builds(self, report, c):
        self.ck(self.proof['data_integrity_passed'] and self.proof['input_complete'] and not self.proof['errors'], 'main independent source/body proof invalid')
        for role, pin in [('baseline', BASE), ('candidate', CANDIDATE)]:
            arm = report['main_artifacts']['arms'][role]
            path = self.product_path(arm['manifest'])
            m = load(path)
            self.ck(digest(path) == arm['manifest_sha256'] == self.proof['builds'][role]['manifest_sha256'], role + ': immutable raw manifest association')
            self.ck(m['source']['head'] == pin == c['products'][role] and m['source'] == arm['source'], role + ': exact product source')
            self.ck(m['binaries'] == arm['binaries'] and m['complete'] and m['profile'] == c['profile'], role + ': complete original binaries/profile')
            self.ck(m['driver_source_sha256'] == c['shared_runner_sha256']['driver.rs'], role + ': exact measured driver source')
            for target, feature_key in [('nazo_state', 'core_features'), ('nazo_state_server', 'server_features'), ('nazo-state-server', 'server_features')]:
                records = [a for a in m['artifacts'] if a['target']['name'] == target]
                self.ck(len(records) == 1 and all(sorted(a['features']) == sorted(c[feature_key]) and not a['fresh']
                        and a['profile']['opt_level'] == '3' and a['profile']['debuginfo'] == 0
                        and not a['profile']['debug_assertions'] for a in records), role + '/' + target + ': actual full profile/features')
            for key, binary in m['binaries'].items():
                body_proof = self.proof['builds'][role]['copied_elfs'][key]
                self.ck(binary['sha256'] == body_proof['sha256'], role + '/' + key + ': independently verified ELF identity')
                if self.args.check_bodies:
                    file = self.product_path(binary['path'])
                    if str(file) not in self.body_cache:
                        self.body_cache[str(file)] = {'sha256': digest(file), 'bytes': file.stat().st_size}
                    self.ck(self.body_cache[str(file)] == body_proof, role + '/' + key + ': current actual body changed')
            self.manifests[role] = m

    def stage(self, root, original_root, name, shape, phase, c, saved, cpus):
        path = root / 'runs' / name
        plan, rows = load(path / 'plan.json'), [json.loads(s) for s in (path / 'runs.jsonl').read_text().splitlines() if s]
        args = plan['arguments']
        actual_schedule = [[r['block'], r['role'], [r[k] for k in ('surface', 'mode', 'workload')]] for r in rows]
        expected_schedule = [[i, role, list(shape)] for i, pair in enumerate(PAIR_ORDER) for role in pair]
        self.ck(plan['schedule'] == actual_schedule == expected_schedule, name + ': all fixed pairs in original order')
        expected_args = {'surfaces': [shape[0]], 'modes': [shape[1]], 'workloads': [shape[2]], 'blocks': 4,
                         'seed': 15813, 'ms': c[phase + '_ms'], 'min_samples': 1000, 'max_samples': 100000000,
                         'max_ms': 15000, 'warmup_batches': 4, 'max_wal_mib': 512, 'wal_bound_profile': 'source-v1',
                         'points': 1024, 'timeout': 90, 'allow_debug': False}
        self.ck(all(args[k] == v for k, v in expected_args.items()), name + ': exact original options')
        server_cpus = cpus.get('server', cpus.get('measured_process'))
        client_cpus = cpus.get('client', cpus.get('unused_tcp_client_reservation'))
        self.ck(args['server_cpus'] == server_cpus and args['client_cpus'] == client_cpus and not set(server_cpus) & set(client_cpus), name + ': distinct declared affinity')
        self.ck(plan['runner_sha256'] == c['shared_runner_sha256']['run.py'] and plan['driver_sha256'] == c['shared_runner_sha256']['driver.rs']
                and plan['helper_sha256'] == c['shared_runner_sha256']['../pr158_performance/run.py'], name + ': actual frozen runner/helper/driver')
        for role in ('control', 'candidate'):
            selected = 'baseline' if role == 'control' or phase == 'aa' else 'candidate'
            self.ck(plan['manifests'][role] == self.manifests[selected], name + '/' + role + ': unmodified full manifest')
        workload, mode, surface = shape[2], shape[1], shape[0]
        setup, batch_bound = {'kv-get': (8192, 0), 'kv-set': (1048576, 256), 'ts-range-regular': (25182208, 0)}[workload]
        cap = 100000000 if mode == 'memory' or batch_bound == 0 else (512 * 1024 * 1024 - setup - 4 * batch_bound) // batch_bound
        reopens, entries = 0, []
        for row in rows:
            selected = 'baseline' if row['role'] == 'control' or phase == 'aa' else 'candidate'
            m = self.manifests[selected]
            binary = self.manifests['baseline']['binaries']['wire-driver'] if surface == 'tcp' else m['binaries']['native-driver' if surface == 'native' else 'commands-driver']
            label = name + '/' + str(row['block']) + '/' + row['role']
            self.ck(row['source'] == m['source'] and row['driver_sha256'] == binary['sha256'] and row['profile'] == c['profile'], label + ': actual driver/source/profile')
            command = row['command']
            self.ck(len(command) == 5 and command[0] == binary['path'] and command[1] == ('tcp' if surface == 'tcp' else mode)
                    and command[3:] == [workload, str(c[phase + '_ms'])], label + ': actual command argv')
            n, batch = row['samples'], 2 if workload == 'kv-set' else 1
            self.ck(0 < n <= cap and row['maximum_samples'] == cap and row['seconds'] > 0 and row['batch_commands'] == batch,
                    label + ': samples/time/batch/cap')
            self.ck(row['commands'] == row['primary_commands'] == n * batch and row['completed_batches'] == n + 4, label + ': exact command denominators')
            self.ck(row['final_state_verified'] and not row['debug_assertions'] and row['effective_mode'] == mode, label + ': business oracle/durability mode')
            self.ck(row['minimum_samples_met'] == (n >= 1000) and row['time_target_met'] == (row['seconds'] >= c[phase + '_ms'] / 1000)
                    and row['p99_reportable'] == (n >= 1000), label + ': truthful validity flags')
            before, after = row['process_sample_before'], row['process_sample_after']
            cpu = after['cpu_ns'] - before['cpu_ns']
            self.ck(cpu >= 0 and cpu == row['cpu_total_ns'], label + ': process CPU delta')
            for key, value in [('commands_per_second', n * batch / row['seconds']), ('primary_commands_per_second', n * batch / row['seconds']),
                               ('cpu_ns_per_command', cpu / (n * batch)), ('cpu_ns_per_primary_command', cpu / (n * batch))]:
                self.ck(equal(row[key], value), label + ': independent ' + key)
            self.ck(all(row[k] == after[k] for k in ('rss_kib', 'pss_kib', 'peak_rss_kib')), label + ': memory counters')
            histogram = root / Path(row['histogram']).relative_to(original_root)
            self.ck(histogram.is_relative_to(path) and digest(histogram) == row['histogram_sha256'], label + ': histogram identity')
            self.ck(load(histogram.with_name('result.json')) == row, label + ': raw row equals invocation result')
            bins = [tuple(map(int, s.split())) for s in histogram.read_text().splitlines()]
            self.ck(all(upper >= 0 and count > 0 for upper, count in bins) and all(a[0] < b[0] for a, b in zip(bins, bins[1:]))
                    and sum(count for _, count in bins) == n, label + ': complete unique histogram count')
            for percentile in (50, 99):
                rank = (n * percentile + 99) // 100
                for upper, count in bins:
                    rank -= count
                    if rank <= 0:
                        self.ck(equal(row[f'p{percentile}_us'], upper / 1000), label + ': independent histogram quantile')
                        break
            self.ck(row['wal_bound_profile'] == 'source-v1' and (row['wal_setup_bound'], row['wal_bound_per_batch']) == (setup, batch_bound), label + ': source-v1 bound')
            if mode != 'memory':
                self.ck(8 <= row['wal_file_bytes'] <= min(512 * 1024 * 1024, setup + batch_bound * (n + 4)), label + ': actual WAL logical bytes')
                self.ck(row['reopen'] == {'reopen_verified': True, 'final_checksum': row['final_checksum']}, label + ': actual exited/restarted checksum')
                reopens += 1
            else:
                self.ck(row['reopen'] is None and row['wal_file_bytes'] is None, label + ': Memory is not reopened')
            entries.append({'block': row['block'], 'role': row['role'], 'samples': n,
                            'before': before, 'after': after, 'histogram_sha256': row['histogram_sha256'],
                            'source': row['source']['head'], 'actual_driver_sha256': row['driver_sha256'],
                            'server_elf_sha256': m['binaries']['server']['sha256'] if surface == 'tcp' else None,
                            'wal_bytes': row['wal_file_bytes'], 'reopen': row['reopen']})
        result = paired(rows)
        producer_summary = load(path / 'summary.json')
        self.ck(len(producer_summary) == 1, name + ': single producer summary')
        for producer, where in [(producer_summary[0], 'original runner'), (saved, 'controller')]:
            self.ck(producer['ratios'] == result['ratios'] and producer['paired_medians'] == result['paired_medians'], name + ': independent paired ratios differ from ' + where)
        for key in ('valid', 'aa_passed', 'aa_failed_metrics', 'adverse_metrics_if_valid_ab', 'unknown_metrics', 'absolute_medians'):
            self.ck(saved[key] == result[key], name + ': independent ' + key)
        command_dir = root / 'commands' / name
        initial, finished = load(command_dir / 'command.json'), load(command_dir / 'result.json')
        self.ck(finished.get('complete') is True and finished.get('returncode') == 0, name + ': stage controller completion')
        # command.json deliberately records complete=false; the final receipt
        # changes that one field. Compare immutable command fields separately.
        self.ck(all(initial[k] == finished[k] for k in ('argv', 'cwd', 'started', 'timeout_seconds')), name + ': immutable stage invocation')
        result.update(name=name, phase=phase, shape=list(shape), raw_rows=len(rows), reopens=reopens,
                      raw_sha256=digest(path / 'runs.jsonl'), observations=entries,
                      command_started=finished['started'], command_finished=finished['finished'],
                      controller_files={p.name: {'sha256': digest(p), 'bytes': p.stat().st_size} for p in command_dir.iterdir() if p.is_file()})
        same = (surface == 'native' and self.manifests['baseline']['binaries']['native-driver']['sha256'] == self.manifests['candidate']['binaries']['native-driver']['sha256'])
        result['same_native_elf_negative_control'] = same
        result['product_change_attribution_allowed'] = phase == 'ab' and result['valid'] and not same
        return result

    def panel(self, root):
        top = load(root / 'result.json')
        contract_hash, surfaces, workloads = CONTRACTS[top['schema']]
        c = top['contract']
        self.ck(top['complete'] and not top.get('failure'), str(root) + ': completed input')
        self.ck(top['contract_sha256'] == contract_hash and c['surfaces'] == surfaces and c['workloads'] == workloads
                and c['modes'] == ['memory', 'write', 'sync'], str(root) + ': exact fixed roster/contract')
        self.ck(c['aa_bounds'] == BOUNDS and c['pair_order'] == PAIR_ORDER and c['pairs'] == 4
                and c['aa_ms'] == 1000 and c['ab_ms'] == 1500 and c['seed'] == 15813, str(root) + ': unchanged original gates')
        self.builds(top, c)
        shapes = [(s, mode, w) for s in surfaces for mode in c['modes'] for w in workloads]
        self.ck(top['cells'] == [list(x) for x in shapes], str(root) + ': original complete cells')
        first = root / 'commands' / ('aa-' + '-'.join(shapes[0])) / 'command.json'
        original_root = Path(load(first)['cwd'])
        by_name = {stage['name']: stage for stage in top['stages']}
        self.ck(len(by_name) == len(top['stages']) == 2 * len(shapes), str(root) + ': every AA/AB decision retained')
        summary = {'root': str(root), 'source_schema': top['schema'], 'contract_sha256': contract_hash,
                   'raw_root_result_sha256': digest(root / 'result.json'), 'cells': len(shapes), 'stages': [], 'skipped_ab_cells': []}
        expected_names, observed_times = [], []
        for shape in shapes:
            gate = None
            for phase in ('aa', 'ab'):
                name = phase + '-' + '-'.join(shape)
                expected_names.append(name)
                saved = by_name[name]
                if phase == 'ab' and gate is not None and not gate['aa_passed']:
                    self.ck(saved.get('skipped') is True and not (root / 'runs' / name).exists(), name + ': only failed AA cell skipped')
                    summary['skipped_ab_cells'].append({'shape': list(shape), 'failed_metrics': gate['aa_failed_metrics']})
                    continue
                self.ck(not saved.get('skipped'), name + ': AA passed but AB omitted')
                result = self.section(name, lambda: self.stage(root, original_root, name, shape, phase, c, saved, top['cpu_sets']))
                if result is not None:
                    summary['stages'].append(result)
                    observed_times.append((datetime.datetime.fromisoformat(result['command_started']), datetime.datetime.fromisoformat(result['command_finished'])))
                if phase == 'aa':
                    gate = result
        self.ck([s['name'] for s in top['stages']] == expected_names, str(root) + ': complete original stage order')
        self.ck(all(a <= b for a, b in observed_times) and all(a[1] <= b[0] for a, b in zip(observed_times, observed_times[1:])), str(root) + ': serial stage timing')
        actual_dirs = {p.name for p in (root / 'runs').iterdir() if p.is_dir()}
        self.ck(actual_dirs == {s['name'] for s in summary['stages']}, str(root) + ': all raw stage dirs retained, no extra retries')
        summary['raw_rows'] = sum(s['raw_rows'] for s in summary['stages'])
        summary['reopens'] = sum(s['reopens'] for s in summary['stages'])
        summary['valid_ab_cells'] = [s['shape'] for s in summary['stages'] if s['phase'] == 'ab' and s['valid']]
        summary['invalid_ab_cells'] = [s['shape'] for s in summary['stages'] if s['phase'] == 'ab' and not s['valid']]
        summary['adverse_ab_cells'] = [{'shape': s['shape'], 'metrics': s['observed_adverse_even_if_invalid'],
                                      'valid': s['valid'], 'same_native_elf_negative_control': s['same_native_elf_negative_control']}
                                     for s in summary['stages'] if s['phase'] == 'ab' and s['observed_adverse_even_if_invalid']]
        self.report['panels'].append(summary)

    def run(self):
        complete = all(load(root / 'result.json').get('complete') is True for root in self.args.controls_root)
        self.report['complete_inputs'] = complete
        if not complete:
            self.report['status'] = 'incomplete'
            self.report['partial_status'] = [{'root': str(root), 'status': load(root / 'result.json').get('status'),
                                              'failure': load(root / 'result.json').get('failure')} for root in self.args.controls_root]
            return 3
        for root in self.args.controls_root:
            self.section(str(root), lambda r=root: self.panel(r))
        self.report['body_checks'] = self.body_cache
        self.report['data_integrity_passed'] = not self.report['errors']
        self.report['status'] = 'integrity-verified' if not self.report['errors'] else 'integrity-failed'
        return 0 if not self.report['errors'] else 1


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--controls-root', type=Path, action='append', required=True)
    parser.add_argument('--products-root', type=Path, required=True)
    parser.add_argument('--protocol-review', type=Path, required=True)
    parser.add_argument('--check-bodies', action='store_true')
    parser.add_argument('--output', type=Path, required=True)
    a = parser.parse_args()
    a.controls_root = [p.resolve() for p in a.controls_root]
    a.products_root, a.protocol_review, a.output = a.products_root.resolve(), a.protocol_review.resolve(), a.output.resolve()
    if a.output.exists() or any(a.output == p or p in a.output.parents for p in [*a.controls_root, a.products_root]):
        parser.error('Output must be new and outside every input directory; retain the first review')
    review = Review(a)
    try:
        code = review.run()
    except Exception as exc:
        review.report['errors'].append(f'{type(exc).__name__}: {exc}')
        review.report['exception'] = traceback.format_exc()
        review.report['status'] = 'integrity-failed'
        code = 1
    review.report['verifier_sha256'] = digest(__file__)
    review.report['finished_at_utc'] = datetime.datetime.now(datetime.timezone.utc).isoformat()
    a.output.parent.mkdir(parents=True, exist_ok=True)
    a.output.write_text(json.dumps(review.report, ensure_ascii=False, indent=2, sort_keys=True) + '\n')
    print(json.dumps({'status': review.report['status'], 'checks': review.report['checks'], 'errors': len(review.report['errors']),
                      'panels': len(review.report['panels']), 'output': str(a.output)}))
    return code


if __name__ == '__main__':
    sys.exit(main())
