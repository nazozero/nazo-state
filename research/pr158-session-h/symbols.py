"""Only aggregate sampled IPs, never infer a caller from a retired instruction."""
import struct,sys,collections,subprocess as sp,json
from pathlib import Path
for fn in sys.argv[1:]:
    label=fn.split('-')[0]
    maps=Path(fn).with_suffix('.maps').read_text().splitlines()
    base=int(maps[0].split('-')[0],16)
    end=max(int(l.split()[0].split('-')[1],16) for l in maps if '/bin/'+label in l)
    pc=collections.Counter(x for x, in struct.iter_unpack('Q',Path(fn).read_bytes()))
    addrs=[x for x in pc if base<=x<end]
    result=sp.check_output(['llvm-symbolizer','--obj=bin/'+label,'--output-style=JSON'],input=''.join(hex(x-base)+'\n' for x in addrs),text=True).splitlines()
    assert len(result)==len(addrs)
    files,lines=collections.Counter(),collections.Counter()
    for l,a in zip(result,addrs):
        fs=json.loads(l)['Symbol']
        f=next((x for x in fs if '/h158/' in x['FileName']),fs[0])
        name=f['FileName'].split('/h158/')[-1].split('/',1)[-1].replace('crates/nazo-state-server/src/','sv/')
        files[name]+=pc[a]
        lines[name+':'+str(f['Line'])]+=pc[a]
    print(fn,'total',pc.total(),'elf',files.total())
    for cnt in [files,lines]:
        print(' '.join(f'{l}={n}' for l,n in cnt.most_common(16)))
    print(' '.join(f'{x-base:x}={pc[x]}' for x in sorted(addrs,key=pc.get,reverse=True)[:12]))
