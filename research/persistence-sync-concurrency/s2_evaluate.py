"""Evaluate the unchanged S2 preregistered gates from complete raw evidence."""
import hashlib
import json
from pathlib import Path
import statistics

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
SCREEN = HERE / 'evidence/screen-epoch-two-v1'
DIAGNOSTIC = HERE / 'evidence/sync-epoch-two-v1'
BUILD = HERE / 'evidence/build-epoch-two-v1'


def load(path):
    return json.loads(path.read_text())


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def summary(values):
    return {'per_rep': values, 'median': statistics.median(values), 'min': min(values), 'max': max(values)}


def main():
    rows = [json.loads(line) for line in (SCREEN / 'rows.jsonl').read_text().splitlines()]
    diag = load(DIAGNOSTIC / 'rows.json')
    assert len(rows) == 36 and len(diag) == 8, 'incomplete evidence; no performance verdict'
    plan = load(SCREEN / 'plan.json')
    assert {(r['rep'], r['threads'], r['payload'], r['pass'], r['engine']) for r in rows} == {tuple(x) for x in plan}
    assert {(r['rep'], r['engine'], r['threads'], r['payload']) for r in diag} == {tuple(x) for x in load(DIAGNOSTIC / 'plan.json')}
    for r in rows:
        directory = SCREEN / r['id']
        receipt = load(directory / 'receipt.json')
        assert receipt['returncode'] == 0
        assert receipt['stdout_sha256'] == sha(directory / 'stdout.json')
        value = load(directory / 'stdout.json')['result']
        assert value['oracle']['passed'] and value['clean_reopen_oracle']['passed']
        measurement = value['measurement']
        for field, source in [('operations', 'operations'), ('ops_s', 'operations_per_second'),
                              ('cpu_ns_op', 'total_cpu_ns_per_operation')]:
            assert r[field] == measurement[source]
    for r in diag:
        directory = DIAGNOSTIC / f'r{r["rep"]}-{r["engine"]}-t{r["threads"]}-s{r["payload"]}'
        receipt = load(directory / 'receipt.json')
        value = load(directory / 'stdout.json')['result']
        assert receipt['returncode'] == 0 and value['oracle']['passed'] and value['clean_reopen_oracle']['passed']
        assert load(directory / 'summary.json') == r
        measurement = value['measurement']
        records = [list(map(int, line.split())) for line in (directory / 'events.txt').read_text().splitlines()]
        before = [x for x in records if x[1] == measurement['process_cpu_before_ns']]
        after = [x for x in records if x[1] == measurement['process_cpu_after_ns']]
        assert len(before) == len(after) == 1
        delta = [b-a for a, b in zip(before[0][2:], after[0][2:])]
        assert delta[4:] == [0, 0]
        assert r['syncs_per_operation'] == (delta[0]+delta[1])/measurement['operations']
        assert r['mean_sync_in_flight'] == (delta[2]+delta[3])/measurement['process_cpu_wall_window_ns']
    build = load(BUILD / 'build.json')
    preregistration = load(BUILD / 'preregistration.json')
    assert build['plan_sha256'] == preregistration['plan_sha256'] == sha(HERE / 'S2_PLAN.zh_CN.md')
    assert sha(Path(build['binary'])) == build['binary_sha256']
    assert load(SCREEN / 'identity.json')['elf']['candidate'] == build['binary_sha256']
    assert load(DIAGNOSTIC / 'identity.json')['elfs']['candidate'] == build['binary_sha256']
    for stage in ['admission-tests', 'acceptance-build', 'screen-parent', 'diagnostic-parent']:
        receipt = load(BUILD / (stage + '.json'))
        assert receipt['returncode'] == 0
        assert receipt.get('inputs_unchanged', True)
    for name, expected in build['source_files'].items():
        assert sha(Path(build['source']) / name) == expected
    for name, snapshot in load(BUILD / 's1-copied-source.json').items():
        if name.startswith('src/'):
            assert sha(ROOT / name) == snapshot['sha256'], 'root S1 production changed'
    cells = {}
    for threads, payload in [(1, 64), (4, 4096)]:
        for pass_name in ['throughput', 'latency']:
            by = {(r['rep'], r['engine']): r for r in rows
                  if (r['threads'], r['payload'], r['pass']) == (threads, payload, pass_name)}
            metrics = {}
            for field in ['ops_s', 'cpu_ns_op', 'rss_kib', 'pss_kib', 'p95_ns', 'p99_ns', 'p999_ns']:
                if all(by[rep, engine][field] is not None for rep in range(3) for engine in ['candidate', 'baseline']):
                    metrics[field] = summary([by[rep, 'candidate'][field] / by[rep, 'baseline'][field] for rep in range(3)])
                else:
                    metrics[field] = None
            cells[f't{threads}-s{payload}-{pass_name}'] = metrics
    d4 = sorted((r for r in diag if r['engine'] == 'candidate' and r['threads'] == 4), key=lambda r: r['rep'])
    sync = summary([r['syncs_per_operation'] for r in d4])
    overlap = summary([r['mean_sync_in_flight'] for r in d4])
    one = cells['t1-s64-throughput']
    four = cells['t4-s4096-throughput']
    gates = {'complete_valid_identity': True,
             'four_caller_throughput': min(four['ops_s']['per_rep']) > 1 and four['ops_s']['median'] >= 1.10,
             'four_caller_cpu': four['cpu_ns_op']['median'] <= 1.05,
             'one_caller_throughput': one['ops_s']['median'] >= 0.95,
             'one_caller_cpu': one['cpu_ns_op']['median'] <= 1.05,
             'sync_amortization': sync['median'] <= 0.50,
             'sync_overlap': overlap['median'] > 1.0}
    result = {'candidate': 'S2', 'binary_sha256': build['binary_sha256'],
              'evaluator_sha256': sha(Path(__file__).resolve()), 'plan_sha256': build['plan_sha256'],
              'screen_processes': len(rows), 'diagnostic_processes': len(diag),
              'ratios': 'S2 / fixed baseline, per repetition before aggregation', 'cells': cells,
              'syncs_per_operation': sync, 'mean_sync_in_flight': overlap,
              'gates': gates, 'screen_passed': all(gates.values()),
              'decision': 'eligible for further full validation' if all(gates.values()) else 'rejected; no threshold iteration or large matrix'}
    output = HERE / 'evidence/s2-decision-v1.json'
    with output.open('x') as handle:
        json.dump(result, handle, indent=2)
    print(json.dumps(result, indent=2))


if __name__ == '__main__':
    main()
