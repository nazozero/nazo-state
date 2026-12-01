from pathlib import Path
from collections import defaultdict
from statistics import median
import json

E=Path(__file__).resolve().parent/'evidence'
def data(site,name,count):
    z=list(map(json.loads,(E/f'{site}-{name}.jsonl').read_text('utf8').splitlines()))
    assert len(z)==count and all(r['site']==site for r in z),(site,name,len(z))
    return z
def group(rows,key):
    a=defaultdict(list)
    for row in rows:a[key(row)].append(row)
    return a
def line(*x):print('| '+' | '.join(map(str,x))+' |')
def table(*names):line(*names);line(*['---']*len(names))
def active(r):return sum(w['wall_ns'] for w in r['windows'])
def maintenance(r):return sum(w['wall_ns'] for w in r['rotations'])
def lifetime(r):return active(r)+maintenance(r)+r['reopen_ns']+r.get('create_ns',r.get('open_ns',0))+r.get('seed_ns',r.get('init_ns',0))
def rate(r):return sum(w['ops'] for w in r['windows'])*1e9/active(r)
def cpu(r):return sum(w['cpu_ns'] for w in r['windows'])/sum(w['ops'] for w in r['windows'])/1000
def msec(t):return t/1e6
def mib(x):return x/1048576
def interval(x):return f'{median(x):.3f} [{min(x):.3f}–{max(x):.3f}]'
def fmtmap(rr,fn):return ' / '.join(f'{median(fn(x) for x in rr[a]):.2f}' for a in ('inline','sparse','filled'))
def signature(r):return (r['frames'],r['oracle'],[(x['ops'],x['writes'],x['oracle']) for x in r['windows']])

for site,name in ((1,'XFS'),(2,'overlay')):
    print('\n## '+name+'\n')
    rows=data(site,'panel',63)
    assert all(r['errors']==0 and r['verified']==256 and r['throttled']==0 for r in rows)
    assert len({r['elf'] for r in rows})==1
    cells=group(rows,lambda r:tuple(r['case']))
    arms={case:group(rs,lambda r:r['arm']) for case,rs in cells.items()}
    for case in cells:
        for i,rs in group(cells[case],lambda r:r['rep']).items():
            assert len(rs)==3 and all(signature(r)==signature(rs[0]) for r in rs)
        for arm,rs in arms[case].items():
            assert len(rs)==3
            if arm!='inline':
                for r in rs:
                    assert r['external_frames']==r['frames'] and r['rotations'][1]['after']['generation']==3
                    assert r['rotations'][1]['after']['inode']==r['after_seed']['inode']
    print('引擎吞吐，三轮配对。资源斜线顺序 inline / sparse / filled。\n')
    table('调用者','值 B','写 %','inline op/s','sparse op/s','filled op/s','filled / inline [范围]','胜轮','含建库轮转重开','filled / sparse','CPU µs/op')
    for case,rr in sorted(arms.items()):
        x,y,z=(sorted(rr[a],key=lambda r:r['rep']) for a in ('inline','sparse','filled'))
        paired=[active(a)/active(b) for a,b in zip(x,z)]
        side=[active(a)/active(b) for a,b in zip(y,z)]
        entire=[lifetime(a)/lifetime(b) for a,b in zip(x,z)]
        line(*case[:3],*(f'{median(map(rate,r)):.0f}' for r in (x,y,z)),interval(paired),
             f'{sum(n>1 for n in paired)}/3',interval(entire),interval(side),fmtmap(rr,cpu))
    print('\n资源与相同历史重开。斜线顺序 inline / sparse / filled；单位分别见列头。\n')
    table('调用者','值 B','写 %','RSS MiB','PSS MiB','创建 ms','首次轮转 ms','复用轮转 ms','重开 ms','重开 CPU ms','最终分配 MiB','逻辑账本 KiB')
    for case,rr in sorted(arms.items()):
        ram=lambda r,label:max(w[label] for w in r['windows'])/1024
        line(*case[:3],fmtmap(rr,lambda r:ram(r,'rss_kib')),fmtmap(rr,lambda r:ram(r,'pss_kib')),
          fmtmap(rr,lambda r:msec(r['create_ns'])),
          fmtmap(rr,lambda r:msec(r['rotations'][0]['wall_ns'])),fmtmap(rr,lambda r:msec(r['rotations'][1]['wall_ns'])),
          fmtmap(rr,lambda r:msec(r['reopen_ns'])),fmtmap(rr,lambda r:msec(r['reopen_cpu_ns'])),
          fmtmap(rr,lambda r:mib(r['after_reopen']['total_bytes'])),fmtmap(rr,lambda r:r['after_reopen']['tail_bytes']/1024))
    print('\n同 inode 预写满 payload，改变账本是否推进 EOF。每笔两写，每批一次同步。\n')
    table('值 B','批大小','固定/增长吞吐 [范围]','含初始化比 [范围]','增长 / 固定 fdatasync µs/op')
    ph=group(data(site,'physical',24),lambda r:(r['bytes'],r['batch']))
    for case,rs in sorted(ph.items()):
        p=group(rs,lambda r:r['mode'])
        a,b=(sorted(p[k],key=lambda r:r['rep']) for k in ('advancing','fixed'))
        assert len(a)==len(b)==3
        line(*case,interval([x['wall_ns']/y['wall_ns'] for x,y in zip(a,b)]),
             interval([(x['setup_ns']+x['wall_ns'])/(y['setup_ns']+y['wall_ns']) for x,y in zip(a,b)]),
             ' / '.join(f'{median(r["sync_ns"]/r["n"]/1000 for r in v):.2f}' for v in (a,b)))
    print('\n四调用者 4 KiB 探针，六窗口中位数。时间包含等待和调度。\n')
    table('引擎','write B/op','pwrite B/op','fdatasync/op','写调用 µs/op','fdatasync µs/op')
    sys=group(data(site,'sysprobe',18),lambda r:r['arm'])
    for a,rows in sorted(sys.items()):
        assert len(rows)==6
        f=lambda k:median(r[k]/r['n'] for r in rows)
        line(a,f'{f("write_bytes"):.2f}',f'{f("pwrite_bytes"):.2f}',f'{f("fdatasync"):.3f}',
             f'{median((r["pwrite_ns"]+r["write_ns"])/r["n"]/1000 for r in rows):.2f}',f'{f("sync_ns")/1000:.2f}')
    tails=data(site,'tail',2)
    assert tails[0]['oracle']==tails[1]['oracle']
    assert tails[0]['writes']['n']==tails[1]['writes']['n']
    print('\n单次长轮，四调用者 4 KiB 80/20。两臂均 102,400 笔、24 次回收。\n')
    table('引擎','全程 op/s','CPU µs/op 窗口','API P95 ms','API P99 ms','API P99.9 ms','写 P99 ms','回收累计 ms','最长回收 ms')
    for r in sorted(tails,key=lambda r:r['arm']):
        a=r['all'];assert a['n']==102400
        line(r['arm'],f'{102400*1e9/lifetime(r):.0f}',f'{cpu(r):.2f}',
             *(f'{msec(a[k]):.3f}' for k in ('p95_ns','p99_ns','p999_ns')),
             f'{msec(r["writes"]["p99_ns"]):.3f}',f'{msec(maintenance(r)):.2f}',
             f'{msec(max(t["wall_ns"] for t in r["rotations"])):.2f}')
    f=data(site,'faults',24)
    assert len({(r['case'],r['arm']) for r in f})==24
    print('\n24 个注入通过（每种 split 布局 5 个追加、4 个轮转、3 个完整损坏）。')
