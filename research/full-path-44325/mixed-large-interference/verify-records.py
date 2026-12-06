import json
from pathlib import Path
from statistics import median
for label, variants in [('aa', ('base', 'base')), ('ab', ('base', 'bounded'))]:
    rows = [json.loads(x) for x in Path(f'mixed-{label}.jsonl').read_text().splitlines()]
    keys = {(p, r, a) for p in (0, 20_000_000, 5_000_000, 1_250_000) for r in range(6) for a in range(2)}
    assert len(rows) == len(keys) == 48
    by_key = {(r['bulk_period_ns'], r['round'], r['arm']):r for r in rows}
    assert by_key.keys() == keys
    for (period, r, a), item in by_key.items():
        assert item['small'] == 100_000
        assert item['cycles'] == (2_500_000_000 // period if period else 0)
        assert item['binary'] == variants[a]
        assert item['elapsed_ns'] >= item['small_ns'] > 0
        for m in ['scheduled','send','presend']:
            assert 0 <= item[m][0] <= item[m][1] <= item[m][2] <= item[m][3]
    print(label, sum(r['small'] for r in rows), sum(r['cycles'] for r in rows))
    for p in (0, 20_000_000, 5_000_000, 1_250_000):
        pairs = [(by_key[p,r,0],by_key[p,r,1]) for r in range(6)]
        def ratio(name, tail=False):
            return [(b[name][-1] if tail else b[name])/(a[name][-1] if tail else a[name]) for a,b in pairs]
        vals = ratio('scheduled', True)
        print(f'{p:>9} small scheduled p99.9: {median(vals):.3f}× [{min(vals):.3f}, {max(vals):.3f}]'
              f'; improved {sum(x < 1 for x in vals)}/6; CPU {median(ratio("server_cpu_ticks")):.3f}×'
              f'; drain time {median(ratio("elapsed_ns")):.3f}×')
