from pathlib import Path
from statistics import median
from collections import defaultdict
import json

E=Path(__file__).resolve().parent/'evidence'
def read(site,name,n):
    a=[json.loads(s) for s in (E/f'{site}-{name}.jsonl').read_text('utf8').splitlines()]
    assert len(a)==n and all(r['site']==site for r in a)
    return a
def group(a,k):
    d=defaultdict(list)
    for r in a:d[k(r)].append(r)
    return d
def keys(r):return r['first'],r['second']
def active(r):return sum(a['wall'] for a in keys(r))
def wall(r):return active(r)+r['open_ns']+r['gc_ns']+r['reopen_ns']
def rate(r,f=active):return 3072e9/f(r)
def cpu(r):return sum(a['cpu'] for a in keys(r))/3072/1000
def memory(r,k):return max(a[k] for a in keys(r))/1024
def interval(y):
    xs=list(y)
    return f'{median(xs):.3f} [{min(xs):.3f}–{max(xs):.3f}]'
def m(y):return f'{median(y):.2f}'
def line(*x):print('| '+' | '.join(map(str,x))+' |')
def table(*x):line(*x);line(*['---']*len(x))

for site,name in ((1,'XFS'),(2,'overlay')):
    print(f'\n## {name}\n')
    p=read(site,'panel',45)
    assert len({r['elf'] for r in p})==1
    assert all(r['verified']==4 and sum(w['n'] for w in keys(r))==3072 for r in p)
    d=group(p,lambda r:(r['kind'],r['size'],r['mode'],r['lanes']))
    print('四调用者、两窗口。stock 是公开引擎对照，raw 是只接受字节的同步机制。各臂 3 轮。')
    print(f'观测到节流的样本 {sum(r["throttled"]>0 for r in p)} 个。\\n'.replace('\\n','\n'))
    table('层级','值 B','模式','raw 通道','窗口 op/s','全程 op/s','CPU µs/op','RSS / PSS MiB','窗口 P99 ms','创建/回收/重开 ms','结束实际分配 MiB')
    for k,a in sorted(d.items()):
        assert len(a)==3
        fi=lambda name:m(r[name]/1e6 for r in a)
        kind,n,mode,lanes=k
        line(kind,n,mode,lanes if kind=="raw" else "·",f'{median(map(rate,a)):.0f}',f'{median(rate(r,wall) for r in a):.0f}',m(map(cpu,a)),
            ' / '.join(m(memory(r,v) for r in a) for v in ('rss_kib','pss_kib')),m(w['p99']/1e6 for r in a for w in keys(r)),
            '/'.join(map(fi,('open_ns','gc_ns','reopen_ns'))),m(r['end'][1]/2**20 for r in a))
    print('\n保持向量与帧不变，单一同步写 / 分离同步。\n')
    table('值 B','通道','RWF_DSYNC / pwritev2+fdatasync [范围]','胜轮')
    for s,l in ((64,1),(64,2),(4096,1),(4096,2),(4096,4)):
        x=sorted(d['raw',s,'vector',l],key=lambda r:r['rep'])
        y=sorted(d['raw',s,'dsync',l],key=lambda r:r['rep'])
        ratio=[active(a)/active(b) for a,b in zip(x,y)]
        line(s,l,interval(ratio),f'{sum(r>1 for r in ratio)}/3')
    c=read(site,'coexist',21)
    assert all(r['verified']==8 for r in c)
    print(f'\n8 调用者带探针，4 KiB。同进程上限 {max(r["throttled"] for r in c)} 次节流事件。探针扰动后吞吐只用于该分组。\n')
    table('模式','通道','窗口 op/s 中位 [范围]','帧/成功同步调用','同步等待总时长/墙钟','最大同时调用')
    for k,v in sorted(group(c,lambda r:(r['mode'],r['lanes'])).items()):
        o=[round(rate(r)) for r in v]
        z=[(r,q,key) for r in v for q,key in zip(r['io'],('first','second'))]
        line(*k,f'{median(o):.0f} [{min(o)}–{max(o)}]',
             m(1536/(q['separate']+q['fused']) for r,q,_ in z),
             m(q['io_ns']/r[key]['wall'] for r,q,key in z),max(q['max_inflight'] for _,q,_ in z))
    print('\n4 调用者校核探针，4 KiB。\n')
    table('模式','通道','帧/同步调用','同步等待总时长/墙钟','最大同时调用')
    for k,v in sorted(group(read(site,'probe',20),lambda r:(r['mode'],r['lanes'])).items()):
        line(*k,m(r['n']/(r['fused']+r['separate']) for r in v),m(r['io_ns']/r['wall'] for r in v),
             max(r['max_inflight'] for r in v))
    f=read(site,'faults',14)
    assert len({(x['mode'],x['action']) for x in f})==14
    s=read(site,'sqlite',6)
    assert all(r['results']==([2,1] if r['mode']=='wal' else [1,1]) for r in s)
    print('\n向量路径 14 个定向故障通过。SQLite ATTACH 切点 WAL 3/3 recovered (2,1)，DELETE+EXTRA 3/3 recovered (1,1)。')
