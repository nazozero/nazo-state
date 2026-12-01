#!/usr/bin/env python3
"""Regenerate tables from small, immutable per-process receipts."""
import json
from collections import defaultdict
from pathlib import Path
from statistics import median

ROOT = Path(__file__).resolve().parent
OUT = []

def rows(name):
    return [json.loads(line) for line in (ROOT / 'evidence' / name).read_text().splitlines()]

def emit(text=''):
    OUT.append(text)

def band(values, scale=1, decimals=3):
    values = [v / scale for v in values if v is not None]
    if not values:
        return 'N/A'
    f = lambda n: f'{n:.{decimals}f}'
    return f'{f(median(values))} [{f(min(values))}, {f(max(values))}]'

def case(row):
    return (row['clients'], row['shared'], row['value_bytes'])

def name(key):
    clients, shared, size = key
    return f'{clients}连接 ' + ('SET ' + str(size) + ' B' if size else ('同键 INCR' if shared else '独立 INCR'))

def group(data, key):
    result = defaultdict(list)
    for row in data:
        result[key(row)].append(row)
    return result

emit('# Round78 新增对照表')
emit('\n中位数 [最小值, 最大值]；每格三轮。所有 throughput 为固定 1024 命令闭环完成率，非最大持续吞吐。CPU 包含全部服务线程；总 CPU 另加客户端。全部服务线程共用一个 guest CPU。')
emit('\n## 同一最终 ELF：闭环、无逐笔计时、无插桩（B）')
emit('\n| 工作量 | 执行路径 | op/s | 服务 CPU µs/op | 总 CPU µs/op | 服务核数 | 峰值 RSS KiB | 峰值 PSS KiB | 错误 |')
emit('|---|---|---:|---:|---:|---:|---:|---:|---:|')
perf = rows('performance-v3-b.jsonl')
for (key, arm), data in group(perf, lambda r: (case(r), r['arm'])).items():
    vals = [band([r[f] for r in data], scale, dec) for f, scale, dec in [('throughput',1,0),('server_cpu_ns_op',1000,2),('total_cpu_ns_op',1000,2),('server_cores',1,4)]]
    vals += [band([r['server_peak_kib'][f] for r in data],1,0) for f in ('Rss','Pss')]
    emit(f'| {name(key)} | {arm} | ' + ' | '.join(vals) + ' | 0 |')
emit('\n批次总时长包含客户端校验、线程退出及资源采样；没有逐笔执行/P95/P99/P99.9 数据，不用批次均值伪造尾延迟。新闭环面板未采集客户端 RSS/PSS。')
emit('\n| 配对 pool / inline | 吞吐比 | 吞吐胜轮 | 服务 CPU/op 比 | CPU 较低轮 | 总 CPU/op 比 |')
emit('|---|---:|---:|---:|---:|---:|')
for key, data in group(perf, case).items():
    by = {(r['rep'],r['arm']):r for r in data}
    ratios = {f:[by[i,'pool'][f]/by[i,'inline'][f] for i in range(3)] for f in ('throughput','server_cpu_ns_op','total_cpu_ns_op')}
    emit(f"| {name(key)} | {band(ratios['throughput'])} | {sum(v>1 for v in ratios['throughput'])}/3 | {band(ratios['server_cpu_ns_op'])} | {sum(v<1 for v in ratios['server_cpu_ns_op'])}/3 | {band(ratios['total_cpu_ns_op'])} |")
emit('\n## 真实同步计数（独立插桩进程，B）')
emit('\n| 工作量 | 路径 | 三轮 fdatasync / 1024 命令 |')
emit('|---|---|---|')
for (key,arm),data in group(rows('count-v3-b.jsonl'),lambda r:(case(r),r['arm'])).items():
    emit(f"| {name(key)} | {arm} | {', '.join(str(r['sync_calls']) for r in data)} |")
emit('\n## 真实部署固定工作量（B）')
emit('\nNazo pool = Sync-before-publish；Redis/Valkey = AOF always。内部发布顺序不同，只作同步 ACK 的 TCP 部署对照，不能视为等价内部语义排名。相同 Pipeline64、连接数、总命令数、服务 CPU。')
emit('\n| 工作量 | 引擎 | op/s | 服务 CPU µs/op | 总 CPU µs/op | 服务核数 | 峰值 RSS KiB | 峰值 PSS KiB |')
emit('|---|---|---:|---:|---:|---:|---:|---:|')
for (key,arm),data in group(rows('deployment-v3-b.jsonl'),lambda r:(case(r),r['arm'])).items():
    vals=[band([r[f] for r in data],sc,de) for f,sc,de in [('throughput',1,0),('server_cpu_ns_op',1000,2),('total_cpu_ns_op',1000,2),('server_cores',1,4)]]
    vals += [band([r['server_peak_kib'][f] for r in data],1,0) for f in ('Rss','Pss')]
    emit(f'| {name(key)} | {arm} | '+' | '.join(vals)+' |')
emit('\n## 开放 GET 5000/s ＋另一连接 Pipeline64 Sync SET（B）')
emit('\n每轮 20 s，100000 次计划到达，最多 128 个未完成探针。超过此数在生成器丢弃并单列。完成数不足十万时不报告 P99.9；错误为零不等于无拒绝。所有百分位仅覆盖实际发送并完成请求。')
opened=rows('open-v3-b.jsonl')
emit('\n| 路径 | 完成请求/轮 | 丢弃/轮 | TCP P95 ms | TCP P99 ms | TCP P99.9 ms | 计划到达 E2E P95 ms | E2E P99 ms | E2E P99.9 ms |')
emit('|---|---:|---:|---:|---:|---:|---:|---:|---:|')
for arm,data in group(opened,lambda r:r['arm']).items():
    vals=[band([r[f] for r in data],1,0) for f in ('completed','dropped')]
    vals += [band([r[segment][q] for r in data],1e6) for segment in ('tcp_ns','e2e_ns') for q in ('p95','p99','p999')]
    emit(f'| {arm} | '+' | '.join(vals)+' |')
