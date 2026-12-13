"""Map real process PSS and qualified samples on x86-64. No timer results from this driver."""
import collections,contextlib,io,json,os,re,struct,subprocess,sys
from pathlib import Path
from collections import Counter
def mapping(pid,stage):
    exe=Path(f'/proc/{pid}/exe').resolve()
    total=memory(pid)
    m=Counter()
    for line in Path(f'/proc/{pid}/smaps').read_text().splitlines():
        if re.match(r'^[0-9a-f]+-[0-9a-f]+ ',line):
            part=line.split(maxsplit=5)
            name=part[5] if len(part)>5 else ''
            if name==str(exe):
                bucket='exe_'+part[1]
            elif name.startswith('/'):
                bucket='files_other'
            else:
                bucket='private_or_special'
        elif line.startswith('Pss:'):
            m[bucket]+=int(line.split()[1])
    placed[stage]={'rollup':total,'pss_by_map':dict(m),'rounding_and_drift':total['Pss']-m.total()}
drv=Path('run.py').read_text().split("if __name__=='__main__':")[0]
for old,new in [
    ('if setup:setup(addr,ctx)',"if not profile: mapping(s.pid,'listening')"),
    ('before=memory(s.pid)',"before=memory(s.pid)\n                if not profile: mapping(s.pid,'warmed')"),
    ('end=memory(s.pid)',"end=memory(s.pid)\n                if not profile: mapping(s.pid,'completed')\n                else: span.append(os.fstat(fd).st_size)")
]:
    assert drv.count(old)==1
    drv=drv.replace(old,new)
exec(drv)
def profile(arm,site):
    op,p,n,size,blocks=panel[site]
    tag=f'{arm}-{op}-{p}-{n}-{size}-0'
    pc,maps=Path(tag+'.pc'),Path(tag+'.maps')
    assert not (pc.exists() or maps.exists())
    span.clear()
    try:
        with contextlib.redirect_stdout(io.StringIO()) as out:
            run(arm,panel[site],0,profile=True)
        work=json.loads(out.getvalue())['work']
        executable=Path('bin',arm).resolve()
        regions=[]
        for line in maps.read_text().splitlines():
            parts=line.split(maxsplit=5)
            if 'x' not in parts[1]: continue
            lo,hi=[int(v,16) for v in parts[0].split('-')]
            regions.append((lo,hi,int(parts[2],16),parts[5] if len(parts)>5 else '?'))
        code=[s.split() for s in sp.check_output(['readelf','-lW',str(executable)],text=True).splitlines() if 'LOAD ' in s and ' R E ' in s]
        assert len(code)==1
        offset,virtual=[int(s,16) for s in code[0][1:3]]
        assert virtual%4096==offset%4096
        which=Counter()
        pcs=Counter()
        assert len(span)==1 and span[0] and span[0]%8==0
        data=pc.read_bytes()[:span[0]]
        for address, in struct.iter_unpack('Q',data):
            for lo,hi,off,name in regions:
                if lo<=address<hi:
                    if name==str(executable):
                        ip=address-lo+off+virtual-offset
                        assert virtual<=ip<virtual+int(code[0][4],16)
                        pcs[ip]+=1
                    which[Path(name).name]+=1
                    break
            else: which['other']+=1
        assert which.total()==len(data)//8 and pcs
        return {'arm':arm,'op':op,'work':work,'samples':which.total(),'modules':dict(which),'vaddr_offset':virtual-offset},pcs
    finally:
        for f in (pc,maps):f.unlink(missing_ok=True)
def source(binary,points):
    text=sp.check_output(['addr2line','-aife',str(binary)],input=''.join(hex(x)+'\n' for x in points),text=True)
    result={}
    for s in text.splitlines():
        if re.fullmatch(r'0x[0-9a-f]+',s):
            ip=int(s,16);result[ip]=[];continue
        if '/' not in s or not re.search(':[0-9?]',s):continue
        where=s.partition(' (discriminator')[0]
        for sub,label in (('/crates/nazo-state-server/src/','srv/'),('/crates/nazo-native-io/src/','io/'),('/src/byte_memory/','byte/')):
            if sub in where:
                result[ip].append(label+where.split(sub,1)[1]);break
        else:
            if '/h158/' in where and '/src/' in where and 'registry/src/' not in where and '/rustup/' not in where:
                result[ip].append('src/'+where.split('/src/',1)[1])
    assert set(result)==set(points)
    return {k:(rows[0] if rows else 'unmapped') for k,rows in result.items()}
def show(v):print(json.dumps(v,separators=(',',':')),flush=True)
placed={};span=[]
for a in sys.argv[1:]:
    # PSS without a profiler, then separate CPU sampling processes.
    for i in (0,1,2,3):
        placed.clear()
        with contextlib.redirect_stdout(io.StringIO()) as out:
            run(a,(*panel[i][:4],4),0)
        row=json.loads(out.getvalue())
        show({'arm':a,'op':row['op'],'work':row['work'],'maps':placed})
    runs=[profile(a,i) for i in (6,0,1,2,3)]
    points=sorted(set().union(*(set(x) for _,x in runs)))
    src=source(Path('bin',a).resolve(),points)
    for row,pcs in runs:
        sites=Counter(); files=Counter()
        for point,n in pcs.items():
            where=src[point]
            sites[where]+=n
            files[where.split(':')[0]]+=n
        row.update(elf=pcs.total(),sources=files.most_common(24),sites=sites.most_common(18))
        show(row)
