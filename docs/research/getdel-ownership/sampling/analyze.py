from pathlib import Path
from collections import Counter,defaultdict
import bisect,re,subprocess,sys,csv,json,hashlib
root=Path(sys.argv[1])
ts={}
sha_cache={}
def symbol(path,pc):
    if path not in ts:
        args=['nm','-n','-S','-C']
        if path.endswith('libc.so.6'): args+=['-D']
        try: s=subprocess.check_output([*args,path],text=True,stderr=subprocess.DEVNULL)
        except Exception:s=''
        table=sorted((int(a,16),int(b,16),n) for a,b,n in re.findall(r'^([a-fA-F0-9]+)\s+([a-fA-F0-9]+)\s+[tTwWiI]\s+(.+)$',s,re.M))
        ts[path]=([x[0] for x in table],table)
    keys,table=ts[path]; i=bisect.bisect_right(keys,pc)-1
    if i>=0 and pc < table[i][0]+table[i][1]:return table[i][2]
    return '<unresolved>'
def grouped(path,sym):
    if path.endswith('libc.so.6'): return 'libc/free' if 'free@@' in sym else 'libc/other-or-unresolved'
    if path.endswith('/stock'):
        if 'nazo_state::' in sym and '>::remove::' in sym:return 'Nazo/Store::remove'
        if 'adapter::Api>::apply' in sym and sym.startswith('<interfaces::adapter::Api>::apply'): return 'driver/Api::apply'
        if '::getdel' in sym or '::del' in sym:return 'Kevy/deletion'
        if sym.startswith('<kevy_map::') or 'kevy_map::' in sym: return 'Kevy/map'
        if 'kevy_' in sym: return 'Kevy/other'
        if 'nazo_state::' in sym:return 'Nazo/other'
        if sym.startswith('std::sys::backtrace::__rust_begin_short_backtrace'):return 'driver/worker'
        return 'executable/other'
    return 'other-mapping'
groups=defaultdict(Counter); pcs=defaultdict(Counter); phases=[]
for d in sorted(root.glob('v2p*')):
    if not (d/'receipt.json').is_file():continue
    info=json.loads((d/'receipt.json').read_bytes())
    rep,arm,op=d.name.split('-')
    mappings=[];base={}
    for l in (d/'maps').read_text().splitlines():
        f=l.split(maxsplit=5)
        if len(f)!=6:continue
        lo,hi=[int(x,16) for x in f[0].split('-')]; path=f[-1]
        if f[2]=='00000000':base[path]=lo
        if 'x' in f[1]:mappings.append((lo,hi,path))
    rows=list(d.glob('*.csv'));assert len(rows)==4
    totals=Counter();workers=[];points=Counter()
    for f in rows:
        raw=f.read_text().splitlines();s=raw[-1].split(',');assert s[0]=='summary' and s[2]=='0' and s[6:]==['0','0'] and int(s[5])==len(raw)-1
        workers.append({'cpu_count_ns':int(s[3]),'ip_samples':int(s[5])})
        for l in raw[:-1]:
            ip=int(l.split(',')[1],16);hits=[x for x in mappings if x[0]<=ip<x[1]];assert len(hits)==1
            lo,hi,path=hits[0];pc=ip-base[path]
            sym=symbol(path,pc)
            if path.endswith('libc.so.6') and 0xa02e0 <= pc < 0xa0530:
                # Fixed libc's .eh_frame range and direct call at free+0x17b.
                if path not in sha_cache: sha_cache[path]=hashlib.sha256(Path(path).read_bytes()).hexdigest()
                if sha_cache[path]=='cc7377e8816cefadbb4ee083f5387f67a4a883d90bc273160842a6ac075af662':
                    sym='direct free helper (fixed glibc FDE 0xa02e0..0xa0530)'
            group= 'libc/free-helper' if sym.startswith('direct free helper') else grouped(path,sym)
            points[(Path(path).name,pc)]+=1
            groups[arm,op][group]+=1;totals[group]+=1
            pcs[arm,op][(path,pc,sym)]+=1
    (top_dso,top_pc),peak_n=points.most_common(1)[0]
    key_pcs = (0x6c1d1,0x6c1d5) if arm=='nazo' else (0x100239,0x10023f)
    fixed_stock=any(path.endswith('/stock') and hashlib.sha256(Path(path).read_bytes()).hexdigest()=='980728b25af9809954fcc45d3f6627b78bf6ba4c0ef6468d7992e00e8f5bbd0b' for path in base)
    window=sum(points[('stock',pc)] for pc in key_pcs) if fixed_stock else ''
    phases.append(dict(bucket_key_window=window,top_dso=top_dso,top_pc=top_pc,rep=rep,arm=arm,op=op,period_ns=info['period_ns'],n=524288,workers=workers,top_pc_samples=peak_n,groups=totals))
for k,grp in sorted(groups.items()):
    print(k,sum(grp.values()),grp.most_common(8))
    for (p,pc,sym),c in pcs[k].most_common(8):
        print(f' {c:5d} {Path(p).name:<12} {pc:x}',sym[:130])
(root/'phases.json').write_text(json.dumps(phases,indent=2)+'\n')
(root/'top.csv').write_text('') 
with (root/'top.csv').open('w') as f:
    w=csv.writer(f,lineterminator='\n');w.writerow(['arm','op','dso','relative_pc','symbol','samples','total_samples'])
    for (arm,op),cnt in sorted(pcs.items()):
        for (p,pc,sym),n in cnt.most_common(14):w.writerow([arm,op,Path(p).name,hex(pc),sym,n,sum(cnt.values())])

with (root/'cells.csv').open('w') as f:
    w=csv.writer(f,lineterminator='\n');w.writerow(['round','arm','op','period_ns','calls','workers','task_clock_ns','samples','top_dso','top_pc','top_pc_samples','bucket_key_window','free_and_direct_helper','verified_calls','errors','lost_records'])
    for p in phases:
        w.writerow([p['rep'][3:],p['arm'],p['op'],p['period_ns'],p['n'],len(p['workers']),sum(x['cpu_count_ns'] for x in p['workers']),sum(p['groups'].values()),p['top_dso'],hex(p['top_pc']),p['top_pc_samples'],p['bucket_key_window'],p['groups']['libc/free']+p['groups']['libc/free-helper'],p['n'],0,0])
