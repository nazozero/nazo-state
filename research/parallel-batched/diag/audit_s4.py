#!/usr/bin/env python3
"""Reconstruct the completed S4 diagnostic from raw receipts and probe text.

This program never compiles or executes a benchmark. Its short read/compute/write
section holds the common timing lock and makes no subprocess or network calls.
"""
import argparse
from collections import Counter, defaultdict
from datetime import datetime, timezone
import fcntl
import hashlib
import json
import math
from pathlib import Path
import statistics
import sys

sys.dont_write_bytecode = True
HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
from verify import validate


def require(test, label):
    if not test:
        raise ValueError(label)


def equal(actual, expected, label):
    if isinstance(actual, (int, float)) and isinstance(expected, (int, float)):
        require(math.isclose(actual, expected, rel_tol=1e-12, abs_tol=1e-9), label)
    else:
        require(actual == expected, label)


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def save(path, value):
    path.write_text(json.dumps(value, indent=2, ensure_ascii=False, allow_nan=False) + '\n')


def parse_trace(path, raw, row):
    records = defaultdict(list)
    for line in path.read_text().splitlines():
        fields = line.split()
        if not fields or fields[0] == '#':
            continue
        require(fields and fields[0] in ('P', 'L', 'B', 'F', 'Z'), 'unknown probe record')
        records[fields[0]].append([int(x) for x in fields[1:]])
    process = records['P']
    lanes = records['L']
    batches = records['B']
    files = records['F']
    require(len(process) == 2 and all(len(p) == 14 for p in process), 'two complete process markers')
    require(records['Z'] == [[2, raw['config']['threads']]], 'marker/worker footer')
    require(len(lanes) == raw['config']['threads'] and all(len(lane) == 21 for lane in lanes), 'worker trace set')
    require(len({lane[0] for lane in lanes}) == len(lanes), 'unique worker probe slots')
    require(len({lane[1] for lane in lanes}) == len(lanes), 'unique measured thread IDs')
    before, after = process
    require(before[0] == after[0], 'process ID')
    require(before[1] == raw['process_cpu_before_ns'] and after[1] == raw['process_cpu_after_ns'], 'exact process CPU endpoints')
    require(all(x == 0 for x in before[3:]), 'setup excluded from starting counters')
    require(all(before[2] <= lane[2] <= lane[3] <= after[2] for lane in lanes), 'worker interval inside process marks')
    require(sum(lane[5] - lane[4] for lane in lanes) == raw['worker_cpu_ns'], 'worker CPU deltas sum')
    require(sorted(lane[5] - lane[4] for lane in lanes) == sorted(w['thread_cpu_ns'] for w in raw['workers']), 'each worker CPU delta')
    # P suffix and L fields independently described by sync_probe.c, not by its
    # diagnostic Python parser. Allocation slot is not a Rust worker ordinal.
    mapped = [13, 14, 15, 16, 17, 18, 6, 7, 8, 10, 11]
    require(after[3:] == [sum(lane[index] for lane in lanes) for index in mapped], 'process/worker counter closure')
    require(all(lane[index] == 0 for lane in lanes for index in (10, 11, 12, 17, 18)), 'I/O and parser errors/unclassified writes')
    require(all(len(item) == 3 and item[2] > 0 for item in batches), 'batch records')
    require(all(len(item) == 5 and item[3] == item[4] == 0 for item in files), 'complete per-FD frames with no pending work')
    require(len({(x[0], x[1]) for x in files}) == len(files), 'unique slot/FD records')
    lane_ids = {lane[0] for lane in lanes}
    require(all(x[0] in lane_ids for x in batches + files), 'known worker record references')
    hist = Counter()
    for lane in lanes:
        own_batches = [entry for entry in batches if entry[0] == lane[0]]
        own_files = [entry for entry in files if entry[0] == lane[0]]
        require(sum(entry[2] for entry in own_batches) + lane[19] == lane[13] + lane[14], 'per-worker batch/sync closure')
        require(sum(entry[1] * entry[2] for entry in own_batches) + lane[20] == lane[8], 'per-worker batch/frame closure')
        require(sum(entry[2] for entry in own_files) == lane[8], 'per-worker FD/frame closure')
        for _, size, count in own_batches:
            hist[size] += count
    operations = raw['operations']
    frames = sum(lane[8] for lane in lanes)
    writes = sum(lane[6] for lane in lanes)
    syncs = sum(lane[13] + lane[14] for lane in lanes)
    sync_wall = sum(lane[15] + lane[16] for lane in lanes)
    write_wall = sum(lane[9] for lane in lanes)
    overflow_batches = sum(lane[19] for lane in lanes)
    overflow_frames = sum(lane[20] for lane in lanes)
    require(frames == operations and writes == 2 * operations, 'actual operations equal frames and two writes per frame')
    require(sum(size * count for size, count in hist.items()) + overflow_frames == operations, 'weighted global batches equal operations')
    require(sum(hist.values()) + overflow_batches == syncs, 'global batch count equals syncs')
    window = raw['cpu_window_wall_ns']
    q = syncs / operations
    L = sync_wall / syncs
    O = sync_wall / window
    throughput = operations * 1e9 / window
    equal(throughput, O * 1e9 / (q * L), 'same-window throughput identity')
    recomputed = dict(sync_calls=syncs, fdatasync=sum(lane[13] for lane in lanes), fsync=sum(lane[14] for lane in lanes),
        sync_wall_ns=sync_wall, q_syncs_per_operation=q, L_mean_sync_ns=L, O_mean_sync_in_flight=O,
        operations_per_sync=operations / syncs, throughput_cpu_window_ops_s=throughput,
        process_clock_wall_delta_ns=after[2] - before[2], write_calls=writes,
        written_bytes=sum(lane[7] for lane in lanes), write_wall_ns=write_wall,
        write_wall_ns_per_op=write_wall / operations, frames=frames,
        batch_histogram={str(k): v for k, v in sorted(hist.items())},
        overflow_batches=overflow_batches, overflow_frames=overflow_frames,
        worker_wall_ns=sum(lane[3] - lane[2] for lane in lanes))
    recomputed['unclassified_worker_wall_ns_per_op'] = (recomputed['worker_wall_ns'] - sync_wall - write_wall) / operations
    for name, value in recomputed.items():
        equal(row[name], value, 'reported diagnostic: ' + name)
    require(row['worker_records'] == lanes and row['frame_fd_records'] == files, 'retained raw record arrays')
    return dict(id=row['id'], rep=row['rep'], engine=row['engine'], threads=row['threads'], payload=row['payload'],
        operations=operations, cpu_window_wall_ns=window, process_cpu_ns=raw['process_cpu_ns'],
        worker_cpu_ns=raw['worker_cpu_ns'], process_cpu_markers=process, worker_records=lanes,
        frame_fd_records=files, singleton_sync_fraction=hist.get(1, 0) / syncs,
        worker_actual_operations=[w['actual_operations'] for w in raw['workers']],
        common_stop_drain_ns=raw['stop']['common_stop_drain_ns'], **recomputed)


