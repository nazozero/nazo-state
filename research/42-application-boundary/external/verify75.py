"""Verify external C's pinned #75 evidence/f42-rep.csv, without running the engine."""
import csv
import hashlib
import sys
from collections import Counter
from pathlib import Path
from statistics import median

p = Path(sys.argv[1])
assert hashlib.sha256(p.read_bytes()).hexdigest() == '70cb911fed65bfefb325702f6545c07ffc879e2d6b94bd52747a4124642ec378'
with p.open() as stream:
    rows = list(csv.DictReader(stream))
index = {}
for r in rows:
    f, rep, e, w, k, n, a, h = (r[c] for c in ('family','rep','engine','work','keys','operations','path','history'))
    key = (f,int(rep),e,w,int(k),int(n),a,h)
    assert key not in index
    assert r['elf_sha256'] == '62ff70d1363498fc59882e520da369d66cf26ee26379166b2142d4a491312885'
    assert r['workers'] == '254,256,258,260' and r['aux'] == '253'
    assert r['errors'] == '0' and r['oracle_keys'] == k and r['checked_calls'] == n
    assert int(r['seed']) == 0xc0421700+int(rep) and r['sample_every'] == '0'
    assert sum(map(int,r['workers_cpu_ns'].split('/'))) == int(r['worker_cpu_ns'])
    assert max(map(int,r['workers_wall_ns'].split('/'))) == int(r['wall_ns'])
    index[key] = r
counts = Counter(r['family'] for r in rows)
assert counts == {'dispatch':96,'history':144}
print('rows',dict(counts))
def stats(pairs, field, invert=False):
    vals = [(int(b[field])/int(a[field]) if invert else int(a[field])/int(b[field])) for a,b in pairs]
    wins = sum(v>1 if invert else v<1 for v in vals)
    return f'{median(vals):.3f} [{min(vals):.3f},{max(vals):.3f}] {wins}/{len(vals)}'

for w in ('read','mix20'):
    for n in (131072,6400000):
        for a in ('generic','single'):
            pair = [(index['dispatch',r,'nazo',w,65536,n,a,'none'],index['dispatch',r,'kevy',w,65536,n,a,'none']) for r in range(6)]
            print(w,n,a,'throughput N/K',stats(pair,'wall_ns',True),'worker CPU N/K',stats(pair,'worker_cpu_ns'))
for w in ('read','mix20'):
    for k in (8192,65536):
        def row(r,e,h):
            return index['history',r,e,w,k,131072,'single',h]
        for h in ('none','target','other'):
            p = [(row(r,'nazo',h),row(r,'kevy',h)) for r in range(6)]
            print(w,k,h,'throughput N/K',stats(p,'wall_ns',True),'worker CPU N/K',stats(p,'worker_cpu_ns'))
        for other in ('none','other'):
            p = [(row(r,'nazo','target'),row(r,'nazo',other)) for r in range(6)]
            print(w,k,'Nazo target/'+other,'worker CPU',stats(p,'worker_cpu_ns'),'whole case CPU',stats(p,'case_cpu_ns'))
