"""Aggregate diagnostic instruction samples. No wall time or per-command cycle attribution."""
from collections import Counter
import json
from pathlib import Path
import struct
from subprocess import check_output

for path in sorted(Path('.').glob('*.pc')):
    arm,op,*_ = path.stem.split('-')
    maps=[]
    for row in path.with_suffix('.maps').read_text().splitlines():
        fields=row.split()
        lo,hi=(int(s,16) for s in fields[0].split('-'))
        name=Path(fields[-1]).name if len(fields)>5 else '?'
        maps.append((lo,hi,name))
    base=next(lo for lo,_,name in maps if name==arm)
    counts=Counter(n for n, in struct.iter_unpack('Q',path.read_bytes()))
    owners=Counter()
    body={}
    for ip,n in counts.items():
        owner=next((name for lo,hi,name in maps if lo<=ip<hi),'?')
        if owner==arm:
            body[ip-base]=n
        else:
            owners[owner]+=n
    rows=check_output(['llvm-symbolizer','--obj=bin/'+arm,'--output-style=JSON'],
        input=''.join(hex(k)+'\n' for k in body),text=True).splitlines()
    for line,n in zip(rows,body.values(),strict=True):
        frames=json.loads(line)['Symbol']
        files=[f['FileName'] for f in frames]
        name=next((s for s in files if f'/{arm}/' in s),files[0])
        label='other ELF'
        for route in ['diagnostics','client/tracking','client/pause','resp.rs','commands/metadata','session','engine.rs','lib.rs']:
            if '/crates/nazo-state-server/src/'+route in name:
                label=route
                break
        else:
            if '/src/byte_memory/' in name:
                label='byte_memory'
        owners[label]+=n
    assert owners.total()==counts.total()
    print(json.dumps(dict(arm=arm,op=op,total=counts.total(),bins=owners),sort_keys=True))
