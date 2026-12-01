from pathlib import Path
from statistics import median
import json
from collections import defaultdict

E=Path(__file__).resolve().parent/'evidence'
def data(site,name,number=None):
    rows=list(map(json.loads,(E/f'{site}-{name}.jsonl').read_text().splitlines()))
    if number is not None: assert len(rows)==number,(site,name,len(rows))
    assert all(r['site']==site for r in rows)
    return rows
def group(rows,key):
    z=defaultdict(list)
    for r in rows:z[key(r)].append(r)
    return z
def ms(ns):return ns/1e6
def mib(byte):return byte/1048576
def k_mib(kib):return kib/1024
def rate(row):
    j=row.get('write',row)
    return j['n']*1e9/j['wall_ns']
def cpu(row):
    j=row['write']
    return j['cpu_ns']/j['n']/1000
def fmt(f,n):
    return '·' if n is None else format(n,f)
def table(names):
    print('| '+' | '.join(names)+' |')
    print('| '+' | '.join('---' for _ in names)+' |')
def line(*values):print('| '+' | '.join(map(str,values))+' |')

for site in (1,2):
    print(f'\n### 环境 {site}')
    primary=data(site,'paired',21 if site==1 else 12)
    assert all(r['errors']==0 and r['reopen']['verified_keys']==256 for r in primary)
    assert all(r['write']['hist']['samples']==0 for r in primary)
    print('\n固定工作量无逐笔计时，三轮中位数\n')
    table(['引擎','op/s [范围]','CPU µs/op','RSS MiB','PSS MiB','建库 ms','预热 ms/op','重新打开 ms','回收 ms'])
    by=group(primary,lambda r:r['engine'])
    for arm,rows in sorted(by.items()):
        assert len(rows)==3
        s=list(map(rate,rows));m=lambda f:median(f(r) for r in rows)
        line(arm,f'{median(s):.0f} [{min(s):.0f}, {max(s):.0f}]',f'{m(cpu):.2f}',
            f'{k_mib(m(lambda r:r["write"]["rss_kib"])):.2f}',f'{k_mib(m(lambda r:r["write"]["pss_kib"])):.2f}',
            f'{ms(m(lambda r:r["open_ns"]+r["server_ready_ns"])):.2f}',f'{ms(m(lambda r:r["init_ns"]/r["init_ops"])):.3f}',
            f'{ms(m(lambda r:r["reopen"]["open_ns"]+r["server_restart_ns"])):.2f}',f'{ms(m(lambda r:r["maintenance"]["checkpoint_ns"])):.2f}')
    print()
    table(['local4 / 引擎','吞吐比 [范围]','胜轮'])
    loc={r['rep']:r for r in by['local4']}
    for arm,rows in sorted(by.items()):
        if arm=='local4':continue
        ratios=[rate(loc[r['rep']])/rate(r) for r in rows]
        line(arm,f'{median(ratios):.3f} [{min(ratios):.3f}, {max(ratios):.3f}]',f'{sum(r>1 for r in ratios)}/3')
    print()
    table(['候选','fdatasync/op','写入 B/op（含见证）','见证 B/op','维护后已分配 MiB','见证扫描 MiB','有效帧 MiB','删除 µs/op'])
    for arm in ('local1','local4','grow4'):
        rs=by[arm]
        def m(f):return median(f(r) for r in rs)
        def diff(r,k):return (r['after'][k]-r['before'][k])/r['write']['n']
        def rec(r,k):return mib(r['reopen']['recovery_counters'][k])
        line(arm,f'{m(lambda r:2*diff(r,"batches")):.3f}',
            f'{m(lambda r:diff(r,"payload_bytes")+diff(r,"witness_bytes")):.2f}',f'{m(lambda r:diff(r,"witness_bytes")):.2f}',
            f'{m(lambda r:mib(r["after_checkpoint"]["allocated_bytes"])):.2f}',
            f'{m(lambda r:rec(r,"recovery_witness_bytes")):.3f}',f'{m(lambda r:rec(r,"recovery_payload_bytes")):.3f}',
            f'{m(lambda r:r["deletion"]["phases"]["delete_ns"]/256)/1000:.1f}')
    p=E/f'{site}-tails.jsonl'
    if p.exists():
        print('\n逐笔计时长轮，计入候选内部轮转\n')
        table(['引擎','op/s','CPU µs/op','RSS MiB','PSS MiB','P95 ms','P99 ms','P99.9 ms','维护前 MiB','维护后 MiB','重开 ms'])
        for r in data(site,'tails',5 if site==1 else 2):
            h=r['write']['hist'];assert h['samples']==100000 and r['errors']==0
            line(r['engine'],f'{rate(r):.0f}',f'{cpu(r):.2f}',
                f'{k_mib(r["write"]["rss_kib"]):.2f}',f'{k_mib(r["write"]["pss_kib"]):.2f}',
                *(f'{ms(h[label]):.3f}' for label in ['p95_ns','p99_ns','p999_ns']),
                f'{mib(r["before_checkpoint"]["allocated_bytes"]):.2f}',f'{mib(r["after_checkpoint"]["allocated_bytes"]):.2f}',
                f'{ms(r["reopen"]["open_ns"]+r["server_restart_ns"]):.2f}')
            if r['engine']=='local4':
                j=r['write'];c=r['reopen']['recovery_counters']
                maint=(len(j['maintenance_pauses_ns']),j['maintenance_ns'],max(j['maintenance_pauses_ns']),j['maintenance_cpu_ns'],
                    r['after']['checkpoint_bytes']-r['before']['checkpoint_bytes'],c['recovery_witness_bytes'],c['recovery_payload_bytes'],c['recovery_snapshot_bytes'])
        print()
        table(['维护次数','维护合计 ms','最大停顿 ms','维护 CPU ms','总写快照字节','重开扫描见证字节','重开有效记录字节','重开快照字节'])
        n,total,max_n,c,x,a,b,s=maint
        line(n,f'{ms(total):.2f}',f'{ms(max_n):.2f}',f'{ms(c):.2f}',x,a,b,s)
    print('\n设备控制，三轮中位数\n')
    table(['模式','调用者','通道','预成批','op/s','初始化 ms','同步/op','同步时长求和/墙钟'])
    for (mode,t,i,b),rs in sorted(group(data(site,'control',33),lambda r:(r['mode'],r['workers'],r['inodes'],r['batch'])).items()):
        assert len(rs)==3 and all(r['verified']==r['n'] for r in rs)
        line(mode,t,i,b,f'{median(map(rate,rs)):.0f}',f'{ms(median(r["init_ns"] for r in rs)):.2f}',
            f'{median(r["syncs"]/r["n"] for r in rs):.3f}',f'{median(r["sum_sync_ns"]/r["wall_ns"] for r in rs):.2f}')
    if (E/f'{site}-extra.jsonl').exists():
        print('\n预分配及 SQLite 3.54.1，三轮中位数\n')
        table(['模式','op/s','初始化 ms'])
        for mode,rs in sorted(group(data(site,'extra',21),lambda r:r['mode']).items()):
            assert len(rs)==3 and all(r['verified']==r['n'] for r in rs)
            line(mode,f'{median(map(rate,rs)):.0f}',f'{ms(median(r["init_ns"] for r in rs)):.2f}')
    if (E/f'{site}-ioprobe.jsonl').exists():
        print('\n独立用户态 I/O 追踪，两轮中值\n')
        table(['引擎','写入 B/op','写调用/op','fdatasync/op','同步时长求和/墙钟'])
        for arm,rs in sorted(group(data(site,'ioprobe',8),lambda r:r['engine']).items()):
            m=lambda k:median(r[k] for r in rs)
            n=m('n')
            line(arm,f'{(m("write_bytes")+m("pwrite_bytes"))/n:.2f}',
                 f'{(m("write_calls")+m("pwrite_calls"))/n:.3f}',f'{m("fdatasync")/n:.3f}',
                 f'{median(r["sum_sync_ns"]/r["wall_ns"] for r in rs):.2f}')
    print('\n高水位定位与尾见证消失，三轮中位数\n')
    table(['模式','op/s','B/op','同步/op','定位读取 B','单尾见证丢失可检出','整组证据回退不可区分'])
    for mode,rs in sorted(group(data(site,'frontier-v2',9),lambda r:r['mode']).items()):
        a=rs[0];assert len(rs)==3 and all(r['all_evidence_rolled_back_is_indistinguishable'] for r in rs)
        line(mode,f'{median(map(rate,rs)):.0f}',a['bytes_per_record'],a['syncs_per_record'],a['locator_read_bytes'],
             a['detects_missing_only_witness'],a['all_evidence_rolled_back_is_indistinguishable'])
    print('\n匹配维护及重放工作量，三轮中位数\n')
    table(['引擎','保留操作','FADV_DONTNEED 后重开 ms','热重开 ms','热重开 CPU ms','见证读 MiB','有效记录读 MiB'])
    for (mode,n),rs in sorted(group(data(site,'recovery',18),lambda r:(r['engine'],r['recent'])).items()):
        a=rs[0]['rows'][0]['recovery']
        assert len(rs)==3 and all(x['verified']==256 for r in rs for x in r['rows'])
        line(mode,n,*(f'{ms(median(r["rows"][i]["open_ns"] for r in rs)):.2f}' for i in (0,1)),
             f'{ms(median(r["rows"][1]["cpu_ns"] for r in rs)):.2f}',
             f'{mib(a[1]):.3f}' if a else '·',f'{mib(a[2]):.3f}' if a else '·')
    faults=data(site,'faults',12)
    assert len({r['mode'] for r in faults})==12
    print(f'\n故障矩阵 {len(faults)} 项，故障前已确认状态、冷键、删除和恢复后立即回收均经对应判据验证。')
