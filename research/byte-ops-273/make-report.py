from pathlib import Path
import csv,statistics as st,json
from verify import stages,commits
from pairs import load
D=Path(__file__).parent; out=[]; p=out.append
def get(s,n='absolute'):return list(csv.DictReader((D/s/(n+'.csv')).open()))
def at(a,profile,cmd,n,width):
 return next(x for x in a if (x['profile'],x['cmd'],int(x['n']),int(x['width']))==(profile,cmd,n,width))
def q(v):return f'{float(v):,.0f}'
def pc(v):return f'{float(v)*100:.2f}%'
def absval(x):return q(x['base_qps'])+' → '+q(x['new_qps'])
def tab(cols,rows):
 p('| '+' | '.join(cols)+' |');p('|'+ '|'.join('---' for _ in cols)+'|')
 for x in rows:p('| '+' | '.join(map(str,x))+' |')
 p('')
def output(n,rows):
 with (D/n).open('w',newline='') as f:
  w=csv.DictWriter(f,rows[0].keys(),lineterminator='\n');w.writeheader();w.writerows(rows)
allbad=[];targets=[];summary=[]
for s,sha in zip(stages+['null'],commits+['identical main A/A']):
 a=get(s);b=[dict(stage=s,**x) for x in a if int(x['pairs'])>=5 and x['cmd']!='PERSIST' and x['ratio_qps'] and float(x['ratio_qps'])<.95];allbad+=b
 primes=[at(a,*k) for k in [('uniform-default','SET_GET',4,16384),('4K-pipeline','GET',16,4096),('uniform-default','GETDEL',4,16384)]]
 summary.append([s,(sha[:8] if s!='null' else '8c317914 A/A'),len(b),*[pc(x['ratio_qps']) for x in primes]])
 for z in get(s,'pairs'):
  if any(all(x[k]==z[k] for k in 'panel profile cmd n width space pipe cores'.split()) for x in primes):targets.append(dict(stage=s,**z))
output('target-rounds.csv',targets);output('below-gate.csv',allbad)
a=get('seventh');bad=[x for x in allbad if x['stage']=='seventh'];null=[x for x in allbad if x['stage']=='null']
p('# #120 完整命令面板与所有权修订\n')
p('生产 8c3179143f9427d931bff7b1e2d4f64a2d283e23，原 PR bddfb7b424e518f522e7e835e9aa3eb632f96068。最终工程分支 '+commits[-1]+'。每个完整面板 363 格、2,102 对，统计包含回复和结束状态；另存 12 个 Write/Sync 交叉重开步骤。仅运行 Nazo-State。\n')
p(f"阶段性裁决：最终版本在排除 PERSIST 后仍有 {len(bad)} 个至少五对的格低于既有 95% 吞吐线；主线同 ELF 自身对照相同算法有 {len(null)} 格低于该线。全部不利轮次保留。自比不能替代实际候选比较。\n")
tab(['完整面板','源码','低于门槛格数','16 KiB 四调用者 SET GET','4 KiB P16 GET','16 KiB 四调用者 GETDEL'],summary)
p('绝对值取各臂中位；百分比取同机同种子逐轮比的中位。独立面板的主线绝对值各自计算。短 P16 面板仅有 256 个批次样本，沿用原 1,000 样本 P99 门槛。\n')
p('## 工程路径\n')
p('第一版在锁外准备超出紧凑行容量的新值，统一 MemoryMap 及 update 的已有所有权移交，不修改保留输入的调用合同。第二版以 Vec 保存堆行长度与容量，保留有界扩展，消除备用空间的预清零；条件 SET 直接消费借用输入。第三版合并定位与可见性查找，并改变分片布局。第四版在已定位的紧凑表内完成条件更新，Memory 服务共享读取期限。第五版为有界多键读取移除临时路由/保护向量的堆分配。第六版 GETEX 在一个写保护下只更新期限并交付原值，保留超界回复失败时的原状态。第七版恢复原保护字与表的物理放置并保留逻辑修订，额外三臂控制见 placement-pairs.csv。编译器、分配器和原生泛型 Store 实现不变。\n')
p('## 最终 16 条命令\n')
p('主线 → 工程候选，单位次/s。64 B，嵌入式 8,192 键，TCP 四服务核 + 四客户端核、16 连接、P1，每轮 131,072 条。MGET/MSET 每条四键。\n')
rows=[]
for c in 'GET SET DEL EXISTS GETDEL INCR SET_NX SET_XX SET_GET SETEX GETEX EXPIRE TTL PERSIST MGET MSET'.split():
 rows.append([c.replace('_',' ')]+[absval(at(a,pr,c,n,64)) for pr,n in [('uniform-default',1),('uniform-default',4),('tail',16)]])
