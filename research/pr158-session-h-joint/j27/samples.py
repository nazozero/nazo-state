"""Use only the actual release programs. Keep mapped virtual offsets, not PCs."""
from pathlib import Path
from collections import Counter
import json, subprocess as sp, re, struct, contextlib, sys, os
os.chdir('tcp')
sys.path.insert(0,os.getcwd())
from run import run,panel

def one(a,i,k):
    op,p,n,sz,b=panel[i]
    exe=Path('bin',a).resolve()
    name=f'{a}-{op}-{p}-{n}-{sz}-0'
    pc,maps=Path(name+'.pc'), Path(name+'.maps')
    assert not pc.exists() and not maps.exists()
    load=[]
    for l in sp.check_output(['readelf','-lW',exe],text=True).splitlines():
        z=l.split()
        if z and z[0]=='LOAD' and 'E' in z:
            off,v,_,length=[int(x,16) for x in z[1:5]]
            load.append((off,v,length))
    assert len(load)==1
    off,v,length=load[0]
    try:
        with open(os.devnull,'w') as f,contextlib.redirect_stdout(f):
            run(a,panel[i],0,profile=True,scale=k)
        mappings=[]
        for l in maps.read_text().splitlines():
            z=l.split()
            if l.endswith(str(exe)) and 'x' in z[1]:
                lo,hi=(int(x,16) for x in z[0].split('-'))
                mappings.append((lo,hi,int(z[2],16)))
        assert len(mappings)==1
        lo,hi,first=mappings[0]
        assert first<=off and hi-lo+first>=off+length
        points=Counter(x[0] for x in struct.iter_unpack('<Q',pc.read_bytes()))
        addr=Counter({v+(j-lo+first-off):hits for j,hits in points.items() if lo<=j<hi and off<=j-lo+first<off+length})
        assert len(addr)>25
        raw=sp.check_output(['addr2line','-a','-i','-f','-C','-e',exe],
            input=''.join(f'0x{x:x}\n' for x in addr),text=True)
        traces=re.split(r'(?m)^0x[0-9a-f]+\n',raw)[1:]
        assert len(traces)==len(addr)
        files,sites,functions=Counter(),Counter(),Counter()
        for (offset,w),trace in zip(addr.items(),traces):
            lines=trace.splitlines()
            frames=list(zip(lines[::2],lines[1::2]))
            function,path=next(((f,p) for f,p in frames if '/h158/' in p or p.startswith(('crates/','src/'))),frames[0])
            file,line=path.rsplit(':',1)
            file=file.partition('/h158/iqu/'+a+'/')[-1] or file
            file=file.replace('crates/nazo-state-server/src/','srv/')
            if not file.startswith(('srv/','src/','crates/')):file=file.rsplit('/',1)[-1]
            functions[function[:120]]+=w
            files[file]+=w
            sites[file+':'+line.split()[0]]+=w
        assert any(f.startswith(('srv/','src/')) for f in files),files.most_common(5)
        print(json.dumps(dict(arm=a,op=op,work=b*2560*n*k,load=load[0],mapping=[first,hi-lo],
             total=points.total(),elf=addr.total(),functions=functions.most_common(16),
             files=files.most_common(20),sites=sites.most_common(25)),separators=(',',':')),flush=True)
    finally:
        pc.unlink(missing_ok=True);maps.unlink(missing_ok=True)
for i in (0,1,2,3):
    for a in (['base','anchor'] if i%2==0 else ['anchor','base']):
        one(a,i,4)
