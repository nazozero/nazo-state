"""Check receipt dimensions, matched cohorts and exact wire-size invariants."""
import csv
from pathlib import Path

root = Path(__file__).resolve().parents[1]
rows = list(csv.DictReader((root/'evidence/native.csv').open()))
panels = {(32,1):1024,(4096,1):1024,(4096,4):2048,(65536,1):256}
stages = {'write','recover','checkpoint','after'}
assert len(rows) == 6*len(panels)*4*len(stages)
idx={(int(x['round']),int(x['width']),int(x['lanes']),x['format'],x['value'],x['stage']):x for x in rows}
assert len(idx)==len(rows)
for (width,lanes),n in panels.items():
    for r in range(1,7):
        sha = set()
        for stage in stages:
            def size(form,typ):
                row=idx[r,width,lanes,form,typ,stage]
                sha.add(row['corpus_sha256'])
                assert int(row['operations'])==n and int(row['wall_ns'])>0 and int(row['cpu_ns'])>0
                if stage=='write':
                    assert int(row['write_calls'])==2*n
                    assert int(row['wchar'])+8==int(row['file_bytes'])
                return int(row['file_bytes'])
            v1=size('v1','seq'); f12=size('f12','seq')
            assert size('v1','bulk')==v1 and size('f12','bulk')==f12
            assert v1-f12==8*(n if stage in ('write','recover') else 1)
        assert len(sha)==1
print(f"{len(rows)} native process rows; 96 write cohorts; 104448 acknowledged operations; exact sizes and per-cohort entropy receipts verified")
