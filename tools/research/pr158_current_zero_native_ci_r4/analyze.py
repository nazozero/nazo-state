"""Validate retained Native rows and report every paired block; no workloads."""
from collections import Counter
import hashlib
import json
import math
from pathlib import Path
import statistics

from owned import require, save

METRICS = ('commands_per_second', 'cpu_ns', 'p99_us', 'rss_kib', 'pss_kib')


def quantile(hist, percent):
    rank = (sum(hist.values()) * percent + 99) // 100
    for ns, count in sorted(hist.items()):
        rank -= count
        if rank <= 0:
            return ns / 1000
    raise ValueError('empty histogram')


def analyze(panel, spec, expected_order, expected_features, expected_manifests, timing):
    metadata = json.loads((panel / 'metadata.json').read_text())
    rows = [json.loads(line) for line in (panel / 'runs.jsonl').read_text().splitlines()]
    require([(row['block'], row['role'], row['surface'], row['mode'], row['workload']) for row in rows]
            == [tuple(row) for row in expected_order], 'panel is incomplete or order differs')
    require(len(set(metadata['native_shards'].values())) == 1
            and set(metadata['native_shards'].values()) == {256}, 'Native shard count differs')
    require(metadata['manifests'] == expected_manifests
            and set(metadata['manifests']) == {'p0', 'c0', 'p1'},
            'source, feature, binary or alias manifest differs')
    arguments = metadata['arguments']
    require(all(arguments[key] == value for key,value in timing.items())
            and arguments['surfaces'] == ['native']
            and arguments['modes'] == [spec['mode']]
            and arguments['workloads'] == spec['workloads']
            and all(arguments[key] == spec[key] for key in
                    ('keys','resident_keys','value_bytes','key_bytes','pipeline')), 'runner arguments differ')
    for manifest in metadata['manifests'].values():
        core = [row for row in manifest['artifacts']['native'] if row['target']['name'] == 'nazo_state'
                and row['target']['kind'] == ['lib'] and not row['profile']['test']]
        require(len(core) == 1 and sorted(core[0]['features']) == expected_features, 'actual feature union differs')
    require(metadata['manifests']['p0']['binaries']['native-driver']['sha256']
            == metadata['manifests']['p1']['binaries']['native-driver']['sha256'], 'A/A executable differs')
    for row in rows:
        require(row['surface'] == 'native' and row['mode'] == row['effective_mode'] == spec['mode']
                and row['clients'] == 1 and row['final_state_verified']
                and row['minimum_batches_met'] and row['time_target_met']
                and row['keys_per_client'] == spec['keys']
                and row['resident_keys_per_client'] == spec['resident_keys']
                and row['value_bytes'] == spec['value_bytes'] and row['key_bytes'] == spec['key_bytes'],
                'Native mode, shape, state or count/time contract differs')
        require(len(row['samples']) == len(row['histograms']) == 1, 'single-process evidence count differs')
        sample = row['samples'][0]
        counts = Counter()
        histogram = Path(row['histograms'][0]['path'])
        with histogram.open('rb') as stream:
            histogram_sha = hashlib.file_digest(stream, 'sha256').hexdigest()
        require(histogram_sha == row['histograms'][0]['sha256']
                and histogram.stat().st_size == row['histograms'][0]['bytes'], 'raw histogram identity differs')
        for line in histogram.read_text().splitlines():
            ns, count = map(int, line.split())
            require(ns >= 0 and count > 0, 'invalid histogram entry')
            counts[ns] += count
        require(sum(counts.values()) == sample['batches'] == row['batches'] >= timing['min_batches']
                and sample['minimum_batches_met'] and sample['final_state_verified']
                and sample['debug_assertions'] is False and sample['seconds'] >= timing['ms'] / 1000,
                'histogram/client state or minimum duration differs')
        require(quantile(counts, 50) == row['p50_us'] == sample['p50_us']
                and quantile(counts, 99) == row['p99_us'] == sample['p99_us'], 'retained P99/P50 differs')
        expected_pipeline = 33 if row['workload'] == 'push' else 64 if row['workload'].startswith('queue') else spec['pipeline']
        # Original push denominator counts 32 LPUSH calls; its reset DEL remains timed.
        expected_units = 32 if row['workload'] == 'push' else expected_pipeline
        require(row['commands'] == sample['commands'] == row['batches'] * expected_units
                and row['seconds'] == sample['seconds'] and row['pipeline'] == expected_pipeline, 'units/time differs')
        before, after = row['process_before'], row['process_after']
        require(row['commands_per_second'] == sample['commands_per_second'] == row['commands'] / row['seconds']
                and row['cpu_ns'] == (after['cpu_ns'] - before['cpu_ns']) / row['commands']
                and all(row[key] == after[key] for key in ('rss_kib', 'pss_kib', 'peak_rss_kib')),
                'five metrics differ from retained process samples/counts')
        require(all(math.isfinite(row[key]) and row[key] > 0 for key in METRICS), 'zero/nonfinite comparison metric')
        if 'context' in spec:
            report = sample['capability_report']
            require(report['capability_verified'] and report['capability_context'] == spec['context'], 'capability verification differs')
            require(report['live_unrelated_watch_count'] == (spec['keys'] if spec['context'] == 'watch_other' else 0), 'live WATCH count differs')
            if spec['context'] == 'observer':
                require(report['publication_count_including_setup_and_checks'] > 0, 'observer never observed a publication')
        if spec['mode'] != 'memory':
            require(row['reopen_verified'] and row['reopen_kind'] == 'driver normal exit then open', 'native reopen contract differs')
    indexed = {(r['block'], r['role'], r['workload']):r for r in rows}
    comparisons = []
    for candidate, parent in [('c0', 'p0'), ('c0', 'p1'), ('p1', 'p0')]:
        for workload in spec['workloads']:
            ratios = {metric:[indexed[(block,candidate,workload)][metric] / indexed[(block,parent,workload)][metric]
                              for block in range(timing['blocks'])] for metric in METRICS}
            metrics = {}
            for metric, values in ratios.items():
                up = metric == 'commands_per_second'
                metrics[metric] = dict(block_ratios=values, median_ratio=statistics.median(values),
                    median_percent_change=100 * (statistics.median(values) - 1),
                    improved_blocks=sum(v > 1 if up else v < 1 for v in values),
                    adverse_blocks=sum(v < 1 if up else v > 1 for v in values),
                    tied_blocks=sum(v == 1 for v in values))
            comparisons.append(dict(candidate=candidate, parent=parent, workload=workload,
                                    same_elf_control=candidate == 'p1', metrics=metrics))
    result = dict(schema='pr158-native-ci-paired-analysis-r1', complete=True, panel=spec,
                  rows=len(rows), exact_order=True, all_histograms_recomputed=True,
                  all_process_derived_metrics_recomputed=True, comparisons=comparisons,
                  performance_accepted=False,
                  limits=['Three blocks/min1000 are not confidence bounds.',
                          'Native RSS/PSS/CPU include the driver; snapshots are retained numeric process counters, not literal /proc file contents.',
                          'Use only within-feature, within-driver comparisons. No cross-host historical pooling.',
                          'All adverse blocks retained. A/A variation can exceed a small apparent source effect.'])
    save(panel / 'five-metrics.json', result)
    return dict(rows=len(rows), comparisons=len(comparisons), raw_verified=True, performance_accepted=False)
