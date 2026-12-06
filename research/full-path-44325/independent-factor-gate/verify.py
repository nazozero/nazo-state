import itertools, json
from pathlib import Path

def opens(root, name):
    return [json.loads(x) for x in (root/(name+'.jsonl')).read_text().splitlines()]
def verify(rows, fields, dims):
    ordered=[tuple(r[f] for f in fields) for r in rows]
    assert len(ordered)==len(set(ordered))
    assert set(ordered)==set(itertools.product(*dims)), (fields,len(ordered))
def check(root, reduced=False):
    arms=('main-a','recovery-trim','main-b') if reduced else ('main-a','decoder','counter','integrated','main-b')
    ro_arms=arms if reduced else ('main-a','decoder','integrated','main-b')
    sizes={16384:4096} if reduced else {64:8192,16384:4096,524288:128}
    rounds=range(6)
    ro=opens(root,'reopen')
    verify(ro,('round','arm','mode','width'),(rounds,ro_arms,('write','sync'),sizes.keys()))
    for size,num in sizes.items():
        entries=[r for r in ro if r['width']==size]
        assert {r['keys'] for r in entries}=={num}
        assert len({r['wal_sha256'] for r in entries})==1
    wire=opens(root,'wire')
    verify(wire,('round','arm','op'),(rounds,arms,('GET','SETEX','INCR')))
    assert all(r['samples']==r['ops']==131072 for r in wire)
    sync=opens(root,'sync')
    verify(sync,('round','arm','width'),(rounds,arms,(64,16384)))
    assert all(r['ops']==1024 and r['reopened_keys']==4 for r in sync)
    print(root,len(ro),len(wire),len(sync),sum(r['keys'] for r in ro),sum(r['ops'] for r in wire),sum(r['ops'] for r in sync))
    if reduced:
        mixed=opens(root,'mixed')
        verify(mixed,('round','arm','period'),(rounds,arms,(0,20_000_000)))
        assert all(r['small']==100000 and r['cycles']==(125 if r['period'] else 0) for r in mixed)
        print('mixed',len(mixed),sum(r['small'] for r in mixed),sum(r['cycles'] for r in mixed))
    else:
        trim=opens(root,'shrink')
        verify(trim,('round','arm'),(rounds,('hold','trim')))
        assert all(r['post_pss_kib']<r['pre_pss_kib'] for r in trim if r['arm']=='trim')
        print('shrink',len(trim))
check(Path('.'))
check(Path('selected'),True)
