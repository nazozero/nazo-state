"""Linux x86_64 only, unmodified release ELF. Discard transient PCs and maps."""
import collections
import contextlib
import json
import os
from pathlib import Path
import struct
import subprocess
import sys

os.chdir('tcp')
sys.path.insert(0, os.getcwd())
from run import panel, run

def profile(arm, index, scale):
    op,p,n,size,_=panel[index]
    name=f'{arm}-{op}-{p}-{n}-{size}-0'
    pc,maps=Path(name+'.pc'),Path(name+'.maps')
    assert not pc.exists() and not maps.exists()
    binary=Path('bin',arm).resolve()
    try:
        with open(os.devnull,'w') as dev, contextlib.redirect_stdout(dev):
            run(arm,panel[index],0,profile=True,scale=scale)
        regions=[line.split()[0] for line in maps.read_text().splitlines() if line.endswith(str(binary))]
        start=min(int(t.split('-')[0],16) for t in regions)
        end=max(int(t.split('-')[1],16) for t in regions)
        counts=collections.Counter(ip[0] for ip in struct.iter_unpack('Q',pc.read_bytes()))
        addrs=[ip for ip in counts if start<=ip<end]
        res=subprocess.check_output(['llvm-symbolizer','--obj='+str(binary),'--output-style=JSON'],
                 input=''.join(f'{hex(x-start)}\n' for x in addrs),text=True).splitlines()
        assert len(res)==len(addrs)
        functions,sites,files=collections.Counter(),collections.Counter(),collections.Counter()
        for ip,line in zip(addrs,res):
            syms=json.loads(line)['Symbol']
            sym=next((v for v in syms if '/h158/' in v['FileName']),syms[0])
            path=sym['FileName'].split('/h158/emb/')[-1].removeprefix(arm+'/').replace('crates/nazo-state-server/src/','srv/')
            if not path.startswith(('src/','srv/')):path=path.split('/')[-1]
            weight=counts[ip]
            sites[path+':'+str(sym['Line'])]+=weight
            files[path]+=weight
            functions[sym['FunctionName'].split('::h')[0][:100]]+=weight
        print(json.dumps(dict(arm=arm,op=op,work=panel[index][-1]*2560*n*scale,
              total=counts.total(),elf=files.total(),files=files.most_common(25),
              sites=sites.most_common(25),functions=functions.most_common(15),
              offsets=[(hex(ip-start),counts[ip]) for ip in sorted(addrs,key=counts.get,reverse=True)[:8]])),flush=True)
    finally:
        pc.unlink(missing_ok=True)
        maps.unlink(missing_ok=True)
for i,scale in ((0,6),(1,6),(2,6),(3,6),(6,5)):
    for arm in sys.argv[1:]: profile(arm,i,scale)
