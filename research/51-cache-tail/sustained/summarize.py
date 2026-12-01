#!/usr/bin/env python3
"""One-second windows; do not pool disjoint percentiles as latency samples."""
import json
import pathlib
import statistics
import sys

summary = []
for arg in sys.argv[1:]:
    lines = pathlib.Path(arg).read_text().splitlines()
    final = json.loads(lines.pop())
    assert final['complete'], 'truncated run'
    rows = [json.loads(l) for l in lines]
    assert len(rows) == final['cycles'] and sum(r['ops'] for r in rows) == final['ops']
    cumulative_cpu = elapsed = 0
    for i,r in enumerate(rows):
        assert r['cycle'] == i and r['ops'] > 0
        for f in ['api_ns','e2e_ns','schedule_to_entry_ns']:
            q=r[f]
            assert q['n']==r['ops'] and 0<q['p95']<=q['p99']<=q['p999']<=q['max']
        assert r['ops'] == r['base_write']+r['base_read']+r['cohort_set']+r['renew']
        m=r['maintenance']
        assert m['end_from_run_ns'] - m['start_from_run_ns'] == m['duration_ns']
        assert r['validated_expired'] == r['cohort_set'] and m['after'] == r['validated_base'] == final['final_resident']
        assert m['removed'] == m['before'] - m['after']
        cumulative_cpu+=r['window_cpu_ns']; elapsed+=r['window_wall_ns']
        assert r['cpu_since_start_ns']==cumulative_cpu and r['elapsed_ns']==elapsed
    assert cumulative_cpu<=final['cpu_ns'] and elapsed<=final['elapsed_ns']
    width=max(1,len(rows)//4)
    metrics={}
    def add(k, vals):
        metrics[k]={'min':min(vals),'max':max(vals),'median':statistics.median(vals),
                    'first_quarter_median':statistics.median(vals[:width]),
                    'last_quarter_median':statistics.median(vals[-width:])}
    for f in ['rss_kib','pss_kib','certify_ns','midpoint_witness_ns']:
        add(f,[r[f] for r in rows])
    add('cpu_per_request_ns',[r['window_cpu_ns']/r['ops'] for r in rows])
    for f in ['duration_ns','calls','before','removed','examined_or_sampled']:
        add('maintenance_'+f,[r['maintenance'][f] for r in rows])
    for h in ['api_ns','e2e_ns','schedule_to_entry_ns']:
        for q in ['p95','p99','p999','max']:
            add(h+'_'+q,[r[h][q] for r in rows])
    summary.append({'engine':rows[0]['engine'],'windows':len(rows),'ops':final['ops'],
                    'complete_wall_seconds':final['elapsed_ns']/1e9,
                    'delivered_per_second':final['ops']*1e9/final['elapsed_ns'],
                    'total_cpu_ns_per_request':final['cpu_ns']/final['ops'],
                    'base_reads':sum(r['base_read'] for r in rows),'base_writes':sum(r['base_write'] for r in rows),
                    'generational_inserts':sum(r['cohort_set'] for r in rows),
                    'generational_renewals':sum(r['renew'] for r in rows),
                    'expired_physical_maintenance':sum(r['maintenance']['removed'] for r in rows),
                    'verified_live_per_window':rows[0]['validated_base'],
                    'verified_expired_per_window':rows[0]['validated_expired'],'window_metrics':metrics})
print(json.dumps(summary,indent=2))
