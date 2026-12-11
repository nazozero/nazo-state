#!/usr/bin/env python3
"""Verify and recompute archived evidence only. No harness, server or compiler runs."""
import argparse
from contextlib import redirect_stdout
import hashlib
import importlib.util
import json
from pathlib import Path, PurePosixPath
import sys
import zipfile

sys.dont_write_bytecode = True
if not __debug__:
    raise RuntimeError('Run without -O: offline evidence checks use assertions.')
HERE = Path(__file__).resolve().parent


def sha(content):
    return hashlib.sha256(content).hexdigest()


def module(name):
    specification = importlib.util.spec_from_file_location(name, HERE / (name + '.py'))
    value = importlib.util.module_from_spec(specification)
    specification.loader.exec_module(value)
    return value


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--bundle', type=Path, default=HERE.parent / 'raw-evidence.zip')
    parser.add_argument('--output', type=Path, required=True, help='New directory outside the evidence bundle')
    parser.add_argument('--source-zip', type=Path, help='Optional original full artifact, independently rehash it too')
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=False)
    expected_zip_sha = args.bundle.with_suffix(args.bundle.suffix + '.sha256').read_text().split()[0]
    assert sha(args.bundle.read_bytes()) == expected_zip_sha, 'Evidence ZIP SHA mismatch'
    with zipfile.ZipFile(args.bundle) as archive:
        names = archive.namelist()
        assert len(names) == len(set(names))
        inventory = json.loads(archive.read('FILE-SHA256.json'))
        assert set(names) == set(inventory['files']) | {'FILE-SHA256.json'}
        for name, receipt in inventory['files'].items():
            path = PurePosixPath(name)
            assert not path.is_absolute() and '..' not in path.parts
            content = archive.read(name)
            assert len(content) == receipt['bytes'] and sha(content) == receipt['sha256'], name
            target = args.output.joinpath(*path.parts)
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(content)
        (args.output / 'FILE-SHA256.json').write_bytes(archive.read('FILE-SHA256.json'))
    artifact, output = args.output / 'evidence', args.output / 'analysis'
    output.mkdir()
    recompute, cluster = module('recompute'), module('recompute_cluster')
    recompute.BASE = cluster.BASE = artifact.resolve()
    recompute.OUT = cluster.OUT = output.resolve()
    recompute.SOURCE_ZIP = args.source_zip
    # Independently check all 308 runs, including finite preflights whose zero
    # CPU tick deltas have no performance meaning. Do not import frozen harness.
    all_runs = {}
    for directory in sorted((artifact / 'runs').iterdir()):
        identity = json.loads((directory / 'identity.json').read_text())
        config_path = artifact / 'configs' / (directory.name + '.json')
        assert recompute.digest(config_path) == identity['config_sha256']
        assert identity['config'] == json.loads(config_path.read_text())
        assert identity['script_sha256'] == recompute.digest(artifact / 'harness/run.py')
        for path, digest in identity['plans'].items():
            assert recompute.digest(recompute.mapped(path)) == digest
        rows = [json.loads(line) for line in (directory / 'runs.jsonl').read_text().splitlines()]
        assert len(rows) == len(identity['schedule'])
        for ordinal, (row, scheduled) in enumerate(zip(rows, identity['schedule'])):
            assert row['ordinal'] == ordinal
            assert all(row[key] == scheduled[key] for key in ('case', 'role', 'repetition'))
            recompute.observation(row, identity['clock_ticks'])
        all_runs[directory.name] = len(rows)
    assert sum(all_runs.values()) == 308
    with (output / 'recompute.stdout').open('w') as stream, redirect_stdout(stream):
        recompute.main()
        cluster.main()
    metrics = json.loads((output / 'recomputed.json').read_text())
    cluster_metrics = json.loads((output / 'cluster-recomputed.json').read_text())
    summary = {
        'meaning': 'Offline evidence checks passed; the original experiment remains failed at its JSON AA gate.',
        'original_zip_sha256': recompute.ORIGINAL_ZIP_SHA256,
        'original_overall_status': metrics['original_overall_status'],
        'raw_runs_reverified': all_runs,
        'builds': {name: {'ref': value['ref'], 'server_sha256': value['server']['sha256']}
                   for name, value in metrics['builds'].items()},
        'panels': {name: {'samples': value['samples'], 'pairs_per_case': value['pairs_per_case'],
                         'roles': value['roles'], 'cases': {
                             label: {'median_ratios': {key: data['median_ratios'][key] for key in
                                     ('ops_per_second', 'cpu_ns_per_op', 'total_cpu_ns_per_op', 'p99_ns', 'rss_kib', 'pss_kib')},
                                     **{key: data[key] for key in ('aa_gates', 'operations_range',
                                     'every_sample_at_least_10000_operations')}}
                             for label, data in value['cases'].items()}}
                   for name, value in metrics['panels'].items()},
        'json_aa_failure': metrics['json_aa_failure'],
        'unexecuted': metrics['unexecuted'],
        'cluster': {name: {key: value[key] for key in ('comparison_cells', 'classifications', 'actual_query_responses')}
                    for name, value in cluster_metrics.items()},
    }
    (output / 'summary.json').write_text(json.dumps(summary, indent=2) + '\n')
    expected = HERE / 'expected-summary.json'
    if expected.exists():
        assert summary == json.loads(expected.read_text()), 'Recomputed summary differs from the reviewed result'
    print(json.dumps({'offline_verification': 'passed', 'raw_runs': sum(all_runs.values()),
                      'original_experiment_status': 'failed', 'json_aa_failed_metrics': metrics['json_aa_failure'],
                      'cluster': summary['cluster'], 'output': str(output)}, indent=2))


if __name__ == '__main__':
    main()
