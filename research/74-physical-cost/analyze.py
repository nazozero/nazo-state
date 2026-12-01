from collections import defaultdict
from pathlib import Path
from statistics import median as M
import csv, hashlib, json, sys
D=Path(__file__).resolve().parent
p=D/'evidence';p.mkdir(exist_ok=True)
def load(f):return json.loads(f.read_text(encoding='utf8'))
def lines(f):return [json.loads(x) for x in f.read_text(encoding='utf8').splitlines()]
def hashed_file(f):return hashlib.file_digest(f.open('rb'),'sha256').hexdigest()
def write(name,s):
    f=p/name;f.write_text(s,encoding='utf8',newline='\n');return f
if (D/'site1').exists():
    rows=[]
    env={}
    for site in (1,2):
        work=D/f'site{site}'
        receipt=load(work/'seal.json')
        env[str(site)]=receipt
        for panel,n in receipt['rows'].items():
            matrix=lines(work/f'{panel}.jsonl')
            assert len(matrix)==n
            rows.extend(dict(panel=panel,site=site,**{k:v for k,v in r.items() if k!='site'}) for r in matrix)
    identity={'subjects':env,'scope':'public ACK on same guest mount, modeled shadow recovery',
        'historical':[{'number':i,'issue':f'https://github.com/nazozero/nazo-state/issues/{i}',
        'body_sha256':hashlib.sha256(load(D/'history'/f'issue{i}.json')['body'].encode()).hexdigest(),
        'snapshot':load(D/'history'/f'issue{i}.json')['updated_at']} for i in (42,49,64,66,67,71,73)],
        'S_handoff':'e32492b59e52561865aba2bfe9fa3897901f059d',
        'code_commit':'73aaca4d7ade38322903eff7875e9d7f5f4495cb'}
    write('rounds.jsonl',''.join(json.dumps(x,separators=(',',':'))+'\n' for x in rows))
    write('identity.json',json.dumps(identity,indent=2,ensure_ascii=False)+'\n')
else:
    rows=lines(p/'rounds.jsonl')
    identity=load(p/'identity.json')
def group(**kw):
    return [r for r in rows if all(r.get(k)==v for k,v in kw.items())]
def avg(r):return r['wall_ns']/r['n']/1e6
def rate(r):return r['write']['n']*1e9/r['write']['wall_ns']
def cpu(r):return r['write']['cpu_ns']/r['write']['n']/1000
def mib(x):return x/2**20
def ms(x):return x/1e6
def round_m(s):return f'{M(s):.3f}'
def f(x,dec=2):return f'{x:.{dec}f}'
def dur(r):return ms(r['reopen']['open_ns']+r['server_restart_ns'])
engines=['shadow','af3','kevy','redis','valkey']
a=[]
def add(*s):a.extend(s or ('',))
def table(h,rs):
    add('| '+' | '.join(h)+' |','|'+'|'.join('---' for _ in h)+'|')
    for r in rs:add('| '+' | '.join(map(str,r))+' |')
    add()
add('# 决策与实测')
add()
add('## 设备控制')
add()
add('同一挂载、单调用者、每臂 384 次 4 KiB 写，单臂每轮先除再取三轮中位。单位 ms/op。设备控制验证了写入与读回，不提供事务和掉电合同。')
add()
rs=[]
for site,loc in ((1,'overlay'),(1,'xfs'),(2,'overlay')):
    r=group(site=site,location=loc, panel='extents',value_bytes=4096)
    orig=group(site=site,location=loc,panel='device',value_bytes=4096)
    def q(s,n):return round_m(avg(z) for z in s if z['mode']==n)
    setup=round_m(ms(x['setup_ns']) for x in r if x['mode']=='initialized')
    rs.append([site,loc,q(r,'append'),q(r,'reserved'),q(r,'initialized'),setup,q(r,'shadow'),q(orig,'ordered'),q(orig,'mmap'),q(orig,'direct')])
table(['容器','挂载','追加','追加前预留','追加前预写满','预写满设置 ms','单同步影子','双同步影子','mmap+MS_SYNC','Direct+O_DSYNC'],rs)
add('预写满的顺序写接近影子槽。预留空间而未写数据并不能稳定复现这个效果。初始化付费后才能观察到该稳态。应用层字节和同步类别可数，设备内部实际字节、擦除和写回阶次仍不可见。单操作无 dirty 的 fdatasync 是接口开销控制，不能推断持久确认时长。')
add()
add('## 同一挂载写入排名')
add()
add('相同匿名新库、256 个 8 B 键、4 KiB 值、4 调用者、3,072 笔切换内容，三轮。写成功均等待同步 ACK。Redis/Valkey 使用本机 TCP 和单 I/O 线程，资源计客户端与服务端。Nazo/Shadow 同 u64；af3bytes 单列序列化键表示。')
add()
rs=[]
for site in (1,2):
    for e in engines+(['af3bytes'] if site==2 else []):
        s=group(site=site,panel='paired',engine=e,threads=4,value_bytes=4096)
        rr=[rate(x) for x in s]
        rs.append([site,e,f'{M(rr):.0f} [{min(rr):.0f},{max(rr):.0f}]',f(M(cpu(x) for x in s)),
           f(M(x['write']['rss_kib'] for x in s)/1024),f(M(x['write']['pss_kib'] for x in s)/1024),sum(x['errors'] for x in s)])
