"""Recompute the two deployment tables from the recorded JSON, without running servers."""
from pathlib import Path
import csv
import json

base = Path(__file__).resolve().parent

def summarize(path):
    r = json.loads(path.read_text())
    n = r['overall']['count']
    assert n == r['rate'] * r['seconds']
    assert sum(sec['count'] for sec in r['windows']) == n
    assert n - r['completed_by_cutoff'] == r['windows'][-1]['debt_at_end']
    assert r['fully_checked_end_keys'] == 128 + 3 * r['group_per_wave']
    expect = 0 if r['profile'] == 'noexpiry' else 3 * r['group_per_wave']
    assert r['server_counter_delta_before_oracle']['expired_keys'] == expect
    assert r['resident_dbsize_before_full_oracle'] == r['fully_checked_end_keys'] - expect
    sec = r['seconds']
    wall = r['actual_last_completion_from_epoch_ns'] / 1e9
    row = {
        'run':path.parent.name, 'case':r['profile'],
        'first_due_minus_cpu_snapshot_ms':round(r['first_due_minus_cpu_snapshot_ns']/1e6,4),
        'cpu_qualified_snapshot_no_more_than_1ms_late':r['first_due_minus_cpu_snapshot_ns'] >= -1_000_000,
        'offered_per_s':r['rate'], 'offered':n, 'completed':n,
        'deadline_pct':round(100*r['completed_by_cutoff']/n, 4),
        'achieved_until_deadline_per_s':round(r['completed_by_cutoff']/sec,1),
        'success_after_drain_pct':100,'completed_per_s_including_drain':round(n/max(wall,sec),1),
        'debt_at_cutoff':n-r['completed_by_cutoff'],
        'max_debt_at_second_end':max(w['debt_at_end'] for w in r['windows']),
        'post_deadline_drain_ms':round(max(0,wall-sec)*1000,3),
        'client_cpu_us_per_request':round(r['cpu_process_client_ns']/n/1000,3),
        'server_cpu_us_per_request':round(r['cpu_process_server_ticks']/r['ticks_per_second']/n*1e6,3),
        'both_cpu_us_per_request':round(r['both_cpu_ns_per_op']/1000,3),
    }
    samples = r['resources_time_from_epoch_ns_client_server']
    for name in ('Rss','Pss'):
        for ix,who in ((1,'client'),(2,'server')):
            row[f'{who}_peak_{name}_MiB'] = round(max(s[ix][name+'_KiB'] for s in samples)/1024,2)
        row[f'combined_sample_peak_{name}_MiB'] = round(max(s[1][name+'_KiB'] + s[2][name+'_KiB'] for s in samples)/1024,2)
    for phase in ('producer_late','fifo_dispatch','rtt','scheduled_completion'):
        for q in ('p95','p99','p999','max'):
            v = r['overall'][phase+'_ns'].get(q)
            row[f'{phase}_{q}_ms'] = round(v/1e6,4) if v is not None else ''
    row.update(r['server_counter_delta_before_oracle'])
    row['end_state_verified_keys'] = r['fully_checked_end_keys']
    return row


def write_table(setname):
    files = sorted((base/setname).glob('*/*.json'))
    rows = [summarize(p) for p in files]
    if rows:
        with (base/(setname + '.csv')).open('w') as fp:
            out = csv.DictWriter(fp,fieldnames=list(rows[0]))
            out.writeheader()
            out.writerows(rows)
    print(setname, len(rows), sum(r['completed'] for r in rows),
          sum(r['end_state_verified_keys'] for r in rows))

if __name__ == '__main__':
    write_table('resp_results')
    write_table('resp_curve')
