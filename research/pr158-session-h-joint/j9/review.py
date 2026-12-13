"""Recreate source windows, validate identity and paired work. No selection by performance."""
import collections, csv, gzip, hashlib, json, statistics, sys
from pathlib import Path

ROOT=Path(__file__).resolve().parent
MED=statistics.median
def unpack(archive,out=None):
    record=json.loads(archive.read_text(encoding='utf-8'))['original']
    paths=collections.defaultdict(list)
    if not record:return {}
    with gzip.open(archive.with_suffix('.jsonl.gz')) as g:
        for line in g:
            head,data=line.rstrip(b'\n').split(b',"data":',1)
            name=json.loads(head+b'}')['from']
            assert name in record and not Path(name).is_absolute() and '..' not in Path(name).parts
            paths[name].append(data[:-1]+b'\n')
    assert paths.keys()==record.keys()
    for name,rows in paths.items():
        data=b''.join(rows)
        assert len(rows)==record[name]['rows'] and hashlib.sha256(data).hexdigest()==record[name]['sha256'],name
        if out is not None:
            dest=out/archive.stem/name
            dest.parent.mkdir(parents=True,exist_ok=True)
            dest.write_bytes(data)
    return {k:list(map(json.loads,v)) for k,v in paths.items()}
def references(g):
    if g in ('pu5','iqu'):return 'anchor self joined/read joined/carry local/carry read/base carry/base catalog/base anchor/base joined/base'.split()
    if g in ('access','visit'):return 'joint alias batch/view joint/anchor joint/base view/anchor batch/anchor view/base batch/base anchor/base'.split()
    if g in ('burst-iqu','burst-pu5'):return 'joint alias burst/anchor joint/anchor burst/burstOff joint/jointOff burstOff/jointOff'.split()
    if g in ('age-pu5','age-iqu'):return 'anchor self stable/coarse'.split()
    if g in ('solo-iqu','solo-pu5'):return ['anchor','self']
    if g in ('local-pu5','local-iqu','sample-pu5','sample-iqu','roll-pu5','roll-iqu'):return 'anchor self local/base anchor/base'.split()
    if g in ('reuse-iqu','reuse-pu5'):return 'anchor self local/pr local/base anchor/base pr/base'.split()
    if g=='retire-iqu':return 'anchor self local/pr anchor/pr'.split()
    if g=='mget-iqu':return 'anchor self rank/pr decode/pr decode/release release/pr release/main pr/main'.split()
    if g=='owner-pu5':return 'anchor self local/same anchor/prior same/anchor local/prior'.split()
    if g in ('inline-iqu','slice-iqu','binding-pu5','binding-iqu','totals-pu5','totals-iqu'):return ['anchor','self']
    if g in ('native-pu5','native-iqu'):return 'base self local/pr roll/pr reuse/pr local/reuse'.split()
    if g=='arg-iqu':return 'anchor self first/base anchor/base'.split()
    if g in ('heap-pu5','heap-iqu'):return 'anchor self local/pr local/prior anchor/prior anchor/pr'.split()
    if g=='string-iqu':return 'anchor self local/pr local/base anchor/base pr/base'.split()
    if g=='lookup-iqu':return 'local self away/near book/near first/near away/base book/base first/base away/anchor book/anchor first/anchor local/base'.split()
    if g=='fields-iqu':return 'local self side/front near/front side/base near/base side/anchor near/anchor local/base'.split()
    if g=='owner-iqu':return 'local self front/back front/base back/base front/anchor back/anchor local/base'.split()
    if g=='cost-iqu':return 'local self slim/orig skip/slim bare/skip local/base slim/base skip/base bare/base'.split()
    if g=='scan-pu5':return 'exact repeat scan/gap'.split()
    if g=='parts-iqu':return 'full twin both/plain both/still anchor/base full/anchor'.split()
    if g=='clock23':return 'burst alias stamp/owner burst/burstOff stamp/stampOff stampOff/burstOff'.split()
    if g=='fold':return 'joint alias split/anchor joint/anchor'.split()
    if g=='layers':return 'anchor self both/span both/hint span/base hint/base both/base anchor/base'.split()
    if g=='relay':return 'joint alias relay/seam joint/anchor joint/base seam/anchor relay/anchor relay/base seam/base anchor/base'.split()
    if g=='track':return 'exact repeat sumlast/sum sumlast/last slot/last slot/gap exact/base sum/base last/base sumlast/base slot/base'.split()
    if g=='usage':return 'exact repeat gap/pulse hint/pulse both/gap both/hint both/pulse exact/base both/base'.split()
    if g=='line':return 'anchor self joint/joined joint/read joint/base anchor/base'.split()
    if g=='frame':
        return ('anchor self read/base joined/read row/order row/read joint/joined joint/row inner/joint '
                'probe/read order/base joint/base inner/base anchor/base').split()
    if g=='frame/by-order':return 'anchor_near anchor_same order_spread/anchor_spread'.split()
    if g.startswith('frame/'):
        source=g.split('/')[1]
        return [source+'_near',source+'_same']
    if g=='r1':return 'fixed self head/base leaf/head leaf/base fixed/base fixed/head fixed/prior'.split()
    if g=='p/nat':return 'hbase same8 head/base hbase/base fold/base'.split()
    if g=='p/read':return ['leaf','self']
    if g.startswith('q/'):return 'all dup noHist/noCPU noStats/noHist noProbe/noStats noScope/noProbe'.split()
    if g=='q':return ['fixed','self']
    if g=='a':return 'exact self bound/borrow bound/threaded threaded/base borrow/base bound/base actual/base exact/base'.split()
    if g=='x/live':return 'exact repeat skipped/charge skipped/base merged/base pulse/base exact/base'.split()
    if g=='y/panel':return 'exact repeat exact/base narrow/base debit/base'.split()
    if g=='z/placement':return 'exact repeat gap/pulse hint/pulse both/gap both/hint'.split()
    if g=='m':return 'anchor self combine/read combine/catalog combine/base catalog/base read/base anchor/base'.split()
    raise ValueError(g)
