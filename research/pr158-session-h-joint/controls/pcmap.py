"""Attribute PCs to actual mappings. SIGPROF includes resumed syscall PCs. No time inference."""
import bisect, collections, functools, json, os, struct, subprocess, sys
from pathlib import Path

@functools.cache
def dyn(path):
    ranges=[]
    for line in subprocess.check_output(['readelf','-lW',path],text=True).splitlines():
        row=line.split()
        if row[:1]==['LOAD']:
            off,vma,_,length=map(lambda x:int(x,16),row[1:5])
            ranges.append((off,off+length,vma-off))
    d={}
    for line in subprocess.check_output(['readelf','--dyn-syms','--wide',path],text=True).splitlines():
        row=line.split()
        if len(row)<8 or row[3] not in ('FUNC','IFUNC') or row[6]=='UND':continue
        vma,size=int(row[1],16),int(row[2],0)
        if size:d.setdefault(vma,(size,row[7].split('@')[0]))
    return ranges,sorted(d),d

def analyze(binary,maps,pcs,arm,op,surface):
    exe=str(binary.resolve())
    regions=[]
    for line in maps.splitlines():
        p=line.split(None,5)
        if 'x' not in p[1]:continue
        base,end=(int(x,16) for x in p[0].split('-'))
        regions.append((base,end,int(p[2],16),p[5] if len(p)>5 else '[anon]'))
    summary=collections.Counter();details=collections.Counter()
    for ip,w in pcs.items():
        row=next((row for row in regions if row[0]<=ip<row[1]),None)
        if row is None:
            summary['unknown']+=w
            continue
        start,end,off,path=row
        if path==exe:
            summary['executable']+=w
            continue
        summary[Path(path).name]+=w
        if not path.endswith('/libc.so.6'):continue
        ranges,addr,names=dyn(path)
        p=ip-start+off
        v=next((p+delta for lo,hi,delta in ranges if lo<=p<hi),-1)
        i=bisect.bisect_right(addr,v)-1
        sym=names[addr[i]][1] if i>=0 and v<addr[i]+names[addr[i]][0] else 'other'
        details[sym]+=w
    assert summary.total()==pcs.total()
    print(json.dumps(dict(arm=arm,surface=surface,op=op,samples=pcs.total(),maps=dict(summary),libc=details.most_common(20))),flush=True)

if __name__=='__main__':
    import contextlib
    root=Path.cwd()
    sys.path.insert(0,str(root))
    src=Path('cmdpc.py').read_text()
    src=src[:src.index('    addrs=')].replace("lines=[l for l in Path(f'/proc/{c.pid}/maps').read_text().splitlines()","maps=Path(f'/proc/{c.pid}/maps').read_text()\n                lines=[l for l in maps.splitlines()")
    src=src.replace('Counter(x-base','Counter(x')+'    analyze(binary,maps,pcs,arm,op,mode)\n'
    scope=dict(analyze=analyze)
    exec(compile(src,'linked profile','exec'),scope)
    for arm in sys.argv[1:]:
        if arm=='base':continue
        for mode in ('commands','request'):
            for op in ['get','set']:scope['profile'](arm,mode,op,196608)
    os.chdir('j1/tcp')
    sys.path.insert(0,os.getcwd())
    sys.modules.pop('run',None)
    from run import run,panel
    for i in [6,0,1,2]:
        op,p,n,size,_=panel[i]
        for arm in sys.argv[1:]:
            label=f'{arm}-{op}-{p}-{n}-{size}-0'
            pc,mp=Path(label+'.pc'),Path(label+'.maps')
            assert not pc.exists() and not mp.exists()
            try:
                with open(os.devnull,'w') as dev,contextlib.redirect_stdout(dev):
                    run(arm,panel[i],0,profile=True,scale=4)
                analyze(Path('bin',arm),mp.read_text(),collections.Counter(x for x, in struct.iter_unpack('Q',pc.read_bytes())),arm,op,'tcp')
            finally:
                pc.unlink(missing_ok=True)
                mp.unlink(missing_ok=True)
