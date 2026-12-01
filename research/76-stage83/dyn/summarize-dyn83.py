import json,statistics as stat
from pathlib import Path
root=Path(__file__).resolve().parent
rows=[json.loads(line) for line in (root/'dyn83.jsonl').read_text().splitlines()]
assert len(rows)==60 and {r['round'] for r in rows}==set(range(5))
assert all(r['latency_samples']==120000 and r['iterations']==300000 and r['checksum']>0 for r in rows)
group={}
for r in rows:
    r['rate']=r['iterations']*1e9/r['wall_ns']
    r['cpu']=r['thread_cpu_ns']/r['iterations']
    key=(r['n'],r['u'],r['method'])
    assert r['round'] not in group.setdefault(key,{})
    group[key][r['round']]=r
lines=[
    '# 调用方已知键集合时的原生快照',
    '',
    '固定候选的公开 API，同一进程内使用同一张 Store、同一默认安全哈希、同一工作量。每轮新建进程并轮转方法顺序。该控制使用 u64 键和值、256 分片、一个绑定调用者和 32 组含命中、缺失及部分重复键的请求。静态 all-Keep 是真实持有写守卫的事务。它与动态只读快照在有并发写入时不具有同样的资源成本。预去重的静态列已经知道各键的出现次数，运行时去重另列。',
    '',
    '吞吐与线程 CPU 来自无逐次计时的单独 300,000 次调用。P95/P99/P99.9 来自后续 120,000 次逐次计时的调用，包含时钟开销。RSS/PSS 是方法预热后的进程采样值，可能受同一进程内其他方法的运行时保留内存影响。两阶段分别归档。',
    '',
    '| 位置/唯一键 | 方法 | M op/s | CPU ns/op | RSS KiB | PSS KiB | P95 ns | P99 ns | P99.9 ns |',
    '|---|---|---:|---:|---:|---:|---:|---:|---:|',
]
fields=['rate','cpu','rss_kib','pss_kib','p95_ns','p99_ns','p999_ns']
for (n,u,m), runs in sorted(group.items()):
    assert len(runs)==5
    v=[stat.median(r[k] for r in runs.values()) for k in fields]
    v[0]/=1e6
    lines.append(f'| {n}/{u} | {m} | {v[0]:.3f} | {v[1]:.2f} | '+' | '.join(f'{x:.0f}' for x in v[2:])+' |')
lines+=['','| 位置/唯一键 | 动态对照 | CPU 配对中位数 [最低, 最高] | 动态 CPU 更低 |','|---|---|---:|---:|']
for (n,u,m),runs in sorted(group.items()):
    if m=='dynamic':
        continue
    base=group[(n,u,'dynamic')]
    v=[base[i]['cpu']/runs[i]['cpu'] for i in range(5)]
    lines.append(f'| {n}/{u} | {m} | {stat.median(v):.3f} [{min(v):.3f}, {max(v):.3f}] | {sum(r<1 for r in v)}/5 |')
(root/'DYNAMIC.md').write_text('\n'.join(lines)+'\n',encoding='utf-8')