tab(['命令','嵌入式 1 调用者','嵌入式 4 调用者','TCP'],rows)
p('## 重点场景与空间\n')
tab(['场景','主线 次/s','工程候选 次/s','配对比','胜轮/总轮'],[[x['profile']+' '+x['cmd'],q(x['base_qps']),q(x['new_qps']),pc(x['ratio_qps']),x['wins']+'/'+x['pairs']] for x in [at(a,*k) for k in [('uniform-default','SET_GET',4,16384),('uniform-default','GETDEL',4,16384),('4K-pipeline','GET',16,4096),('zipf-default','EXISTS',4,64),('uniform-default','GETEX',1,64),('uniform-default','INCR',1,64)]]])
tab(['活键数','值 B','主线服务 PSS MiB','候选服务 PSS MiB'],[[x['space'],x['width'],f"{float(x['base_server_pss_mib']):.2f}",f"{float(x['new_server_pss_mib']):.2f}"] for x in a if x['panel']=='size'])
p('## 有界因果证据\n')
p('同一诊断 ELF，应用已经生成完整新 Vec 时，原泛型、借用接口再复制、MemoryMap 直接移交分别为 9,810,312、7,165,530、9,835,627 次/s。直接移交对重复制的配对中位 129.13%，对泛型 102.85%。三臂均生成 16 KiB 内容、持有独立旧值、消费并释放，最后核对完整字节。原 16 命令面板继续用借用输入。同步屏障计时与这组 Memory 测试无关。\n')
p('额外 API 对照与正式门分开。GETEX 的兼容驱动用完整新值表达改期，再返回独立旧值；新入口仍返回完整旧字节，原缓冲保留在库内，只改期限。单个命令的 API 进步不会覆盖旧入口退化。\n')
g=load('api7')
tab(['工程提交的新 API 同 ELF','泛型','字节兼容 API','字节元数据 API','新 API/泛型配对比'],[[k,*[q(st.median(v[m]['qps'] for i,v in g.items() if i[0]==k)) for m in ['nazo','bytes_legacy','bytes']],pc(st.median(v['bytes']['qps']/v['nazo']['qps'] for i,v in g.items() if i[0]==k))] for k in sorted(set(i[0] for i in g))])
g=load('placement')
tab(['布局单变量控制','主线','原诊断紧邻放置','恢复原分隔','分隔/紧邻配对比'],[[k,*[q(st.median(v[m]['qps'] for i,v in g.items() if i[0]==k)) for m in ['base','packed','separated']],pc(st.median(v['separated']['qps']/v['packed']['qps'] for i,v in g.items() if i[0]==k))] for k in sorted(set(i[0] for i in g))])
p('分片布局控制同时影响重链接生成的 ELF，未取得硬件事件的地址归属。不能据此断言某一物理缓存一致性事件为根因。执行环境为八逻辑 CPU 配额的共享 x86_64 主机。基准的暂停、顺序和首次覆盖限制继承 a9226e40。\n')
p('325 个场景满足吞吐判定条件。候选低于线的 17 格与主线自比低于线的 13 格只有 1 格重合（四调用者 16 KiB DEL）。主线自比的单调用者 64 B GETEX 为 99.88%，热点 EXISTS 为 103.79%；候选这两格均六轮全输。没有业务流量分布收据，无法估算这两种组合在生产中的出现频率。\n')
p('当前决策为保留 main 8c317914，保留工程分支供拆分审查。两个目标过线和确认省去的复制都不足以覆盖上述重复差距。期限操作对小值的固定成本及紧凑查表在热点上的剩余成本尚未得到唯一物理归因。\n')
p('## 最终未过线格\n')
tab(['场景','命令','调用者/连接','字节','主线 → 候选 次/s','配对比','胜/总'],[[x['profile'],x['cmd'],x['n'],x['width'],absval(x),pc(x['ratio_qps']),x['wins']+'/'+x['pairs']] for x in bad])
p('完整时间、样本门、CPU、PSS、RSS、逐轮数据及回复校验在各阶段 absolute.csv、pairs.csv、raw/；同一元素的 GETEX 只在新 API 表中采用新入口。未修改正式面板以使结果过线。Linux release 测试及源清单、ELF 身份见 identity.json；强可靠性仍由旧 Write/Sync 实现承担。')
(D/'REPORT.md').write_text('\n'.join(out)+'\n',encoding='utf8')
