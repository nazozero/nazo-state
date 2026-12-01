from pathlib import Path
from statistics import median as M
import json,sys
D=Path(__file__).resolve().parent
S=sys.argv[1]
tree=f'https://github.com/nazozero/nazo-state/blob/{S}/research/74-physical-cost'
rows=[json.loads(x) for x in (D/'evidence/rounds.jsonl').read_text().splitlines()]
def select(**p):return [r for r in rows if all(r.get(k)==v for k,v in p.items())]
def rate(r):return 1e9*r['write']['n']/r['write']['wall_ns']
def phase(site,e,t=4,n=4096):return select(panel='paired',site=site,threads=t,value_bytes=n,engine=e)
def med(site,e,t=4,n=4096):return round(M(rate(r) for r in phase(site,e,t,n)))
def paired(site,a,b,t=4,n=4096):
    x={r['rep']:rate(r) for r in phase(site,a,t,n)}
    y={r['rep']:rate(r) for r in phase(site,b,t,n)}
    return M(x[i]/y[i] for i in x),sum(x[i]>y[i] for i in x)
def tail(site,e):
    z=select(panel='tails',site=site,engine=e)
    return z[0] if z else None
def ms(n):return n/1e6
sh=tail(1,'shadow');old=tail(1,'af3')
replay=lambda r:ms(r['reopen']['open_ns'])
alloc=lambda r:r['before_checkpoint']['allocated_bytes']/2**20
ack=sum(x['actual_ack'] for x in select(panel='crash',kind='sigkill'))
total=[]
def put(*a):total.extend(a or ('',))
put('**保留 af3f425。影子候选限制了固定键域的文件增长，取消了按历史逐笔回放，四调用者 4 KiB 并发写与损坏恢复合同尚不满足生产替代。**')
put()
put(f'[架构推导、完整表与复现]({tree}/README.md) · [逐轮与环境]({tree}/evidence) · [Checkpoint]({tree}/CHECKPOINT.md)')
put()
put('### 最低成本结论')
put()
put('ACK 必须依赖可恢复的新状态和必要先驱。多键更新需要可以独立验证的共同决定；独立写可各自决定。持久性不推出必须有日志、全局顺序或每笔一次同步。信息下界由给定旧状态时可区分的更新数决定，实际介质成本另受页、元数据和设备缓存影响。')
put()
put('三挂载的 4 KiB 追加是 1.31–1.68 ms/op，预写满后顺序覆盖是 0.48–0.69，单同步影子是 0.59–0.73。预留但未写满为 1.31–1.85。初始化费另计。这将差异定位到区段状态，不能把普通 append 与静态覆盖的差距归给 WAL 架构。mmap 与 Direct I/O 对照保留，io_uring / PMU 均 EPERM。')
put()
put('### 完整引擎 Sync ACK')
put()
put('单位 op/s，同挂载三轮中位数。256 键、4 个调用者、4 KiB 内容切换。网络臂含 TCP 与客户端、服务端。')
put()
put('| 挂载 | 影子候选 | af3f425 | 官方 Kevy | Redis | Valkey |',
    '|---|---:|---:|---:|---:|---:|')
for site,name in ((1,'XFS'),(2,'overlay')):
    put(f'| {name} | '+' | '.join(f'{med(site,e):,}' for e in ('shadow','af3','kevy','redis','valkey'))+' |')
put()
put('64 B、单调用者下候选相对 af3f425 的配对吞吐中位为 '+
    ' / '.join(f'{paired(i,"shadow","af3",1,64)[0]:.3f}×' for i in (1,2))+
    '。四调用者诊断中候选提交写 8,210 B/op、1 次 fdatasync/op，原版约 4,122 B/op、0.487 次同步/op。候选共享根串行，与成熟 COW 的元数据成本以及分区日志的实际并行度分别评价。')
put()
put(f'100,000 笔 XFS 同步写后的候选 / 原版分配空间为 {alloc(sh):.2f} / {alloc(old):.2f} MiB，重开 {replay(sh):.2f} / {replay(old):.2f} ms，P99.9 {ms(sh["write"]["hist"]["p999_ns"]):.2f} / {ms(old["write"]["hist"]["p999_ns"]):.2f} ms。第二台驱逐 Linux 文件页缓存后，重开中位为 7.81 / 35.88 ms。已分配槽由后续写复用，删除不把这些块还给文件系统。')
put()
put(f'### 正确性与范围')
put()
put(f'Rust 1.100.0 / Edition 2024。原生借用、所有权转移和 TTL 核验通过。24 组进程终止共 {ack} 个已确认事务全部可恢复，8 处 I/O 失败关闭失败实例。页撕裂和重排序模型检查全旧或全新。S 提供的热键重写仍须保留同事务冷键，以及编码错误后析构、panic 的两个补件均通过。')
put()
put('候选需要稳定的有界 u64 键域和明确值大小。一次同步的两锚回退需要未被本次写触及的已同步范围保持完整。已确认后损坏与未确认撕裂可能产生相同介质镜像，生产 WAL 对完整坏 CRC 的错误语义仍须保持。当前 KVM 和 guest RAID0 不构成物理掉电、后端或原子写资格。')
put()
put(f'[所有 CPU/op、RSS/PSS、读和写 P95/P99/P99.9、创建、删除、回收及成熟数据库控制]({tree}/evidence/RESULTS.md)')
(D/'issue-final.md').write_text('\n'.join(total)+'\n',encoding='utf8',newline='\n')

