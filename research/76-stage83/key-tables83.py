import csv
from pathlib import Path

HERE=Path(__file__).resolve().parent
with (HERE/'paired-metrics.csv').open(encoding='utf-8') as stream:
    pairs={(r['panel'],r['cell'],r['pass'],r['reference'],r['metric']):r for r in csv.DictReader(stream)}
metrics=['throughput','cpu_ns_op','rss_kib','pss_kib','p95_ns','p99_ns','p999_ns']

def table_cell(panel,rate,tail,ref):
    values=[]
    for i,m in enumerate(metrics):
        key=(panel,*(rate if i<4 else tail),ref,m)
        r=pairs.get(key)
        values.append(f"{float(r['median_ratio']):.3f}" if r and r['pairs']=='5' else '—')
    return ' | '.join(values)

hist=[
 ('原生 GET 64B，1 调用者','native',('0/memory/read/1c/64B','throughput'),('0/memory/read/1c/64B','latency'),'af3f425'),
 ('原生覆盖 64B，4 调用者','native',('6/memory/changing_write/4c/64B','throughput'),('6/memory/changing_write/4c/64B','latency'),'af3f425'),
 ('原生 Sync 覆盖 4 KiB，4 调用者','native',('15/durable/changing_write/4c/4096B','throughput'),('15/durable/changing_write/4c/4096B','latency'),'af3f425'),
 ('Memory GET 64B，1 调用者','Memory TCP',('get64','throughput'),('get64','latency'),'fc14d56a'),
 ('Memory 两键 EXISTS，4 调用者','Memory TCP',('exists2','throughput'),('exists2','latency'),'fc14d56a'),
 ('Memory GET 4 KiB，4 调用者，Pipeline32','Memory TCP',('get4k_p32','throughput'),('get4k_p32','latency'),'fc14d56a'),
 ('Sync GET 1B，1 调用者，Pipeline32','Sync TCP',('reads/0/get/1c/1B/P32','throughput'),('pipe-tail/0/get/1c/1B/P32','latency'),'fc14d56a'),
 ('Sync 单键 EXISTS，1 调用者，Pipeline32','Sync TCP',('reads/1/exists/1c/1B/P32','throughput'),('pipe-tail/1/exists/1c/1B/P32','latency'),'fc14d56a'),
 ('Sync GET 64B，4 调用者，逐请求','Sync TCP',('reads/2/get/4c/64B/P1','throughput'),('reads/3/get/4c/64B/P1','latency'),'fc14d56a'),
 ('Sync 覆盖 4 KiB，1 调用者','Sync TCP',('sync/2/replace/1c/4096B/P1','latency'),('sync/2/replace/1c/4096B/P1','latency'),'fc14d56a'),
]
comp=[
 ('原生 miss 64B，1 调用者','native',('2/memory/miss/1c/64B','throughput'),('2/memory/miss/1c/64B','latency'),'Kevy 7.0.0'),
 ('原生 GET 4 KiB，4 调用者','native',('11/memory/read/4c/4096B','throughput'),('11/memory/read/4c/4096B','latency'),'Kevy 7.0.0'),
 ('原生两键成功事务，4 调用者，双方单分片','native tuned',('91/memory/tx2/4c/64B','throughput'),('91/memory/tx2/4c/64B','latency'),'Kevy 7.0.0'),
 ('原生 Sync 覆盖 4 KiB，4 调用者','native',('15/durable/changing_write/4c/4096B','throughput'),('15/durable/changing_write/4c/4096B','latency'),'Kevy 7.0.0'),
]+[
 (label,panel,rate,tail,ref)
 for label,panel,rate,tail,refs in [
  ('Memory GET 64B，1 调用者','Memory TCP',('get64','throughput'),('get64','latency'),['Redis 8.12.0','Valkey 9.2.1']),
  ('Memory 80/20 64B，4 调用者','Memory TCP',('mix20_64','throughput'),('mix20_64','latency'),['Redis 8.12.0','Valkey 9.2.1']),
  ('Sync 覆盖 64B，4 调用者','Sync TCP',('sync/1/replace/4c/64B/P1','latency'),('sync/1/replace/4c/64B/P1','latency'),['Redis 8.12.0 AOF always','Valkey 9.2.1 AOF always']),
  ('Sync 覆盖 4 KiB，4 调用者','Sync TCP',('sync/3/replace/4c/4096B/P1','latency'),('sync/3/replace/4c/4096B/P1','latency'),['Redis 8.12.0 AOF always','Valkey 9.2.1 AOF always']),
 ] for ref in refs
]

lines=['# 关键七项指标对照','','以下均为候选 / 对照在五个同轮配对中的中位数，吞吐越大越好，其余越小越好。网络 CPU 与 RSS/PSS 是客户端和服务端合计。一般左四列来自无逐次计时 pass，右三列来自独立延迟 pass。Sync 服务覆盖行左四列也来自计时 pass，按相同测量合同对照。Pipeline32 的时间是整批，未除以 32。缺失或不足五个合格配对的项以 — 保留。小工作集 Sync 读的容量和尾部各有单独固定工作量。','']
for title,items in [('相对历史基线',hist),('相对官方竞品',comp)]:
    lines+=['## '+title,'','| 负载 | 对照 | 吞吐 | CPU/op | RSS | PSS | P95 | P99 | P99.9 |','|---|---|---:|---:|---:|---:|---:|---:|---:|']
    for title,panel,rate,tail,ref in items:
        values=table_cell(panel,rate,tail,ref)
        assert values!='— | — | — | — | — | — | —',(title,panel,rate,tail,ref)
        lines.append(f'| {title} | {ref} | {values} |')
    lines+=['']
lines+=['完整的绝对值、范围和胜率见 [主表](seven-metrics.csv)、[配对明细](paired-metrics.csv) 与各目录的分组汇总。差异的范围与正确性合同见 [报告](README.md)。']
(HERE/'KEY-TABLES.md').write_text('\n'.join(lines)+'\n',encoding='utf-8')
