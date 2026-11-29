#!/usr/bin/env python3
"""Render all accepted conditions without selecting a faster subset."""
from pathlib import Path
import json

root = Path(__file__).resolve().parents[1]
data = json.loads((root / 'results/campaign/summary.json').read_text())
plan = json.loads((root / 'PLAN.json').read_text())
lookup = {(row['condition'], row['backend'], row['pass']): row for row in data}

def fmt(row, name, scale=1, digits=3, limits=True):
    value = row[name]
    if value is None:
        return '—'
    text = f"{value['median']/scale:.{digits}f}"
    if limits:
        text += f" [{value['min']/scale:.{digits}f}, {value['max']/scale:.{digits}f}]"
    return text

out = ['# Complete fixed-work measurements', '',
       'Source: `5caadf003f938fecbd262fdb0e618f2c823fde15`. All 390 processes completed.',
       'Every value is the median of three runs; brackets are the full observed min/max, not confidence intervals.',
       'Phase throughput is completed finite-batch work through the last joined worker. It is not steady-state service capacity.',
       'Full throughput additionally includes engine construction, initialization, participant/thread preparation, warmup, validation and final Drop.',
       'CPU is process CPU during the operation phase per completed workload operation, not wall latency.',
       'RSS/PSS deltas are workers-ready minus pre-setup OS snapshots; they include harness/threads/allocator state and are not peaks.',
       'Latency is a separate process with every operation timed. P99.9 brackets remain visible; full per-quantile ranges are in summary.json.',
       'Churn write means one complete remove + insert cycle. Payload bytes describe the Vec allocation, not a 4 KiB inline record.', '']
for case in plan['conditions']:
    out += [f"## {case['name']}", '',
            f"{case['threads']} workers; {case['read_percent']}% reads; {case['keys']:,} keys; {case['bytes']:,}-byte Vec + String; {case['operation']}/{case['pattern']}.",
            f"Per worker: {case['throughput_operations']:,} throughput operations and {case['latency_operations']:,} latency operations.", '',
            '| Backend | Phase M operations/s | CPU ns/operation | Full M operations/s | Ready ΔRSS / ΔPSS KiB | Final Drop µs |',
            '|---|---:|---:|---:|---:|---:|']
    for backend in case['backends']:
        row = lookup[(case['name'], backend, 'throughput')]
        out.append('| ' + ' | '.join([backend, fmt(row,'ops_per_s',1e6),fmt(row,'phase_cpu_ns_per_op',digits=2),
                    fmt(row,'full_ops_per_s',1e6),fmt(row,'ready_rss_delta_kib',digits=0,limits=False)+' / '+fmt(row,'ready_pss_delta_kib',digits=0,limits=False),
                    fmt(row,'drop_ns',1e3)]) + ' |')
    out += ['', '| Backend | Read P95 / P99 µs | Read P99.9 µs | Write P95 / P99 µs | Write P99.9 µs | Read / write samples per run |',
            '|---|---:|---:|---:|---:|---:|']
    for backend in case['backends']:
        row = lookup[(case['name'], backend, 'latency')]
        out.append('| ' + ' | '.join([backend,
                    fmt(row,'read_p95_ns',1e3,limits=False)+' / '+fmt(row,'read_p99_ns',1e3,limits=False),fmt(row,'read_p999_ns',1e3),
                    fmt(row,'write_p95_ns',1e3,limits=False)+' / '+fmt(row,'write_p99_ns',1e3,limits=False),fmt(row,'write_p999_ns',1e3),
                    fmt(row,'read_samples',digits=0,limits=False)+' / '+fmt(row,'write_samples',digits=0,limits=False)]) + ' |')
    out.append('')
(root / 'MEASUREMENTS.md').write_text('\n'.join(out).rstrip()+'\n')
