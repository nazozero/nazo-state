"""Read-only validation plus additional paired comparisons for the frozen panel."""
import argparse
import csv
import hashlib
import json
from pathlib import Path
from statistics import median

ROOT = Path('/workspace/scratch/9b095fa4a08b')
METRICS = ['commands_per_second', 'p99_us', 'cpu_ns', 'rss_kib', 'pss_kib']


def digest(path):
    with Path(path).open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('directory', type=Path)
    args = parser.parse_args()
    plan_path = ROOT / 'validation/native-causal-plan.json'
    plan = json.loads(plan_path.read_text())
    source_index = json.loads(Path(plan['source_index']).read_text())
    assert digest(plan['source_index']) == plan['source_index_sha256']
    sources = {row['role']: row for row in source_index['sources']}
    metadata = json.loads((args.directory / 'metadata.json').read_text())
    rows_path = args.directory / 'runs.jsonl'
    rows = [json.loads(line) for line in rows_path.read_text().splitlines()]
    assert list(metadata['manifests']) == plan['role_order']
    assert len(rows) == plan['cells']
    assert metadata['arguments']['surfaces'] == ['native']
    assert metadata['arguments']['modes'] == ['memory']
    assert metadata['arguments']['workloads'] == plan['workload_order']
    for key in ('blocks', 'seed', 'ms', 'min_batches'):
        assert metadata['arguments'][key] == plan[key], key
    for key, value in {'server_cpus':[0,1,2,3], 'client_cpus':[8], 'keys':64,
                       'value_bytes':32, 'key_bytes':8, 'pipeline':16,
                       'max_ms':60000, 'max_batches':10000000, 'max_wal_mib':2048, 'timeout':180}.items():
        assert metadata['arguments'][key] == value, key
    for name, sha in metadata['harness_sha256'].items():
        assert sha == plan['harness_sha256'][name]
    assert len(set(metadata['native_shards'].values())) == 1
    for role, manifest in metadata['manifests'].items():
        assert manifest['source']['head'] == sources[role]['head']
        assert manifest['source']['head_tree'] == sources[role]['head_tree']
        assert manifest['complete'] and not manifest['source']['dirty'] and not manifest['source']['untracked']
        assert manifest['profile'] == 'ci-release'
        assert manifest['checked_in_release_profile'] == {'debug':1, 'lto':'thin', 'codegen-units':1}
        assert manifest['driver_source_sha256'] == plan['harness_sha256']['driver.rs']
        assert manifest['wrapper_sha256'] is None
        for binary in manifest['binaries'].values():
            assert digest(binary['path']) == binary['sha256']
    indexed = {}
    for expected, row in zip(plan['expected_row_order'], rows):
        assert all(row[key] == expected[key] for key in ('block','role','surface','mode','workload')), expected
        key = (row['role'],row['workload'],row['block'])
        assert key not in indexed
        indexed[key] = row
        assert row['minimum_batches_met'] and row['time_target_met'] and row['final_state_verified']
        assert row['seconds'] >= plan['ms']/1000
        assert row['samples'] and all(sample['batches'] >= plan['min_batches']
                                     and sample['seconds'] >= plan['ms']/1000
                                     and sample['final_state_verified'] and not sample['debug_assertions']
                                     for sample in row['samples'])
        assert sum(sample['batches'] for sample in row['samples']) == row['batches']
        assert sum(sample['commands'] for sample in row['samples']) == row['commands']
    summaries = []
    for kind, comparisons in plan['comparisons'].items():
        for baseline, candidate in comparisons:
            for workload in plan['workload_order']:
                left = [indexed[(baseline,workload,block)] for block in range(plan['blocks'])]
                right = [indexed[(candidate,workload,block)] for block in range(plan['blocks'])]
                summary = {'kind':kind, 'surface':'native', 'mode':'memory', 'workload':workload,
                           'baseline':baseline, 'candidate':candidate, 'pairs':len(left),
                           'minimum_batches':min(row['batches'] for row in left+right),
                           'minimum_measured_seconds':min(row['seconds'] for row in left+right)}
                for metric in METRICS:
                    ratios = [b[metric]/a[metric] for a,b in zip(left,right)]
                    summary[metric] = {'baseline_median':median(row[metric] for row in left),
                                       'candidate_median':median(row[metric] for row in right),
                                       'paired_ratios':ratios, 'paired_pct':(median(ratios)-1)*100,
                                       'improved_pairs':sum(ratio>1 if metric=='commands_per_second' else ratio<1 for ratio in ratios)}
                summaries.append(summary)
    report = {'status':'complete_raw_panel_validated', 'rows':len(rows),
              'runs_sha256':digest(rows_path), 'metadata_sha256':digest(args.directory/'metadata.json'),
              'plan_sha256':digest(plan_path), 'native_shards':metadata['native_shards'],
              'summary_count':len(summaries), 'minimum_batches':min(row['batches'] for row in rows),
              'minimum_seconds':min(row['seconds'] for row in rows),
              'all_correct':True, 'all_minimum_batches_met':True, 'all_time_targets_met':True,
              'note':'All adverse pairs retained. Three blocks are descriptive evidence, not a precision or significance claim. Memory Native excludes search/service and durability claims. cpu_ns is already nanoseconds per command.',
              'summaries':summaries}
    with (args.directory/'causal-paired.json').open('x') as out:
        json.dump(report,out,indent=2)
        out.write('\n')
    base_fields = ['kind','surface','mode','workload','baseline','candidate','pairs','minimum_batches','minimum_measured_seconds']
    metric_fields = [metric+'_'+suffix for metric in METRICS
                     for suffix in ('baseline_median','candidate_median','paired_pct','improved_pairs')]
    with (args.directory/'causal-paired.csv').open('x',newline='') as out:
        writer = csv.DictWriter(out,fieldnames=base_fields+metric_fields)
        writer.writeheader()
        for summary in summaries:
            flat = {key:summary[key] for key in base_fields}
            for metric in METRICS:
                flat.update({metric+'_'+key:value for key,value in summary[metric].items() if key != 'paired_ratios'})
            writer.writerow(flat)
    print(json.dumps({key:value for key,value in report.items() if key != 'summaries'},indent=2))


if __name__ == '__main__':
    main()