table(['容器','引擎','op/s [范围]','CPU µs/op','RSS MiB','PSS MiB','错误'],rs)
rs=[]
for site in (1,2):
    slots=group(site=site,panel='paired',threads=4,value_bytes=4096,engine='shadow')
    slots_small=group(site=site,panel='paired',threads=1,value_bytes=64,engine='shadow')
    for e in ('af3','kevy','redis','valkey'):
        def pairs(t,b,x):
            y={v['rep']:v for v in group(site=site,panel='paired',threads=t,value_bytes=b,engine=e)}
            return [rate(r)/rate(y[r['rep']]) for r in x]
        x=pairs(4,4096,slots);y=pairs(1,64,slots_small)
        rs.append([site,e,f"{M(x):.3f} [{min(x):.3f},{max(x):.3f}] {sum(z>1 for z in x)}/3",
                   f"{M(y):.3f} [{min(y):.3f},{max(y):.3f}] {sum(z>1 for z in y)}/3"])
table(['容器','影子 / 竞品','四调用者 4 KiB，吞吐比与胜轮','单调用者 64 B'],rs)
add('64 B 的正结果限定在低并发有界更新；影子根每次仍写 4 KiB。4 KiB 并发的负结果和所有反例逐轮保留。')
add()
add('## 长程与尾部')
add()
add('独立计时，每臂 100,000 个完成请求、每个采样，含操作选择之后的值准备、引擎调用和返回。吞吐排名以无逐笔的三轮为准。长程每格一轮，表示该样本的尾部。')
add()
rs=[]
for site in (1,2):
    for e in engines:
        s=group(site=site,panel='tails',engine=e)
        if not s: continue
        assert len(s)==1
        r=s[0];w=r['write'];h=w['hist']
        rs.append([site,e,f(rate(r),0),f(cpu(r)),f(w['rss_kib']/1024),f(w['pss_kib']/1024),
            *(f(ms(h[k]),3) for k in ('p95_ns','p99_ns','p999_ns')),f(mib(r['before_checkpoint']['allocated_bytes']),2),
            f(dur(r),2),f(ms(r['maintenance']['checkpoint_ns']),2)])
table(['容器','引擎','op/s','CPU µs/op','RSS MiB','PSS MiB','P95 ms','P99 ms','P99.9 ms','维护前已分配 MiB','重开 ms','活数据维护 ms'],rs)
add('重开包含该型引擎的 reopen。网络臂另含服务端就绪和 PING 探测粒度；这个量用于部署，不能从中扣出纯恢复时间。Redis/Valkey AOF 重写的生成文件采用官方压缩行为，本面板的重复字节内容可被压缩。')
add()
add('## 创建、读与生命周期')
add()
rs=[]
for site in (1,2):
    for e in engines:
        z=group(site=site,panel='paired',engine=e,threads=4,value_bytes=4096)
        def fmed(fun,n=3):return f(M(map(fun,z)),n)
        rs.append([site,e,
          fmed(lambda r:ms(r['open_ns']+r['server_ready_ns'])),
          fmed(lambda r:ms(r['init_ns']/r['init_ops'])),
          fmed(lambda r:r['read_plain']['n']*1e3/r['read_plain']['wall_ns']),
          fmed(lambda r:r['read_plain']['cpu_ns']/r['read_plain']['n'],1),
          fmed(lambda r:ms(r['deletion']['phases']['delete_ns']/r['keys'])),
          fmed(lambda r:ms(r['maintenance']['checkpoint_ns'])),
          *(fmed(lambda r: mib(r[k]['allocated_bytes'])) for k in ('before_checkpoint','after_checkpoint'))])
