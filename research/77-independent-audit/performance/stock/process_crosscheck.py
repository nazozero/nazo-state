"""Match every U process, role, scheduled window and observer export against the original bytes."""
import argparse
import csv
import gzip
import json
import math
from collections import Counter
from pathlib import Path


def read_unique(path, keys):
    index = {}
    with path.open() as handle:
        for row in csv.DictReader(handle):
            identity = tuple(row[key] for key in keys)
            if identity in index:
                raise ValueError(f'duplicate export identity: {path.name} {identity}')
            index[identity] = row
    return index


def check(args):
    processes = read_unique(args.u_dir / 'stock-processes.csv', ['id'])
    windows = read_unique(args.u_dir / 'stock-open-windows.csv', ['id', 'window'])
    phases = read_unique(args.u_dir / 'stock-observer-phases.csv', ['id', 'engine', 'mode'])
    counts = Counter()
    errors = []

    def compare(row, fields):
        for field, value in fields.items():
            got = row.get(field, '')
            counts['fields_compared'] += 1
            if value is None:
                ok = got == ''
            elif type(value) is float:
                try:
                    ok = math.isclose(float(got), value, rel_tol=1e-9, abs_tol=1e-6)
                except ValueError:
                    ok = False
            else:
                ok = str(value) == got
            if not ok:
                errors.append([row['id'], row.get('window'), row.get('mode'), field, value, got])

    def dist(prefix, histogram):
        h = histogram or {}
        return {prefix + '_samples': h.get('samples', 0),
                **{prefix + '_' + tail: h.get(tail) for tail in ('p95_ns', 'p99_ns', 'p999_ns')}}

    def scheduled(m):
        result = {
            'offered': m['offered'], 'completed': m['completed'],
            'completed_by_deadline': m['completed_within_measurement_deadline'],
            'completed_after_deadline': m['completed'] - m['completed_within_measurement_deadline'],
            'late_starts': m['late_starts'], 'errors': m['errors'],
            'read_operations': m['reads'], 'write_operations': m['writes'],
        }
        for stage in ('arrival_to_start', 'start_to_finish', 'arrival_to_finish'):
            result.update(dist(stage, m[stage]))
        for role in ('read', 'write'):
            h = m[role+'_latency']['arrival_to_finish']
            result.update(dist(role, h))
            result[role+'_tail_samples'] = (h or {}).get('samples', 0)
        return result

    def memory(who, phase, info):
        return {f'{who}_{phase}_{k}': (info or {}).get(k)
                for k in ('rss_kib', 'pss_kib', 'lifetime_rss_peak_kib')}

    for plan_path in sorted(args.plan_dir.glob('*.json.gz')):
        label = plan_path.name.removesuffix('.json.gz')
        if label == 'durable':
            continue
        plan = json.loads(gzip.decompress(plan_path.read_bytes()))
        for row in plan['rows']:
            ident = row['id']
            exp = processes.pop((ident,))
            counts['planned_processes'] += 1
            dimensions = 'suite id rep engine work workers pass_name keys payload shards pipeline io_threads durability seed'.split()
            compare(exp, {k:row[k] for k in dimensions})
            compare(exp, {k:float(row[k]) for k in ('rate', 'seconds', 'warmup')})
            area = args.runs_root / label / 'runs' / ident if args.runs_root else Path(row['directory'])
            if not (area / 'receipt.json').exists():
                compare(exp, {'status':'started without receipt' if (area/'attempt.json').exists() else 'missing'})
                continue
            receipt = json.loads((area/'receipt.json').read_bytes())
            compare(exp, {'status':receipt['status'] if receipt['status']=='recorded' else 'failed'})
            if receipt['status'] != 'recorded':
                counts['failed'] += 1
                continue
            counts['recorded'] += 1
            raw = [json.loads(l) for l in (area / 'stdout.jsonl').read_bytes().splitlines() if l.strip()]
            if row['pass_name'] == 'observer':
                for phase in raw:
                    w = phases.pop((ident,phase['engine'],phase['mode']))
                    keys = ('engine','mode','ops','samples','wall_ns','process_ns','worker_ns','p95_ns','p99_ns','p999_ns')
                    compare(w,{**{k:phase[k] for k in keys},'rep':row['rep'],
                               'throughput':phase['ops'] * 1e9 / phase['wall_ns'],
                               'cpu_ns_per_op':phase['process_ns'] / phase['ops']})
                    counts['observer_phases'] += 1
                continue
            out = raw[0]
            if row['pass_name'] == 'open':
                m = out['metrics']
                n = m['completed']
                qualified = out['warmup_backlog_ns'] == 0 and out['cpu_snapshot_late_ns'] <= 1_000_000
                cpu = (out['process']['cpu_ns'] + (out['server_cpu_ns'] or 0)) / n
                expected = {**scheduled(m), 'aggregate_tail_samples':m['arrival_to_finish']['samples'],
                            'cpu_accounting_qualified':qualified,'calling_process_cpu_ns':out['process']['cpu_ns'],
                            'cpu_denominator_completed':n, 'cpu_ns_per_op':cpu if qualified else None,
                            'raw_total_cpu_ns_per_completed':cpu,
                            'throughput':n * 1e9 / (round(row['seconds']*1e9) + out['all_work_drain_ns']),
                            'deadline_fraction':m['completed_within_measurement_deadline']/n,
                            **{k:out[k] for k in ('warmup_backlog_ns','cpu_snapshot_late_ns','request_drain_ns','all_work_drain_ns','server_cpu_ns')}}
                for phase in ('before','after'):
                    expected.update(memory('calling_process',phase,out['memory_'+phase]))
                    expected.update(memory('server',phase,out['server_memory_'+phase]))
                compare(exp, expected)
                for window in out['windows']:
                    w = windows.pop((ident,str(window['scheduled_window'])))
                    compare(w, {**scheduled(window['metrics']), 'duration_ms':window['duration_ms'],
                                'rep':row['rep'], 'engine':row['engine'], 'work':row['work']})
                    counts['scheduled_windows'] += 1
            else:
                m = out['result']['measurement']
                n = m['operations']
                expected = {
                    **{k:m[k] for k in ('read_operations','write_operations','churn_pairs','transactions','errors',
                                         'process_cpu_wall_window_ns','worker_cpu_ns','server_cpu_ns')},
                    'calling_process_cpu_ns':m['client_cpu_ns'], 'completed':n, 'cpu_denominator_completed':n,
                    'aggregate_tail_samples': m['latency']['samples'], 'operations':n,
                    'rss_kib':m['total_sampled_peak']['rss_kib'], 'pss_kib':m['total_sampled_peak']['pss_kib'],
                    'cpu_ns_per_op':(m['client_cpu_ns']+(m['server_cpu_ns'] or 0))/n,
                    'measurement_elapsed_seconds':m['elapsed_seconds'],'throughput':n/m['elapsed_seconds'],
                    'warmup_operations':out['result']['warmup']['operations'],
                    **{k:m['latency'][k] for k in ('p95_ns','p99_ns','p999_ns')},
                }
                for role in ('read','write'):
                    h = m[role+'_latency']
                    expected.update({role+'_tail_samples':h['samples'], **{role+'_'+k:h[k] for k in ('p95_ns','p99_ns','p999_ns')}})
                for who, key in (('calling_process','client'),('server','server')):
                    for phase in ('before','after','sampled_peak'):
                        expected.update(memory(who,phase,m.get(key+'_'+phase)))
                compare(exp,expected)
    return dict(counts=counts,extra_processes=list(processes),extra_windows=list(windows),
                extra_observer_phases=list(phases),discrepancies=errors)


if __name__=='__main__':
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--plan-dir',type=Path,required=True)
    parser.add_argument('--u-dir',type=Path,required=True)
    parser.add_argument('--runs-root',type=Path)
    print(json.dumps(check(parser.parse_args()),indent=2))