def measures(panel,rows):
    groups=collections.defaultdict(dict)
    for v in rows:
        name=v['arm'].removesuffix('-builtin')
        if panel=='watch':
            w,n,t,ops=(v[k] for k in ('writers','readers','pause_us','ops'))
            assert v['bad_keys']==v['bad_bytes']==0 and v['ns']>0
            key=('ledger','observe',1,w,n,ops,t,ops*max(w,1))
            if w:v['qps']=w*ops*1e9/v['ns']
            else:v['usage_ns']=v['ns']/ops
        else:
            if 'batch64' in v:
                v['p50'],v['p95'],v['p99'],v['p999']=v['batch64']
            if 'Pss' in v:v.update(pss=v['Pss'],rss=v['Rss'])
            if 'initial' in v:assert v['final']-v['initial']==v['work']
            s=v.get('surface',v.get('layer','tcp'))
            if panel=='cadence':
                assert v['work']==v['batches']*v['burst']*v['n']
                v.update(p=v['burst'],threshold=v['gap_us'])
            key=(s,v['op'],v.get('p',64 if 'layer' in v else 16),v['n'],v.get('size',0),v.get('keys',0),v.get('threshold','-'),v['work'])
            assert abs(v['qps']-v['work']*1e9/v['ns'])<1.01 and v['p99']>=v['p50']>0 and v['cpu']>0
            for k in ('server','client'):
                d=v.get(k+'_sched')
                if d:v[k+'_wait_per_op']=d['wait_ns']/v['work']
            if 'runqueue_ns' in v:v['server_wait_per_op']=v['runqueue_ns']/v['work']
        cell=groups[key]
        assert (name,v['r']) not in cell
        cell[name,v['r']]=v
    return groups
def pair(g,panel,key,cell):
    ref,copy,*extras=references(g)
    arms={a for a,_ in cell}
    assert ref in arms and copy in arms,(g,panel,key,arms)
    assert set(cell)=={(a,i) for a in arms for i in range(6)}
    comparisons=[(a,ref) for a in sorted(arms) if a!=ref]
    comparisons += [tuple(r.split('/')) for r in extras if set(r.split('/'))<=arms]
    metrics='qps cpu cli pss anon rss p50 p95 p99 p999 cpu_incl qps_incl usage_ns allocated server_wait_per_op client_wait_per_op'.split()
    for f in metrics:
        if f not in cell[ref,0]:continue
        vs={a:[cell[a,i][f] for i in range(6)] for a in arms}
        if min(vs[ref])<=0:continue
        def delta(a,b):
            return [100*(u/v-1) for u,v in zip(vs[a],vs[b])]
        noise=MED(map(abs,delta(copy,ref)))
        for a,b in comparisons:
            if min(vs[b])<=0:continue
            diff=delta(a,b)
            # A/A is always local to this panel's reference ELF. Other pairs have no direct A/A.
            adverse=sum(d<0 if f in ('qps','qps_incl') else d>0 for d in diff)
            signal=adverse>=5 and abs(MED(diff))>max(5,noise)
            yield (g,panel,*key,a,b,f,MED(vs[b]),MED(vs[a]),*diff,MED(diff),MED(map(abs,diff)),sum(x>0 for x in diff),noise,int(signal))
def run(raw,dest):
    dest.mkdir(parents=True,exist_ok=True)
    with (dest/'pairs.csv').open('w',newline='',encoding='utf-8') as outf:
        writer=csv.writer(outf)
        writer.writerow('group panel surface op batch n bytes_or_readers keys_or_ops threshold_or_pause work candidate reference metric baseline actual r1 r2 r3 r4 r5 r6 paired_pct absdev positive aa_absdev screen'.split())
        for f in sorted(raw.glob('*.json')):
            checked=unpack(f,dest/'original')
            timed=0
            for name,rows in checked.items():
                panel=Path(name).stem
                if panel not in ('watch','screen','short','large','service','slow','long','read','positions','budget','cadence','observed'):continue
                g=(Path(f.stem)/Path(name).parent).as_posix()
                for key,cell in sorted(measures(panel,rows).items()):
                    timed+=len(cell)
                    tests=[(g,cell)]
                    if panel=='positions':
                        tests=[(g+'/'+a,{k:v for k,v in cell.items() if k[0].startswith(a+'_')}) for a in ('anchor','order')]
                        tests.append((g+'/by-order',cell))
                    for study,values in tests:
                        for r in pair(study,panel,key,values):
                            writer.writerow([round(i,6) if isinstance(i,float) else i for i in r])
            print(f.stem, 'verified',sum(map(len,checked.values())),'timed',timed)
if __name__=='__main__':
    run(Path(sys.argv[2]) if len(sys.argv)>2 else ROOT/'raw',Path(sys.argv[1]))
