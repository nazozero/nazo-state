"""Use the J27 SIGPROF collector in the three released J33 drivers, with live result checks."""
from collections import Counter
from pathlib import Path
import json,os,subprocess as sp,tempfile,struct,hashlib,re
os.sched_setaffinity(0,{143})
probe=Path('../parts27/libsample.so').resolve()
def one(a):
    exe=Path('../joint33/bin',a,'embedded-native').resolve()
    n,b=4,1048576
    with tempfile.TemporaryFile() as out:
        args=[str(exe),'native','mget',str(n),'64',str(b)]
        env=dict(os.environ,A_CPUS='144,146,148,150',H_PROFILE_FD=str(out.fileno()),LD_PRELOAD=str(probe))
        with sp.Popen(args,stdin=sp.PIPE,stdout=sp.PIPE,text=True,pass_fds=(out.fileno(),),env=env) as p:
            try:
                assert p.stdout.readline().strip()=='ready'
                lines=Path(f'/proc/{p.pid}/maps').read_text().splitlines()
                entries=[line.split() for line in lines if 'x' in line.split()[1] and len(line.split())>5]
                bounds=[(*[int(x,16) for x in line[0].split('-')],int(line[2],16),line[5]) for line in entries]
                lo,hi,first,s=next(e for e in bounds if e[3]==str(exe))
                start=out.tell()
                print('go',file=p.stdin,flush=True)
                ns=int(p.stdout.readline())
                end=out.tell()
                rest=p.communicate('verify\n',timeout=90)[0]
                assert p.returncode==0 and len(rest.split())==6 and ns>0
            finally:
                if p.poll() is None:p.kill()
        out.seek(start)
        hits=Counter(x[0] for x in struct.iter_unpack('<Q',out.read(end-start)))
    segments=[line.split() for line in sp.check_output(['readelf','-lW',exe],text=True).splitlines() if line.strip().startswith('LOAD') and 'E' in line.split()[6:]]
    assert len(segments)==1
    off,virt,_,size=map(lambda x:int(x,16),segments[0][1:5])
    assert first<=off and first+(hi-lo)>=off+size
    pcs=Counter({j-lo+first-off+virt:k for j,k in hits.items() if lo<=j<hi and off<=j-lo+first<off+size})
    assert len(pcs)>50
    images=Counter()
    for j,k in hits.items():
        which=next((Path(name).name for start,end,_,name in bounds if start<=j<end),'other')
        images[which]+=k
    raw=sp.check_output(['addr2line','-afCi','-e',exe],text=True,input=''.join(hex(j)+'\n' for j in pcs))
    traces=re.split(r'(?m)^0x[0-9a-f]+\n',raw)[1:]
    cats=Counter();sites=Counter()
    for (addr,count),trace in zip(pcs.items(),traces,strict=True):
        parts=trace.splitlines()
        frames=list(zip(parts[::2],parts[1::2]))
        for marker in ('lock_snapshot_shards','snapshot_value','table::compact::','read_many','with_snapshot','::mread','::mget','access::','parking_lot::','::alloc::','::drop_in_place','hash_bytes','hashbrown::','::clock::'):
            if any(marker in f for f,_ in frames):cats[marker]+=count
        name=next((p for f,p in frames if 'byte_memory/' in p or '/native/' in p),frames[0][1])
        sites[name.split('/src/')[-1].split(' ')[0].removeprefix('src/')]+=count
    print(json.dumps(dict(arm=a,work=n*b*16,elf=hashlib.sha256(exe.read_bytes()).hexdigest(),
        total=hits.total(),own=pcs.total(),categories=cats,modules=images,top=sites.most_common(26),
        offsets=pcs.most_common(16)),separators=(',',':')),flush=True)
for a in ['anchor','local','base']:one(a)
