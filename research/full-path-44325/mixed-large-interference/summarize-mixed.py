import json, sys, statistics as S
rows = [json.loads(line) for line in open(sys.argv[1])]
for period in sorted({r['bulk_period_ns'] for r in rows}):
    group = [r for r in rows if r['bulk_period_ns'] == period]
    pairs = [(q[0], q[1]) for i in range(6)
             if len(q := sorted([r for r in group if r['round']==i], key=lambda r:r['arm'])) == 2]
    if not pairs:
        continue
    def spread(key):
        ratios = [b[key][-1]/a[key][-1] for a,b in pairs]
        return ' '.join(f'{x:.3f}' for x in (S.median(ratios),min(ratios),max(ratios)))
    flat = [r for pair in pairs for r in pair]
    def median(key): return S.median(r[key][-1] for r in flat)/1000
    print(f'{int(1e9/period) if period else 0:4d} cycles/s {len(pairs)} pairs: '
          f'P99.9 µs sched={median("scheduled"):.1f} send={median("send"):.1f} before-send={median("presend"):.1f}; '
          f'P99.9 ratios (median min max) sched={spread("scheduled")}; send={spread("send")}')
    if period:
        print(f'     bulk P99.9 {median("bulk_scheduled")/1000:.3f} ms; offered {group[0]["cycles"]} cycles per process; '
              f'median drain {S.median(r["elapsed_ns"] for r in flat)/1e9:.3f}s; '
              f'bulk ratio {spread("bulk_scheduled")}')
