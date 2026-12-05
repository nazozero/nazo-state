from pathlib import Path
import csv,json,gzip,statistics as st
D=Path(__file__).parent; out=[]; p=out.append
def table(header,rows):
 p('| '+' | '.join(header)+' |');p('|'+ '|'.join(['---']*len(header))+'|')
 for row in rows:p('| '+' | '.join(map(str,row))+' |')
 p('')
def read(d,f):return list(csv.DictReader((D/d/f).open()))
def q(x):return f"{float(x):,.0f}"
def pct(x):return f"{float(x)*100:.2f}%"
def panel(x):return (x['profile']=='4K-pipeline' and x['cmd']=='GET') or (x['profile']=='uniform-default' and x['cmd']=='SET_GET' and x['width']=='16384' and x['n']=='4')
p('# #120 命令顺序与完整操作成本复核\n')
p('保留 main 8c3179143f9427d931bff7b1e2d4f64a2d283e23。实际 PR 为 bddfb7b424e518f522e7e835e9aa3eb632f96068（accept），实验修订为 b87c9a96d7217786982df74ac4a5a8fb85f7736d（experiment）。两份完整面板独立运行。各自嵌入式对照使用同一个驱动 ELF 切换原泛型 Store 和候选 ByteStore。TCP 使用真实主线及相应候选服务。\n')
p('历史 94.61% 属于实验修订的原生 SET GET，同批 TCP GET 为 101.32%；专项分别为 99.02% 和 94.98%。以下是 gb1、bfk 本轮新测。绝对数值取各臂中位，百分比取同机同种子逐轮比的中位。\n')
a=read('accept','absolute.csv'); focus=[]; bad=[]
for name in ['accept','experiment']:
 rows=read(name,'absolute.csv');pairs=read(name,'pairs.csv')
 b=[x for x in rows if x['cmd']!='PERSIST' and int(x['pairs'])>=5 and x['ratio_qps'] and float(x['ratio_qps'])<.95]
 bad+= [dict(stage=name,**x) for x in b]
 ck=[json.loads(l) for f in (D/name/'raw').glob('*-boundary.jsonl.gz') for l in gzip.open(f,'rt')];assert all(x['status']=='OK' for x in ck)
 p(f"{name} 共 {len(rows)} 格、{len(pairs)} 对，{sum(int(x['correct']) for x in rows)} 对双臂回复及状态通过；Write/Sync 重开序列共 {len(ck)} 个成功步骤。剔除 PERSIST 后，至少 5 对且吞吐配对中位低于 95% 的有 {len(b)} 格。\n")
 for x in rows:
  if panel(x):focus.append([name,x['cmd'],q(x['base_qps']),q(x['new_qps']),pct(x['ratio_qps']),x['wins']+'/'+x['pairs']])
table(['源码','目标','主线 次/s','候选 次/s','配对比','胜/对'],focus)
def dump(n,rows):
 with (D/n).open('w',newline='') as f:
  v=csv.DictWriter(f,rows[0].keys(),lineterminator='\n');v.writeheader();v.writerows(rows)
dump('below-gate.csv',bad)
dump('target-rounds.csv',[dict(stage=s,**x) for s in ['accept','experiment'] for x in read(s,'pairs.csv') if panel(x)])
p('## 顺序、分配与复制\n')
p('同一个未插桩 ELF 的同一字节路径运行两次，第一次前静置 400 ms、第二次紧随其后，第二次比第一次快 15.13%；两边都静置 400 ms 后差值缩到 2.97%，两机方向相反。重放前八条命令时每条命令均使用新进程；相同起始静置条件下，重放后字节/泛型为 99.80%，直接进入为 97.60%，重放再静置为 98.81%。没有跨命令保留的引擎对象或进程堆。不能把历史 94.61% 精确分摊给命令名、分配器、缓存或调度。\n')
p('同一未插桩 ELF、同一键域、按臂各自静置并平衡顺序，短窗 16,384 操作得到 3,841,328 → 3,968,925 次/s，配对比 105.00%。长窗 262,144 操作为 10,677,334 → 10,421,056 次/s，配对比 94.38%，两机各 94.44%、93.83%。仅用排序噪声无法解释全部差距。\n')
p('借用输入的字节接口要让新值独立存活；两臂均为新值分配并复制 16 KiB、返回旧值、消费并释放。以下是两臂完全对称插桩，同 ELF 每八次抽一次，每格 12 轮。单位 ns，为各轮样本均值的中位数。延后半数键首次替换是诊断性干预。\n')
z=[json.loads(l) for f in D.glob('*-confirm.jsonl') for l in f.read_text().splitlines()]
t=[]
for cat in ['uniform-first-key','uniform-early-repeat','uniform-late-repeat','defer-late-first','defer-late-repeat']:
 v=[x for x in z if x['case']==cat]
 t.append([cat]+[' → '.join(f"{st.median(x[k] for x in v if x['arm']==arm):,.0f}" for arm in ['base','new']) for k in ['alloc_ns','copy_ns','drop_ns','total_ns']])