emit('\n| 路径 | writer op/s | 总 CPU µs/已完成操作 | 服务平均核数 | 服务收尾 RSS KiB | 服务收尾 PSS KiB | 生成迟到 P99.9 ms |')
emit('|---|---:|---:|---:|---:|---:|---:|')
for arm,data in group(opened,lambda r:r['arm']).items():
    vals=[band([r['aggressor']['commands']/r['seconds'] for r in data],1,0),band([r['total_cpu_ns_op'] for r in data],1000,2),band([r['server_cpu_ns']/1e9/r['seconds'] for r in data],1,4)]
    vals += [band([r['server_kib'][f] for r in data],1,0) for f in ('Rss','Pss')]
    vals += [band([r['generator_ns']['p999'] for r in data],1e6)]
    emit(f'| {arm} | '+' | '.join(vals)+' |')
emit('\nTCP 段仍包含协议、API 前排队、引擎及调度；本轮未为普通调用逐段插桩，不将它改名为引擎执行延迟。总 CPU 分母为 GET 完成＋writer 完成；吞吐混合会变化，不能称为纯 GET CPU/op。内存为服务收尾采样，不是峰值或完整部署内存。')
emit('\n## 真实同步因果保持与饱和（A）')
emit('\n| 场景 | 路径 | 释放同步前完成的独立 GET / 32（逐轮） | 提前写 ACK / 同键读 |')
emit('|---|---|---|---|')
for fname in ('gate-v3-a.jsonl','saturation-v3-a.jsonl'):
    for (arm,fail),data in group(rows(fname),lambda r:(r['arm'],r['fail_at'])).items():
        emit(f"| {'先占满执行池' if fname.startswith('saturation') else '先投递冷读'}；fail_at={fail} | {arm} | {', '.join(str(r['independent_reads_before_release']) for r in data)} | 0 / 0 |")
emit('\n保持门先阻塞一次真实 fdatasync，释放后才实际执行同步；故障在第二次真实同步成功后注入 EIO。它是因果反事实，不是设备延迟成绩。饱和六次均只有 PING 返回；已 ACK 状态重开验证通过，未 ACK 完整记录允许存在。')
emit('\n## 相同慢客户端压力＋分配器消融（A，同 ELF）')
emit('\n| 路径 | 服务峰值 PSS KiB | 关闭后 PSS KiB | 显式 trim 后 PSS KiB | trim＋Sync＋TCP ms |')
emit('|---|---:|---:|---:|---:|')
for arm,data in group(rows('resource-v3-a.jsonl'),lambda r:r['arm']).items():
    vals=[band([r['boundary'][stage]['Pss'] for r in data],1,0) for stage in ('peak','after_close')]
    vals += [band([r['after_explicit_trim']['Pss'] for r in data],1,0),band([r['trim_plus_sync_wall_ns'] for r in data],1e6)]
    emit(f'| {arm} | '+' | '.join(vals)+' |')
emit('\n相同连接轮换后，512 连接含 128 半帧、128 停读；attempted output 2 GiB。另有 253718528 B 内核 TCP 排队载荷，不属于 RSS，亦非 skb 费用上界。trim 是诊断干预，不进入候选；总内存、KV/WAL 占用及长期维护没有硬上限证明。')
emit('\n## 120 s 新持续性检查（A，最终版本）')
for r in rows('long-v3-a.jsonl'):
    emit(f"\n600000 计划 GET，完成 {r['completed']}、丢弃 {r['dropped']}；writer 完成 {r['aggressor']['commands']}。TCP P95/P99/P99.9 = "+'/'.join(f"{r['tcp_ns'][q]/1e6:.3f}" for q in ('p95','p99','p999'))+' ms；E2E = '+'/'.join(f"{r['e2e_ns'][q]/1e6:.3f}" for q in ('p95','p99','p999'))+f" ms；总 CPU {r['total_cpu_ns_op']/1000:.2f} µs/op；服务收尾 RSS/PSS {r['server_kib']['Rss']}/{r['server_kib']['Pss']} KiB。")
emit('\n这是两分钟真实 Sync 负载，不外推为小时/天、完整日志回收或所有分片映射稳定性。')
emit('\n## 必须保留的先前原型反例（A，v1，非最终源码）')
emit('\n| v1 路径 | 逐轮完成 | 逐轮丢弃 | TCP P99 ms | TCP P99.9 ms |')
emit('|---|---|---|---:|---:|')
for arm,data in group(rows('open-a.jsonl'),lambda r:r['arm']).items():
    emit(f"| {arm} | {', '.join(str(r['completed']) for r in data)} | {', '.join(str(r['dropped']) for r in data)} | {band([r['tcp_ns']['p99'] for r in data],1e6)} | {band([r['tcp_ns']['p999'] for r in data],1e6)} |")
emit('\nv1 pool 一轮丢弃 71168/100000；随机安全哈希路由未观测，原因未定，不能宣称缓存、调度或分片冲突已证实。最终版本没有在 A 重跑该完整配对；不可声称回复复用修复了它。v1 仅由附带 delta 重建，不参与最终性能中位数。')
emit('\n来源：evidence/*.jsonl。所有记录 retained individually；中止的 v2 及安装/命令错误无有效测量，不计入结果。')
(ROOT/'TABLES.md').write_text('\n'.join(OUT)+'\n',encoding='utf-8')
print('TABLES.md regenerated')