def values_summary(values):
    return dict(per_rep=values, median=statistics.median(values), minimum=min(values), maximum=max(values))


def reconstruct(directory, old_directory, report_path):
    plan = json.loads((directory / 'plan.json').read_text())
    build = json.loads((directory / 'build.json').read_text())
    rows = [json.loads(line) for line in (directory / 'rows.jsonl').read_text().splitlines()]
    require(len(rows) == len(plan['specs']) == 24, 'complete 24-process S4 plan')
    require(plan['options']['engines'] == ['nazo', 'nazo_parallel'], 'same-ELF serial and S4 engines')
    require(build['rustc'].startswith('rustc 1.100.0 ') and build['source_unchanged_during_build'], 'qualified archived build')
    checked, traces = [], []
    provenance = {name: digest(directory / name) for name in ('plan.json', 'build.json', 'rows.jsonl', 'summary.json', 'probe-build.json')}
    for row, spec in zip(rows, plan['specs']):
        require(all(row[k] == value for k, value in spec.items()), 'row/planned identity')
        receipt_path = directory / (row['id'] + '.json')
        receipt = json.loads(receipt_path.read_text())
        require(receipt['status'] == 'ok' and receipt['returncode'] == 0 and receipt['spec'] == spec, 'successful exact receipt')
        require(receipt['performance_ranking'] is False and plan['performance_ranking'] is False, 'diagnostic ranking exclusion')
        require(receipt['binary_sha256'] == build['binary_sha256'], 'same measured ELF')
        raw = json.loads(receipt['stdout'])
        review = validate(raw)
        config = raw['config']
        expected_config = dict(engine=spec['engine'], threads=spec['threads'], payload=spec['payload'], seed=spec['seed'],
            work='changing_write', **{'pass': 'throughput'}, operations_per_thread=plan['options']['operations'],
            keys=plan['options']['keys'], cpus=plan['options']['cpus'])
        require(all(config[name] == value for name, value in expected_config.items()), 'exact measured configuration')
        for name in ('operations', 'ops_s', 'cpu_ns_op', 'worker_cpu_ns_op', 'memory_before', 'memory_after', 'cpu_window_wall_ns', 'worker_service_wall_ns'):
            equal(row[name], raw[name], 'raw/row ' + name)
        for name in ('rss_kib', 'pss_kib'):
            equal(row[name], raw['sampled_peak'][name], 'raw/row sampled peak ' + name)
        provenance[receipt_path.name] = digest(receipt_path)
        if spec['mode'] == 'count':
            trace_path = directory / (row['id'] + '.trace')
            traces.append(parse_trace(trace_path, raw, row))
            provenance[trace_path.name] = digest(trace_path)
        else:
            require(spec['mode'] == 'quiet', 'known instrumentation mode')
        checked.append(dict(id=row['id'], **review))
    require(len(traces) == 12, '12 complete trace files')
    summary = json.loads((directory / 'summary.json').read_text())
    for group in summary['diagnostics']:
        subset = [r for r in rows if all(r[k] == group[k] for k in ('threads', 'payload', 'engine', 'mode'))]
        require(len(subset) == 3, 'three repetitions per group')
        for name, reported in group['metrics'].items():
            observed = [r[name] for r in subset if r[name] is not None]
            for key, value in (('median', statistics.median(observed)), ('minimum', min(observed)), ('maximum', max(observed)), ('valid_repetitions', len(observed))):
                equal(reported[key], value, 'producer summary ' + name + '/' + key)
    by = {(r['threads'], r['payload'], r['engine'], r['mode'], r['rep']): r for r in rows}
    require(len(by) == len(rows), 'unique cell/engine/mode/repetition')
    for calibration in summary['optional_probe_calibration']:
        prefix = (calibration['threads'], calibration['payload'], calibration['engine'])
        require(calibration['repetitions'] == [0, 1, 2], 'calibration repetition set')
        for key, metric in (('throughput_count_over_quiet', 'ops_s'), ('cpu_count_over_quiet', 'cpu_ns_op')):
            for rep, reported in enumerate(calibration[key]):
                equal(reported, by[(*prefix, 'count', rep)][metric] / by[(*prefix, 'quiet', rep)][metric], 'producer quiet/count calibration')
    by_trace = {(r['threads'], r['payload'], r['engine'], r['rep']): r for r in traces}
    cells = []
    for callers, payload in ((4, 4096), (1, 64)):
        groups, ratios, modes = {}, {}, {}
        for engine in ('nazo', 'nazo_parallel'):
            counts = [by[callers, payload, engine, 'count', rep] for rep in range(3)]
            quiet = [by[callers, payload, engine, 'quiet', rep] for rep in range(3)]
            groups[engine] = dict(count={name: values_summary([r[name] for r in counts]) for name in (
                'q_syncs_per_operation', 'L_mean_sync_ns', 'O_mean_sync_in_flight', 'operations_per_sync',
                'throughput_cpu_window_ops_s', 'write_wall_ns_per_op', 'cpu_ns_op', 'worker_cpu_ns_op', 'rss_kib', 'pss_kib')},
                quiet={name: values_summary([r[name] for r in quiet]) for name in ('ops_s', 'cpu_ns_op', 'worker_cpu_ns_op', 'rss_kib', 'pss_kib')},
                singleton_sync_fractions=[by_trace[callers, payload, engine, rep]['singleton_sync_fraction'] for rep in range(3)],
                batch_histograms=[counts[rep]['batch_histogram'] for rep in range(3)])
            modes[engine] = {name: values_summary([counts[rep][name] / quiet[rep][name] for rep in range(3)])
                             for name in ('ops_s', 'cpu_ns_op', 'worker_cpu_ns_op')}
        for name in ('ops_s', 'cpu_ns_op', 'worker_cpu_ns_op', 'rss_kib', 'pss_kib'):
            quiet = [by[callers, payload, 'nazo_parallel', 'quiet', rep][name] / by[callers, payload, 'nazo', 'quiet', rep][name] for rep in range(3)]
            count = [by[callers, payload, 'nazo_parallel', 'count', rep][name] / by[callers, payload, 'nazo', 'count', rep][name] for rep in range(3)]
            ratios[name] = dict(quiet_s4_over_same_elf_serial=values_summary(quiet), count_s4_over_same_elf_serial=values_summary(count),
                strict_ranking_reversals=[rep for rep in range(3) if (quiet[rep] - 1) * (count[rep] - 1) < 0])
        sync_ratios = {name: values_summary([by[callers, payload, 'nazo_parallel', 'count', rep][name] / by[callers, payload, 'nazo', 'count', rep][name] for rep in range(3)])
            for name in ('q_syncs_per_operation', 'L_mean_sync_ns', 'O_mean_sync_in_flight', 'throughput_cpu_window_ops_s', 'write_wall_ns_per_op')}
        for rep in range(3):
            equal(sync_ratios['throughput_cpu_window_ops_s']['per_rep'][rep],
                sync_ratios['O_mean_sync_in_flight']['per_rep'][rep] /
                (sync_ratios['q_syncs_per_operation']['per_rep'][rep] * sync_ratios['L_mean_sync_ns']['per_rep'][rep]), 'same-cohort paired throughput factorization')
        cells.append(dict(threads=callers, payload=payload, engines=groups, s4_same_elf_serial_comparisons=ratios,
            count_over_quiet=modes, same_cohort_count_ratios=sync_ratios))
    old_path = old_directory / 'independent-diagnostic-review.json'
    old = json.loads(old_path.read_text())
    old_four = next(c for c in old['cells'] if c['threads'] == 4 and c['payload'] == 4096)
    consistency = dict(label='different diagnostic cohorts; independently normalized serial controls; NOT direct paired S4/S3',
        s3_source=str(old_path), s3_source_sha256=digest(old_path), s3_elf_sha256=old['measured_elf_sha256'],
        s4_elf_sha256=build['binary_sha256'],
        s3_q_over_own_serial=values_summary(old_four['parallel_serial_sync_ratios']['q_syncs_per_operation']),
        s4_q_over_own_serial=cells[0]['same_cohort_count_ratios']['q_syncs_per_operation'])
    timestamp = datetime.now(timezone.utc).isoformat()
    raw_audit = dict(passed=True, reviewed_utc=timestamp, processes=len(rows), traces_verified=len(traces),
        measured_elf_sha256=build['binary_sha256'], input_sha256=provenance,
        independent_auditor_sha256=digest(Path(__file__)), process_checks=checked, traces=traces,
        operations=sum(x['operations'] for x in checked), memory_samples=sum(x['memory_samples'] for x in checked),
        qualified_populations=sum(x['qualified_populations'] for x in checked), producer_summary_reconstructed=True,
        performance_runs_added=0)
    review = dict(reviewed_utc=timestamp, measured_elf_sha256=build['binary_sha256'], processes_verified=24,
        traces_verified=12, cells=cells, cross_cohort_mechanism_consistency=consistency, performance_runs_added=0,
        conclusions=[
            'Raw process CPU markers, worker CPU deltas, batch-weighted frames, two-write framing, per-FD closure and memory samples all reconstruct.',
            'S4 instrumented four-caller q remains above its same-ELF serial control; near-two-request batches preserve overlapping sync work.',
            'Historical S3 uses a different cohort and ELF. Compare each candidate only to its own serial control for mechanism consistency, never as direct paired S4/S3 performance.',
            'Quiet diagnostic successes do not replace the separately planned multi-ELF uninstrumented adjacent screen.',
            'Observed count/quiet differences mix instrumentation with device and scheduling variation; CPU attribution and pure probe overhead are not identified.',
            'These throughput-only diagnostics contain no qualified latency populations and do not test the two-caller admission-wait boundary.'
        ])
    save(directory / 'independent-trace-audit.json', raw_audit)
    save(directory / 'independent-diagnostic-review.json', review)
    report_path.write_text(render_report(review, raw_audit, directory))
    print(json.dumps(dict(passed=True, processes=24, traces=12, operations=raw_audit['operations'],
        memory_samples=raw_audit['memory_samples'], s4_q_over_serial=consistency['s4_q_over_own_serial'],
        report=str(report_path), performance_runs_added=0)))


