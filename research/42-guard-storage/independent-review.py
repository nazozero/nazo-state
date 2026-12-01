#!/usr/bin/env python3
"""Audit one finalized public panel from original process JSON, independently of its summary producer."""
import argparse
import bisect
import collections
import csv
import datetime as dt
import hashlib
import itertools
import json
import math
import statistics
from pathlib import Path


def sha(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def read(path):
    return json.loads(path.read_text())


def key(row):
    return tuple(row[k] for k in ('round', 'workload', 'pass', 'engine'))


def validate_population(m, name):
    output = m[name]
    hdr = m[name + '_hdr']
    assert hdr['encoding'] == '[inclusive_bucket_upper_ns,count]' and hdr['significant_digits'] == 3
    buckets = hdr['recorded_buckets']
    assert all(isinstance(upper, int) and isinstance(n, int) and upper >= 0 and n > 0 for upper, n in buckets)
    assert all(b[0] < c[0] for b, c in zip(buckets, buckets[1:]))
    counts = list(itertools.accumulate(n for _, n in buckets))
    total = counts[-1] if counts else 0
    assert total == output['samples'] and output['p999_min_samples'] == 100000
    for pct, field in [(0.5, 'p50_ns'), (.95, 'p95_ns'), (.99, 'p99_ns'), (.999, 'p999_raw_ns')]:
        value = buckets[bisect.bisect_left(counts, math.ceil(pct * total))][0] if total else None
        assert output[field] == value, (name, field, value, output[field])
    assert output['p999_ns'] == (output['p999_raw_ns'] if total >= 100000 else None)
    return total


def panel(inputs, raw_dir):
    plan = read(inputs / 'plan.json')
    groups = plan['plan']
    row_file = inputs / 'rows.jsonl'
    rows = [json.loads(line) for line in row_file.read_text().splitlines()]
    expected = [tuple(seq) for group in groups for seq in group]
    assert [key(row) for row in rows] == expected and len(set(expected)) == len(rows)
    for binary in plan['binaries'].values():
        assert sha(Path(binary['path'])) == binary['sha256']
    checked = {}
    witnesses = {}
    for row in rows:
        rnd, work, mode, engine = key(row)
        path = raw_dir / f'{work}-{mode}-r{rnd}-{engine}.json'
        assert sha(path) == row['sha256'], path
        raw = read(path)
        m = raw['result']['measurement']
        config = raw['config']
        assert config['engine'] == ('nazo' if engine in ('base','candidate') else engine)
        assert (config['workload'], config['pass'], config['threads'], config['shards'],
                config['keys'], config['seed'], config['mode']) == (work, mode, 4, 256, 65536, 42 + 17*rnd, 'memory')
        assert row['oracle'] == raw['result']['oracle'] and row['oracle']['passed'] and row['errors'] == m['errors'] == 0
        if work == 'tx2':
            assert row['oracle']['kind'] == 'exact_per_key_net_delta' and row['oracle']['verified_keys'] == 65536
        assert row['operations'] == m['operations'] > 0 and row['elapsed_s'] == m['elapsed_seconds']
        assert math.isclose(row['ops_s'], row['operations']/row['elapsed_s'], rel_tol=1e-12)
        cpu = m['client_cpu_ns'] + (m['server_cpu_ns'] or 0)
        assert math.isclose(row['cpu_ns_op'], cpu / row['operations'], rel_tol=1e-12)
        assert {f: row[f] for f in ('pss_kib','rss_kib')} == m['total_sampled_peak']
        counts = [validate_population(m, field) for field in ('latency','read_latency','write_latency')]
        for field in ('samples','p95_ns','p99_ns','p999_ns'):
            assert row[field] == m['latency'][field]
        if mode == 'latency':
            assert work == 'tx2' and counts == [row['operations'], 0, row['operations']]
            assert m['latency_hdr'] == m['write_latency_hdr'] and m['transactions'] == row['operations']
            assert counts[0] >= 100000
            buckets = m['latency_hdr']['recorded_buckets']
            sums = list(itertools.accumulate(n for _, n in buckets))
            thresholds = []
            for quantile in (.95, .99, .999):
                rank = math.ceil(quantile * counts[0])
                pos = bisect.bisect_left(sums, rank)
                below = sums[pos-1] if pos > 0 else 0
                assert below < rank <= sums[pos]
                thresholds.extend((rank, below, buckets[pos][0], sums[pos]))
            witnesses[key(row)] = [row['sha256'], counts[0], *thresholds]
        else:
            assert counts == [0, 0, 0]
        checked[key(row)] = row
    return plan, checked, witnesses


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    for name in ('panel','raw','output'):
        cli.add_argument('--'+name, type=Path, required=True)
    for name in ('replacement','replacement-raw','cutoff-receipt'):
        cli.add_argument('--'+name, type=Path)
    args = cli.parse_args()
    plan, rows, original_witnesses = panel(args.panel, args.raw)
    replacements = {}
    totals = {'original_rows': len(rows), 'replacement_rows': 0}
    selected = dict(rows)
    files = [args.panel / name for name in ('plan.json','rows.jsonl','summary.json')]
    if args.replacement:
        redo_plan, redo, replacements = panel(args.replacement, args.replacement_raw)
        rec = read(args.cutoff_receipt)
        cutoff = dt.datetime.fromisoformat(rec['conservative_cutoff'])
        independently_selected = [g for g in plan['plan'] if dt.datetime.fromisoformat(rows[tuple(g[0])]['started']) < cutoff]
        assert redo_plan['plan'] == independently_selected
        assert rec['replacement_blocks'] == ['/'.join(map(str, g[0][:3])) for g in independently_selected]
        assert plan['binaries'] == redo_plan['binaries']
        assert all(dt.datetime.fromisoformat(row['started']) >= cutoff for row in redo.values())
        selected.update(redo)
        totals['replacement_rows'] = len(redo)
        files += [args.cutoff_receipt] + [args.replacement / n for n in ('plan.json','rows.jsonl')]
    summary = read(args.panel/'summary.json')
    assert summary['n'] == len(selected)
    expected = {'read':{'throughput'},'changing_write':{'throughput'},'mixed50':{'throughput'},'tx2':{'throughput','latency'}}
    assert {(g['workload'],g['pass']) for g in summary['groups']} == {(w,p) for w in expected for p in expected[w]}
    count = 0
    for g in summary['groups']:
        grouped = collections.defaultdict(dict)
        for (rnd, w, p, engine), row in selected.items():
            if (w,p) == (g['workload'],g['pass']):
                grouped[engine][rnd] = row
        assert set(g['medians']) == set(grouped)
        for engine, runs in grouped.items():
            assert set(runs) == set(range(5))
            for field, declared in g['medians'][engine].items():
                assert declared == statistics.median(r[field] for r in runs.values())
            if engine == 'candidate':
                continue
            for field, declared in g['candidate_over'][engine].items():
                ratios = [grouped['candidate'][rn][field]/runs[rn][field] for rn in range(5)]
                assert declared == {'median_paired_ratio':statistics.median(ratios),
                                    'min':min(ratios),'max':max(ratios),
                                    'higher':sum(v>1 for v in ratios),'lower':sum(v<1 for v in ratios)}
                count += 1
    timed = [r for r in selected.values() if r['pass']=='latency']
    receipt = dict(totals, accepted_rows=len(selected), measured_accepted_operations=sum(r['operations'] for r in selected.values()),
                   aggregate_and_write_qualified_processes=len(timed), empty_read_populations=len(timed),
                   minimum_accepted_samples=min(r['samples'] for r in timed), maximum_accepted_samples=max(r['samples'] for r in timed),
                   paired_comparison_cells=count, all_original_and_replacement_hashes_and_histograms_checked=True,
                   binaries={n:v['sha256'] for n,v in plan['binaries'].items()},
                   input_hashes={p.parent.name+'/'+p.name:sha(p) for p in files},
                   reviewer_sha256=sha(Path(__file__)), utc=dt.datetime.now(dt.timezone.utc).isoformat())
    witness_path = args.output.with_suffix('.csv')
    with witness_path.open('w',newline='') as stream:
        writer = csv.writer(stream,lineterminator='\n')
        writer.writerow(['source', 'accepted', 'round', 'engine', 'raw_sha256', 'aggregate_equals_write_n',
                         *[q + '_' + col for q in ('p95','p99','p999') for col in ('rank','count_below','upper_ns','count_through')]])
        for source, populations in [('original', original_witnesses), ('replacement', replacements)]:
            for k, record in populations.items():
                writer.writerow([source, int(record[0] == selected[k]['sha256']), k[0], k[3], *record])
    receipt['threshold_witness_rows'] = len(original_witnesses) + len(replacements)
    receipt['threshold_witness_csv_sha256'] = sha(witness_path)
    args.output.write_text(json.dumps(receipt,indent=2)+'\n')


if __name__ == '__main__':
    main()
