#!/usr/bin/env python3
"""No exclusion: absolute medians and per-pair statistics remain distinct."""
import csv
import itertools
import json
from pathlib import Path
import statistics as st

root = Path(__file__).resolve().parent
rows = [json.loads(line) for p in sorted((root/'evidence').glob('*-pairs.jsonl'))
        for line in p.read_text().splitlines()]
assert len(rows) == 184
expected_elf = {'baseline': 'd4299e41464a1d78573c7a74c1a18235603ee4ca0e5bb851bc63c21c7691bfbd',
                'candidate': 'e24a6af3548485cc56228511426a8438b55a6b035727a984c185419729aa2fd9'}
assert {p:sum(r['panel']==p for r in rows) for p in ['a','b','c']} == {'a':24,'b':148,'c':12}
for r in rows:
    assert r['elf_sha256'] == expected_elf[r['variant']]
    assert r['seed'] == 37001+r['round']
    assert r['driver_sha256'] == 'a12e88de5f47e0ef69d10ec4912f88518361a8330f70e3228199de83bb984776'
fields = ['throughput_ops_s', 'cpu_ns_op', 'process_cpu_ns_op', 'process_wall_ns',
          'rss_kib', 'pss_kib', 'process_maxrss_kib', 'p95_ns', 'p99_ns', 'p999_ns',
          'barrier_ns', 'checkpoint_ns', 'checkpoint_max_ns', 'reopen_ns', 'drop_ns',
          'wal_bytes', 'wal_peak_bytes', 'allocated_disk_bytes', 'allocations_op',
          'allocated_bytes_op', 'process_inblock', 'process_oublock', 'process_nvcsw',
          'process_nivcsw', 'process_minflt', 'process_majflt']
for r in rows:
    r['throughput_ops_s'] = r['ops']*1e9/r['elapsed_ns']
    r['cpu_ns_op'] = r['cpu_ns']/r['ops']
    r['process_cpu_ns_op'] = r['process_cpu_ns']/r['ops']
    r['allocations_op'] = r['allocations']/r['ops']
    r['allocated_bytes_op'] = r['allocated_bytes']/r['ops']
groups = {}
for r in rows:
    groups.setdefault((r['panel'], r['case']), []).append(r)
results, flat = [], []
for (panel, case), rs in sorted(groups.items()):
    first = rs[0]
    keys = ['mode','work','pass','callers','bytes','ops','cycles','maintenance']
    info = {k:first[k] for k in keys}
    info.update(panel=panel, case=case)
    pairs = {}
    for r in rs:
        assert all(r[k] == info[k] for k in keys)
        assert r['variant'] not in pairs.setdefault(r['round'], {})
        pairs[r['round']][r['variant']] = r
    assert all(set(p) == {'baseline','candidate'} for p in pairs.values())
    assert sorted(pairs) == list(range(2 if info['pass']=='alloc' else 6))
    for i, r in enumerate(rs):
        expected_order = ['baseline','candidate'] if (r['round']+case)%2 == 0 else ['candidate','baseline']
        assert r['variant'] == expected_order[i%2]
    metrics = {}
    for f in fields:
        aa = [p['baseline'][f] for p in pairs.values()]
        bb = [p['candidate'][f] for p in pairs.values()]
        ratios = [b/a if a else None for a,b in zip(aa,bb)]
        nonzero = [v for v in ratios if v is not None]
        if not nonzero:
            continue
        qualified = not (f == 'p999_ns' and min(r['samples'] for r in rs) < 100000)
        if f in ['p95_ns','p99_ns']:
            qualified = min(r['samples'] for r in rs) >= (200 if f == 'p95_ns' else 1000)
        stat = dict(baseline=st.median(aa), candidate=st.median(bb),
                    paired_median=st.median(nonzero), low=min(nonzero), high=max(nonzero),
                    favorable=sum(b>a if f=='throughput_ops_s' else b<a for a,b in zip(aa,bb)),
                    pairs=len(pairs), qualified=qualified, ratios=ratios,
                    baseline_rounds=aa, candidate_rounds=bb)
        metrics[f] = stat
        flat.append(dict(**info, metric=f, **{k:v for k,v in stat.items() if not isinstance(v,list)}))
    results.append(dict(**info, metrics=metrics))
(root/'PAIRS.json').write_text(json.dumps(results,indent=2)+'\n')
with (root/'TABLES.csv').open('w',newline='') as out:
    w=csv.DictWriter(out,fieldnames=list(flat[0]));w.writeheader();w.writerows(flat)
lines = ['# New ELF measured values', '',
         'Absolute arm medians; API work CPU vs complete child lifetime CPU are distinct. Latency comes from separate timed processes. All raw rows retained.', '',
         '|Host/case|Pass|Base → new op/s|Base → new work CPU ns/op|Base → new lifetime CPU ns/work-op|Throughput paired median [range], wins|CPU paired median|',
         '|---|---|---:|---:|---:|---:|---:|']
for g in results:
    m=g['metrics']; t=m['throughput_ops_s']; c=m['cpu_ns_op']; f=m['process_cpu_ns_op']
    label=f"{g['panel'].upper()} {g['mode']} {g['bytes']}B/{g['callers']} {g['work']}" + (' maintenance' if g['maintenance'] else '')
    lines.append(f"|{label}|{g['pass']}|{t['baseline']:,.0f} → {t['candidate']:,.0f}|{c['baseline']:,.1f} → {c['candidate']:,.1f}|{f['baseline']:,.1f} → {f['candidate']:,.1f}|{t['paired_median']:.3f} [{t['low']:.3f}, {t['high']:.3f}], {t['favorable']}/{t['pairs']}|{c['paired_median']:.3f}|")
lines += ['', '## Resource and tail absolute medians', '',
          '|Host/case|Pass|RSS KiB base → new|PSS KiB base → new|P95 µs base → new|P99 µs base → new|P99.9 µs base → new|',
          '|---|---|---:|---:|---:|---:|---:|']
for g in results:
    def cell(name, scale=1):
        s=g['metrics'].get(name)
        if not s:return '—'
        return f"{s['baseline']/scale:,.3f} → {s['candidate']/scale:,.3f}" + ('' if s['qualified'] else ' (unqualified)')
    lines.append(f"|{g['panel'].upper()} {g['mode']} {g['bytes']}B/{g['callers']}"+(' maintenance' if g['maintenance'] else '')+f"|{g['pass']}|{cell('rss_kib')}|{cell('pss_kib')}|{cell('p95_ns',1000)}|{cell('p99_ns',1000)}|{cell('p999_ns',1000)}|")
(root/'TABLES.md').write_text('\n'.join(lines)+'\n')
print('processes',len(rows),'pairs',sum(len(g)//2 for g in groups.values()))
for g in results:
    if g['pass']=='alloc':continue
    m=g['metrics']
    print(g['panel'],g['mode'],g['bytes'],g['callers'],g['pass'],g['maintenance'],
          {k:round(m[k]['paired_median'],3) for k in ['throughput_ops_s','cpu_ns_op','process_cpu_ns_op','reopen_ns','p99_ns','p999_ns'] if k in m})
