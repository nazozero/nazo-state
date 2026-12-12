import json,sys,collections
from statistics import median as med
for f in sys.argv[1:]:
    d=collections.defaultdict(dict)
    for line in open(f):
        j=json.loads(line)
        k=(j.get('layer','wire'),j['op'],j['n'],j.get('p',64),j.get('size',64))
        a=d[k].setdefault(j['arm'],{})
        assert j['r'] not in a
        a[j['r']]=j
    print(f, 'absolute medians: ops/s CPU_ns/op batch-p99_us PSS_KiB ; paired changes vs first arm')
    for k,m in sorted(d.items()):
        ref=next(iter(m.values()))
        for a,data in m.items():
            cols=['qps','cpu','p99' if k[0]=='wire' else 'p99max64','pss']
            def vals(rows,col):
                return [r[col] for r in rows.values()]
            absolute=[med(vals(data,c)) / (1000 if c.startswith('p99') else 1) for c in cols]
            pct=[100*(med(data[i][c]/ref[i][c] for i in ref)-1) for c in cols] if ref.keys()==data.keys() else []
            print(*k,a,len(data),' '.join(f'{x:.2f}' for x in absolute),' '.join(f'{x:+.2f}%' for x in pct))