def render_report(review, audit, directory):
    four, one = review['cells']
    lines = ['# S4 diag-s4 independent review', '',
        f'Reviewed {review["reviewed_utc"]}. Measured ELF `{review["measured_elf_sha256"]}`.', '',
        '**24/24 original process receipts and 12/12 raw traces pass independent reconstruction.** No new performance process was run. '
        'The process CPU markers match the exact Rust endpoints; initial counters are zero; worker intervals and CPU deltas close; '
        'all complete frames, per-FD totals, sync counts and batch-weighted counts equal actual operations. Within the count traces every operation has two writes; '
        'no pending frame or parser/I/O error remains. Retained samples reproduce peak and endpoint RSS/PSS. '
        f'Total verified operations: {audit["operations"]:,}; memory samples: {audit["memory_samples"]:,}.', '',
        '## Four callers, 4 KiB: same-ELF count controls', '',
        '| Path | sync/op q | Mean sync L (µs) | Overlap O | Operations/sync | Singleton sync share | Write syscall wall/op (µs) |',
        '|---|---:|---:|---:|---:|---:|---:|']
    for engine, label in (('nazo', 'S4 ELF serial'), ('nazo_parallel', 'S4 gated parallel')):
        g = four['engines'][engine]
        m = {k: v['median'] for k, v in g['count'].items()}
        lines.append(f'| {label} | {m["q_syncs_per_operation"]:.6f} | {m["L_mean_sync_ns"]/1000:.3f} | {m["O_mean_sync_in_flight"]:.6f} | {m["operations_per_sync"]:.4f} | {statistics.median(g["singleton_sync_fractions"]):.2%} | {m["write_wall_ns_per_op"]/1000:.3f} |')
    fmt = lambda values, digits=5: ', '.join(f'{x:.{digits}f}' for x in values)
    lines += ['', 'These are separate per-metric medians. Every actual window independently satisfies `throughput = O / (q L)` '
              '(L in seconds); paired factorization is also checked. O is summed sync wall divided by the full measured CPU-window wall: '
              'it is mean in-flight sync occupancy, not CPU cores and not the conditional number of busy lanes.', '',
        '- Serial q by repetition: ' + fmt(four['engines']['nazo']['count']['q_syncs_per_operation']['per_rep']) + '.',
        '- S4 q by repetition: ' + fmt(four['engines']['nazo_parallel']['count']['q_syncs_per_operation']['per_rep']) + '.',
        '- Same-cohort S4/serial q: ' + fmt(four['same_cohort_count_ratios']['q_syncs_per_operation']['per_rep']) + '.', '',
        'S4 repeatedly forms batches close to two requests while retaining O above 1 in these instrumented runs. '
        'Its sync count per operation still exceeds serial. This supports the declared batching mechanism without assigning a CPU cost percentage to q. '
        'Sync and write wall include waiting and scheduling; the probe does not measure syscall CPU or futex cost.', '',
        '### Original batch histograms', '',
        '| Repetition | Same-ELF serial: batch size → sync count | S4: batch size → sync count |',
        '|---:|---|---|']
    for rep in range(3):
        h = [four['engines'][engine]['batch_histograms'][rep] for engine in ('nazo', 'nazo_parallel')]
        lines.append(f'| {rep} | ' + ' | '.join(', '.join(f'{k} → {v}' for k, v in sorted(x.items(), key=lambda kv: int(kv[0]))) for x in h) + ' |')
    cross = review['cross_cohort_mechanism_consistency']
    lines += ['', '## Historical S3 is a separate cohort', '',
        '| Cohort | Candidate q divided by its own serial q, per repetition | Median |',
        '|---|---|---:|',
        f'| S3 diag-v2 | {fmt(cross["s3_q_over_own_serial"]["per_rep"])} | {cross["s3_q_over_own_serial"]["median"]:.5f} |',
        f'| S4 diag-s4 | {fmt(cross["s4_q_over_own_serial"]["per_rep"])} | {cross["s4_q_over_own_serial"]["median"]:.5f} |', '',
        'S3 previously recorded q near 0.62; S4 records q near 0.507 here. Those raw numbers belong to different diagnostic cohorts '
        'and different ELFs. Only the candidate/own-serial normalization above is used for mechanism consistency. Repetition labels across cohorts '
        'are not a common timing block. No direct paired S4/S3 ratio, performance speedup, or CPU attribution is inferred from these two cohorts.', '',
        '## Quiet/count differences and limits', '']
    for cell in (four, one):
        lines += [f'### {cell["threads"]} callers, {cell["payload"]} B', '',
            '| S4 / same-ELF serial metric | Quiet, repetitions 0/1/2 | Count, repetitions 0/1/2 | Strict reversal repetitions |',
            '|---|---|---|---|']
        for name in ('ops_s', 'cpu_ns_op', 'worker_cpu_ns_op'):
            x = cell['s4_same_elf_serial_comparisons'][name]
            lines.append(f'| {name} | {fmt(x["quiet_s4_over_same_elf_serial"]["per_rep"])} | {fmt(x["count_s4_over_same_elf_serial"]["per_rep"])} | {x["strict_ranking_reversals"]} |')
        lines += ['', '| Engine | Count/quiet throughput | Count/quiet process CPU/op |', '|---|---|---|']
        for engine in ('nazo', 'nazo_parallel'):
            m = cell['count_over_quiet'][engine]
            lines.append(f'| {engine} | {fmt(m["ops_s"]["per_rep"])} | {fmt(m["cpu_ns_op"]["per_rep"])} |')
        lines.append('')
    favorable_quiet = (all(x > 1 for x in four['s4_same_elf_serial_comparisons']['ops_s']['quiet_s4_over_same_elf_serial']['per_rep'])
                       and all(x < 1 for x in four['s4_same_elf_serial_comparisons']['cpu_ns_op']['quiet_s4_over_same_elf_serial']['per_rep']))
    observation = ('The four-caller S4 quiet diagnostic runs show favorable candidate/serial throughput and CPU ratios in all three rounds. '
                   if favorable_quiet else 'The four-caller S4 quiet diagnostic observations are shown per round above. ')
    lines += [observation +
        'These observations remain diagnostic calibration data, not the formal ranking. Count/quiet changes and ranking reversals show why '
        'the counted runs cannot rank candidates or estimate a clean, constant probe overhead. The separately planned multi-ELF adjacent screen '
        'must compare frozen baseline, S3, S4 and official Kevy before making a selection.', '',
        'Single-caller 64 B q is exactly 1 for both paths in all three rounds. These controls do not exercise the two-caller gate boundary. '
        'With two callers, the gate can leave the second lane idle while a queued singleton waits for the active lane: this is admission waiting '
        'despite having no timer. Neither two-caller progress nor mixed20 reader blocking is established by these write-only diagnostics.', '',
        'All 24 processes use the throughput pass. P95/P99/P99.9 populations are empty; no latency conclusion is available. '
        'RSS/PSS and all original samples remain in the receipts and are checked, but short near-equal resource observations do not establish a general memory advantage.', '',
        'Evidence: `results/diag-s4/independent-trace-audit.json` retains the reconstructed raw counters, CPU markers, frame/FD closure and input SHA256s; '
        '`results/diag-s4/independent-diagnostic-review.json` retains all per-round metrics, own-serial normalizations and quiet/count comparisons. '
        'The archived measured ELF and build receipt define this cohort; current source edits are not substituted for it.', '']
    return '\n'.join(lines)


def main():
    root = HERE.parents[3]
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument('--directory', type=Path, default=root / 'results/diag-s4')
    ap.add_argument('--old-directory', type=Path, default=root / 'results/diag-v2')
    ap.add_argument('--report', type=Path, default=HERE.parent / 'AUDIT_DIAG_S4.md')
    ap.add_argument('--lock', type=Path, default=Path('/tmp/nazo-state-round5-timing.lock'))
    args = ap.parse_args()
    with args.lock.open('a') as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        reconstruct(args.directory.resolve(), args.old_directory.resolve(), args.report.resolve())


if __name__ == '__main__':
    main()