table(['键的阶段','分配 泛型 → 字节','复制','旧值释放','完整操作'],t)
p('首轮替换和成熟重复覆盖的成本不同。阶段探针会扰动吞吐，分项含计时成本，不用来直接分解未插桩 ELF 的全部差额。数据没有分离到某一条应删除的分配或复制。\n')
p('TCP GET 为每个服务实例的第一条命令。平衡前置流量及两臂间命令，四种条件的实验/主线配对比为 97.26%、96.44%、98.97%、96.67%。同一服务器 ELF 仅切换回复尾部的复制/向量发送，短窗为 2,667,497 → 2,637,725 次/s，配对 97.61%；放大到 65,536 键/操作为 3,006,832 → 2,921,908，97.86%。保持 4,096 键仅改变请求次数，真实主线 → 实验为 2,831,254 → 2,723,256（4,096 次，96.49%）及 4,049,948 → 3,934,885（65,536 次，97.13%）。上轮独立发送跟踪确认每 1,024 个 GET 少复制 512 KiB，同时两臂各发 128 次；整条 TCP 路径未取得可重复净收益。\n')
p('## 实际 #120 的 16 条命令\n')
p('各列为主线 → 实际 PR，每秒完成命令数。64 B 面板，嵌入式 8,192 键；TCP Memory 四服务核、四客户端核、16 连接、P1。MGET/MSET 为每条四键。\n')
t=[]
for cmd in 'GET SET DEL EXISTS GETDEL INCR SET_NX SET_XX SET_GET SETEX GETEX EXPIRE TTL PERSIST MGET MSET'.split():
 row=[cmd.replace('_',' ')]
 for prof,n in [('uniform-default','1'),('uniform-default','4'),('tail','16')]:
  x=next(x for x in a if (x['profile'],x['n'],x['cmd'],x['width'])==(prof,n,cmd,'64'));row.append(q(x['base_qps'])+' → '+q(x['new_qps']))
 t.append(row)
table(['命令','嵌入式 1 调用者','嵌入式 4 调用者','TCP'],t)
p('## GETDEL 与驻留空间\n')
table(['百万键值宽','主线服务 PSS MiB','PR 服务 PSS MiB'],[[x['width'],f"{float(x['base_server_pss_mib']):.2f}",f"{float(x['new_server_pss_mib']):.2f}"] for x in a if x['panel']=='size'])
p('实际 PR 的 16 KiB GETDEL 含旧值释放，1,024 键为 4,117,409 → 3,977,195 次/s，配对 97.22%；8,192 键为 3,362,969 → 3,356,784，配对 98.87%，两机方向相反。没有再次取得一致吞吐收益。小值四调用者 GETDEL 的结果见上表。\n')
p('## 裁决与证据\n')
p('维持 Draft。本轮没有修改生产代码。保留旧值移交、百万键驻留优势、全部回退及原 PERSIST 数据。TCP 减少复制和原生移出锁区的实验均不足以作为本次合并改动。若继续原生方向，最有区分力的控制是由真实调用者本已持有可移交的新缓冲时，另行比较拥有输入到拥有输出的完整操作；把借用输入的复制移出计时区会改变本次合同。\n')
p('完整绝对值及逐轮表见 accept/、experiment/；两目标逐轮见 target-rounds.csv；未过线场景见 below-gate.csv；同 ELF 控制的逐轮表见各 *-pairs.csv。共享宿主，缺少物理核独占及事件地址归属。时延只在原驱动样本门槛内报告。历史发送计数来自 c14ff66，当前吞吐随源码及 ELF 单独列示。')
(D/'REPORT.md').write_text('\n'.join(out)+'\n',encoding='utf8')
