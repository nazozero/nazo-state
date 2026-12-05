from pathlib import Path
import csv,json,statistics as st
p=Path(__file__).resolve().parent
xs=list(csv.DictReader((p/'absolute-try278.csv').open(encoding='utf-8-sig')))
rs=list(csv.DictReader((p/'pairs-try278.csv').open(encoding='utf-8-sig')))
q=lambda v:f'{float(v):,.0f}' if v else '—'
def mline(cols):return '| '+' | '.join(cols)+' |'
def table(cols,data):return '\n'.join([mline(cols),mline(['---']*len(cols))]+[mline(row) for row in data])
order=[r['cmd'] for r in xs if r['profile']=='single' and r['host']=='both']
def summary(profile,cmd):return next(r for r in xs if (r['profile'],r['cmd'],r['host'])==(profile,cmd,'both'))
def label(c):return {'MIX80':'80% 读 / 20% 写','MIX50':'50% 读 / 50% 写'}.get(c,c.replace('_',' '))
arms=['main','candidate','Kevy']
panel=table(['命令','单核旧版','单核新版','单核 Kevy','四核旧版','四核新版','四核 Kevy'],[[label(cmd)]+[q(summary(prof,cmd).get(a+'_qps')) for prof in ['single','multi'] for a in arms] for cmd in order])
descr=['# PR 123：单 Memory reactor 短时等待','基线 db1831d46f65b001a3dc6b81d96d0e9117239ab2。被测运行时 0b2536a3cce25703809d799edc61be88012330c7。最终候选 e9c2bb6837fd98fee5b022b5b5f7fc761f526510 仅追加源码清单更新。Kevy Server v7.0.0 源码 c9ab549dad6970f1ab4816b97e5ef306cb5aef16。','两台 CNB gb1、bfk。每机六轮同机配对，运行顺序取三版的六个排列。TCP 回环、64 B 值、4096 键、每轮 4096 条命令，驱动逐条检查回复及终态。单核单连接和四核十六连接均关闭 Pipeline。分离服务与客户端 CPU。以下吞吐单位均为命令/s，值为两机十二轮的绝对中位数。配对比先于每轮计算，再取中位。','## 默认实现及代价','单个 Memory reactor 在处理连接事件之后、原本即将进行阻塞等待时，对整个 epoll 集最多做 32 次无等待探测。新连接与已有连接都可就绪；超出预算恢复普通阻塞等待。空闲维护唤醒不会重启探测预算。多 worker 的分发和持久化等待策略保持原路径。','基线 GET/SET 每 4096 个请求各 4096 次阻塞式 epoll 调用。Kevy 每轮中位数 1 次，新版为 4.5 次。基线、候选与 Kevy 均每条实际接收、发送各一次。带独立诊断探针的 GET 从 recv/read 返回至 send/write 调用前的每轮平均值中位分别为 123、114、425 ns；SET 为 129、110、498 ns。此区间含解码、命令、响应准备及探针部分开销。此诊断独立于无探针正式面板。Kevy 的 epoll 就绪轮询与源码 kevy-rt/src/shard_run.rs、kevy-sys/src/poller_ep.rs 一致。','额外轮询消耗活跃服务 CPU。两台持续空闲 2 秒时新服务只占单核约 0.021–0.023%。这是短时观测，未测功耗及长期稀疏业务。','## 正式结果',panel,'[逐轮绝对值及配对比](pairs-try278.csv) · [CPU、PSS、P50/P95/P99 及分机器中位数](absolute-try278.csv) · [配对表（可直接阅读）](ROUNDS.md) · [实验预设](CONTRACT.md) · [复现](REPRO.md)。','两台共 1,332 条正式记录；Nazo 两版全部通过回复与终态校验。Kevy 的 SET GET 被协议拒绝，共 24 条，未计入等价性能。4 KiB 16 连接 P16 复用了 4096 条的短窗，仅作吞吐回归控制。没有重复前轮九服务矩阵。']
(p/'REPORT.md').write_text('\n\n'.join(descr)+'\n',encoding='utf8')
tabs=['# 每轮绝对数值','同机同轮，单位命令/s。每格为旧版 / 候选 / Kevy。SET GET 的 — 为实际语法拒绝。完整比值与指标见 CSV。']
for prof in ['single','multi','4K-P16']:
 for host in ['gb1','bfk']:
  tabs.append('## '+host+' '+prof)
  tabs.append(table(['命令']+[str(r) for r in range(1,7)],[[label(c)]+[' / '.join(q(v.get(a+'_qps')) for a in arms) for v in sorted([v for v in rs if (v['profile'],v['host'],v['cmd'])==(prof,host,c)],key=lambda x:int(x['round']))] for c in (['GET'] if prof=='4K-P16' else order)]))
(p/'ROUNDS.md').write_text('\n\n'.join(tabs)+'\n',encoding='utf8')
