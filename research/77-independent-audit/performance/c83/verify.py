"""Check C's retained rows at fb75e220 from its research/76-stage83 directory."""
import argparse
import csv
import gzip
import hashlib
import json
import math
import statistics
from pathlib import Path


def verify(root):
    def load(name):
        path = root / name
        data = gzip.open(path, 'rb').read() if name.endswith('.gz') else path.read_bytes()
        return json.loads(data), hashlib.sha256(data).hexdigest()

    def paired(rows, arm, metric):
        by_rep = {}
        for row, value in rows:
            assert row['arm'] in (arm, 'candidate')
            by_arm = by_rep.setdefault(int(row['rep']), {})
            assert row['arm'] not in by_arm
            by_arm[row['arm']] = (row['id'], value)
        assert len(by_rep) == 5
        pairs = []
        for rep, by_arm in sorted(by_rep.items()):
            ci, c = by_arm['candidate']
            ri, r = by_arm[arm]
            pairs.append(dict(repeat=rep, candidate_id=ci, reference_id=ri,
                              candidate=c, reference=r, ratio=c/r))
        return dict(metric=metric, comparator=arm, paired_median=statistics.median(p['ratio'] for p in pairs), pairs=pairs)

    result = {}
    for panel in ('pipeline-tail', 'sync'):
        plan, plan_sha = load(f'sync/{panel}-plan.json')
        specs = {r['id']: r for r in plan['rows']}
        rows = [json.loads(s) for s in (root / f'sync/{panel}.jsonl').read_bytes().splitlines()]
        assert set(specs) == {r['id'] for r in rows} and len(specs) == len(rows)
        for r in rows:
            assert r['plan_sha256'] == plan_sha and r['elf_sha256'] == plan['binaries'][r['arm']]['sha256']
            assert all(specs[r['id']][key] == r[key] for key in specs[r['id']])
            assert r['errors'] == 0 and r['ops'] == r['completed']
            assert math.isclose(r['throughput'], r['completed'] * 1e9 / r['elapsed_ns'])
        if panel == 'pipeline-tail':
            chosen = [r for r in rows if r['work'] == 'get']
            assert all(r['clients'] == 1 and r['value'] == 1 and r['metrics']['samples'] == 100000
                       and r['metrics']['samples'] * r['depth'] == r['completed'] == 3200000 for r in chosen)
            result['sync-p32-get'] = paired([(r,r['metrics']['p999_ns']) for r in chosen], 'baseline', '100000-whole-batch P99.9 ns/arm')
        else:
            for payload in (64,4096):
                for arm in ('redis','valkey'):
                    chosen = [r for r in rows if r['clients'] == 4 and r['value'] == payload and r['arm'] in ('candidate', arm)]
                    assert all(r['reopen_oracle_keys'] == r['key_count'] and r['pass_name'] == 'latency' for r in chosen)
                    group = f'sync-replace-{payload}-{arm}'
                    result[group+'-throughput'] = paired([(r,r['throughput']) for r in chosen], arm, 'successful replacements/s, timed pass')
                    result[group+'-p99'] = paired([(r,r['metrics']['p99_ns']) for r in chosen], arm, 'timed P99 ns')
                    assert all(r['metrics']['p999_ns'] is None and r['metrics']['samples'] < 100000 for r in chosen)

    memory_plan, plan_sha = load('memory/memory-plan.json.gz')
    specs = {r['id']:r for r in memory_plan['jobs']}
    with (root/'memory/memory-rounds.csv').open() as file:
        rows = [r for r in csv.DictReader(file) if r['case']=='get4k_p32' and r['pass_name']=='throughput' and r['arm'] in ('candidate','legacy')]
    for r in rows:
        spec = specs[r['id']]
        assert r['expected_elf_sha256']==spec['expected_elf_sha256'] and r['plan_sha256']==plan_sha
        assert r['correct']=='True' and int(r['errors'])==int(r['returncode'])==int(r['aggregate_samples'])==0
        assert int(r['operations'])==int(r['read_commands']) and int(r['pipeline'])==32 and int(r['threads'])==4
        assert math.isclose(float(r['ops_per_s']),int(r['operations'])/float(r['wall_seconds']))
    result['memory-four-4k-p32'] = paired([(r,int(r['operations'])/float(r['wall_seconds'])) for r in rows], 'legacy', 'read commands/s, no per-command timing')
    nplan, plan_sha = load('native/native-plan.json.gz')
    specs = {r['id']:r for r in nplan['rows']}
    ns, _ = load('native/native-summary.json.gz')
    proj, _ = load('native/native-receipts-project.json.gz')
    data = {r['id']:r for r in proj}
    assert len(specs)==len(data)==ns['recorded']==ns['planned']==480
    assert ns['plan_sha256']==plan_sha and ns['missing']==ns['faults']==[]
    selected=[]
    for r in ns['raw']:
        if not (r['payload']==4096 and r['workers']==4 and r['durability']=='durable' and r['pass_name']=='throughput' and r['arm'] in ('candidate','af3f425')):
            continue
        p = data[r['id']]
        assert r['arm']==specs[r['id']]['arm'] and r['oracle']['passed'] and r['clean_reopen_oracle']['passed']
        assert r['errors']==0 and r['operations']==p['role_ops']['write_operations']
        cpu = (p['process_cpu_after_ns']-p['process_cpu_before_ns'])/r['operations']
        assert math.isclose(cpu,r['cpu_ns_per_op'])
        selected.append((r,cpu))
    result['native-four-4k-sync'] = paired(selected, 'af3f425', 'process CPU ns / successful write')
    return {'upstream':'fb75e2202e91c40a1806a00727cfdf7045f4d9ac', 'results':result}


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('root', type=Path)
    print(json.dumps(verify(parser.parse_args().root),indent=2))