table(['容器','引擎','建库/服务就绪 ms','预填及预热 ms/op','读 M/s','读 CPU ns/op','删除 ms/op','活维护 ms','维护前 MiB','维护后 MiB'],rs)
add('读取使用同一 256 键集，无逐笔计时和计时两程各 131,072 请求。逐轮投影保留读尾部和资源。创建和删除的墙钟包含引擎及部署依赖；网络启动/初始化/删除的 CPU 单项只有客户端分解，写、读与重写的测量含服务端，不能跨阶段用客户端 CPU 代替总 CPU。')
add()
rs=[]
for e in ('shadow','af3'):
    s=group(panel='cold',engine=e)
    rs.append([e,sum(r['cold_qualified_zero_resident'] for r in s),round_m(ms(r['warm']['open_ns']) for r in s),
          round_m(ms(r['cold']['open_ns']) for r in s),','.join(str(r['pages_after_fadvise'][1]) for r in s)])
table(['overlay 文件缓存控制','重新打开前无页驻留轮/3','暖重开 ms','清除后重开 ms','清除后驻留页逐轮'],rs)
add('使用各自文件的 POSIX_FADV_DONTNEED 和 mincore 查验 Linux 文件页缓存。带缓存控制的重开仍依赖 guest 文件系统和设备缓存，PSS 峰值只在采样拿到时保留。')
add()
add('## I/O 归因与成熟对照')
add()
rs=[]
for e in ('shadow','af3','kevy'):
    z=group(panel='probe',engine=e)
    rs.append([e,round_m((r['write_bytes']+r['pwrite_bytes'])/r['n'] for r in z),
     round_m((r['fdatasync']+r['fsync'])/r['n'] for r in z),round_m(r['sum_sync_wall_ns']/1e6/r['n'] for r in z)])
table(['overlay 四调用者诊断','应用写入 B/op','真实同步调用/op','跨线程累计同步墙钟 ms/op'],rs)
add('计数探针只在独立写阶段使用。累计同步时间允许重叠，不能作为单请求耗时或 CPU。影子每笔写一份编码值和一页根，全局根令四个调用者的同步串行。原版在同一阶段有自然合批。该差别解释为何设备单体上的覆盖优势没有直接转成四调用者胜出。')
add()
rs=[]
for site in (1,2):
    for e in ('lmdb','sqlite_wal_full'):
        z=group(panel='mature',site=site,engine=e)
        rs.append([site,e,z[0]['version'].split(':')[0],f(M(r['n']*1e9/r['wall_ns'] for r in z),0),
            f(M(r['cpu_ns']/r['n']/1000 for r in z)),f(M(r['grow_size'][1]/2**20 for r in z))])
table(['独立单调用者','库','版本','op/s','含 Python CPU µs/op','维护前 MiB'],rs)
add('LMDB 默认完整同步和 freelist，SQLite WAL + FULL、显式 checkpoint。均验证在线、关闭后重开及删除后的最终数据。LMDB 的可选 compact output 作为独立副本计时，不等同原地 checkpoint。')
add()
add('## 正确性与采用')
add()
cr=group(panel='crash');sg=[r for r in cr if r['kind']=='sigkill'];er=[r for r in cr if r['kind']=='eio']
assert len(sg)==24 and len(er)==8 and all(r['actual_ack']<=r['recovered']<=r['actual_ack']+1 for r in sg)
add(f"每台 release 单元与基线复用模块共 13 项通过。24 组 SIGKILL 全部完成跨键逐字节核验，共 {sum(r['actual_ack'] for r in sg)} 个 ACK 未丢失。shadow 有 {sum(r['actual_ack'] for r in sg if r['engine']=='shadow')} 个。8 个 I/O 故障覆盖部分页写、写根失败、同步前失败和实际同步完成后返回 EIO。原进程全部失败封闭。页重排序模型对两记录和根的差异扇区枚举旧/新组合。")
add()
add('保留 af3f425。固定槽的恢复和运行空间上界成立，64 B 单调用者正结果可作为有界状态的研究证据。四调用者 4 KiB 的竞争结果、固定根写放大、容量上限及损坏恢复合同阻止生产采用。若继续，最小问题是把已经就绪的多个变更放进同一已验证根，测根内实际批次、最长等待和恢复故障。独立探索先消除追加的区段成本也成立，但需把有界复用、可信提交和回收纳入全路径。')
add()
add('这两台设备为 guest 挂载。PMU 与 io_uring setup 返回 EPERM，Direct I/O 的样本只证明接口路径可用。实际掉电、块层顺序及同步完成定义需要目标设备、写缓存资料、独占及受控故障。')
write('RESULTS.md','\n'.join(a)+'\n')
names=['rounds.jsonl','identity.json','RESULTS.md']
if (p/'supplemental-tests.json').exists():names.append('supplemental-tests.json')
write('SHA256SUMS',''.join(f'{hashed_file(p/n)}  {n}\n' for n in names))
print('COLLECTED',len(rows),len(sg),len(er))

