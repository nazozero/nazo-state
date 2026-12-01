from pathlib import Path
from statistics import median
from collections import defaultdict
import json

E=Path(__file__).resolve().parent/'evidence'

def data(site,name,n):
    rows=list(map(json.loads,(E/f'{site}-{name}.jsonl').read_text(encoding='utf8').splitlines()))
    assert len(rows)==n, (site,name,len(rows))
    assert all(r['site']==site for r in rows)
    return rows

def paired(rows,key):
    groups=defaultdict(dict)
    for r in rows:
        pair=groups[key(r)]
        assert r['arm'] not in pair
        pair[r['arm']]=r
    assert all(len(v)==2 and 'append' in v for v in groups.values())
    return groups

def table(names):
    line(*names)
    line(*['---']*len(names))

def line(*cols): print('| '+' | '.join(map(str,cols))+' |')

def steady(r): return r['first']['wall_ns']+r['second']['wall_ns']

def full(r):
    return steady(r)+sum(r[k] for k in ('create_ns','seed_ns','rotation_ns','reopen_ns'))

def foreground_cpu(r):
    return (r['first']['cpu_ns']+r['second']['cpu_ns'])/(2*r['ops_per_window'])/1000

def size_mib(value): return value/1048576

def ms(value): return value/1e6

def pp(arr): return f'{median(arr):.3f} [{min(arr):.3f}–{max(arr):.3f}]'

for site,name in ((1,'XFS'),(2,'overlay')):
    print(f'\n## {name}\n')
    rows=data(site,'panel',60)
    assert len({r['elf'] for r in rows})==1
    assert all(r['errors']==0 and r['verified']==256 for r in rows)
    assert all(r['throttled']==0 for r in rows)
    p=paired(rows,lambda r:((r['callers'],r['bytes'],r['pct_write']),r['rep']))
    cells=sorted({k for k,_ in p})
    print('真实 WAL，预留 / 追加。比值大于 1 表示预留更快。\n')
    table(['调用者','B','写 %','追加 op/s','预留 op/s','吞吐比 [范围]','胜轮','完整生命周期比 [范围]','CPU µs/op 追加 / 预留'])
    get=lambda cell:[p[cell,r] for r in range(3)]
    for cell in cells:
        v=get(cell)
        a=[s['append'] for s in v];b=[s['reserve'] for s in v]
        for x,y in zip(a,b):
            for k in 'frames','oracle':
                assert x[k]==y[k]
            for k in 'first','second':
                assert all(x[k][f]==y[k][f] for f in ('ops','writes','oracle'))
            for k in 'before_rotation','after_rotation','before_reopen','after_reopen':
                assert x[k]['wal_bytes']==y[k]['wal_bytes']
        rates=lambda a:median(2*r['ops_per_window']*1e9/steady(r) for r in a)
        s=[steady(x)/steady(y) for x,y in zip(a,b)]
        f=[full(x)/full(y) for x,y in zip(a,b)]
        line(*cell,f'{rates(a):.0f}',f'{rates(b):.0f}',pp(s),f'{sum(v>1 for v in s)}/3',pp(f),
            f'{median(map(foreground_cpu,a)):.2f} / {median(map(foreground_cpu,b)):.2f}')
    print('\n生命周期中位数，追加 / 预留。轮转以相同 checkpoint 条件运行。\n')
    table(['调用者','B','写 %','创建 ms','轮转 ms','重开 ms','运行 RSS MiB','运行 PSS MiB','轮转后已分配 MiB','轮转分配峰值近似 MiB'])
    for cell in cells:
        v=get(cell)
        def m(fn):return ' / '.join(f'{median(fn(s[x]) for s in v):.2f}' for x in ('append','reserve'))
        ram=lambda r,k:max(r[x][k] for x in ('first','second'))/1024
        line(*cell,m(lambda r:ms(r['create_ns'])),m(lambda r:ms(r['rotation_ns'])),m(lambda r:ms(r['reopen_ns'])),
            m(lambda r:ram(r,'rss_kib')),m(lambda r:ram(r,'pss_kib')),
            m(lambda r:size_mib(r['after_rotation']['allocated_bytes'])),
            m(lambda r:size_mib(r['after_rotation']['allocated_bytes']+r['before_rotation']['allocated_bytes'])))
    print('\n真实 WAL 轨迹的物理重放。无应用应答和恢复合同。\n')
    table(['调用者','B','写 %','帧','同步批','稳态预写满 / 追加吞吐比 [范围]','含初始化比 [范围]','预写 B'])
    p=paired(data(site,'replay',42),lambda r:(tuple(r['case']),r['rep']))
    for case in sorted({k for k,_ in p}):
        a=[p[case,i]['append'] for i in range(3)]
        b=[p[case,i]['prefilled'] for i in range(3)]
        for x,y in zip(a,b):
            assert (x['frames'],x['batches'],x['wal_bytes'])==(y['frames'],y['batches'],y['wal_bytes'])
        s=[x['wall_ns']/y['wall_ns'] for x,y in zip(a,b)]
        f=[(x['wall_ns']+x['init_ns'])/(y['wall_ns']+y['init_ns']) for x,y in zip(a,b)]
        line(*case[:3],a[0]['frames'],a[0]['batches'],pp(s),pp(f),b[0]['prefill_write_bytes'])
    faults=data(site,'faults',11)
    assert faults[0]['complete_corrupt'].startswith('InvalidData')
    assert faults[0]['short_recovery']=='Some(1) Some(1)'
    assert len({(r['reservation'],r['fault']) for r in faults[1:]})==10
    rotations=data(site,'rotation',9)
    assert len({(r['reservation'],r['scenario']) for r in rotations})==9
    assert all(r['recovered']=='Some(0) Some(1)' for r in rotations)
    print('\n通过 10 个追加故障、9 个轮转故障，以及一组字节相同的 EOF 对照和旧世代反例。')
