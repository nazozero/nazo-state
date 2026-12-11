#!/usr/bin/env python3
"""Render bounded tables and order counterexample from the independently audited receipt."""
from pathlib import Path
import json,csv,statistics,hashlib
D=Path(__file__).resolve().parent
R=json.loads((D/'receipt.json').read_text())
assert R['valid'] and R['checks']==11849651 and not R['errors']
def change(v): return (v-1)*100
def f(v): return f'{change(v):+.3f}%'
def write_csv(name,rows):
 with (D/name).open('w',newline='') as out:
  w=csv.DictWriter(out,fieldnames=list(rows[0]),lineterminator="\n");w.writeheader();w.writerows(rows)
rows=[]
for c in R['panels']['ab']['main']['cases']:
 m=c['paired_medians']; a={k:c[k] for k in ['path','mode','workload']}
 a.update({k+'_delta_pct':change(m[k]) for k in ['commands_per_second','cpu_ns_per_op','total_cpu_ns_per_op','p99_us','rss_kib','pss_kib']})
 a.update({arm+'_'+key:c[arm+'_medians'][key] for arm in ['parent','peer'] for key in ['commands_per_second','cpu_ns_per_op','p99_us']})
 a.update(faster_pairs=c['faster_pairs'],less_cpu_pairs=c['less_cpu_pairs'],all_samples_at_least_10000=c['all_samples_at_least_10000'],minimum_samples=min(z[k] for z in c['sample_counts'] for k in ['parent_samples','peer_samples']))
 rows.append(a)
write_csv('main-30-cases.csv',rows)
con=[]
for c in R['panels']['ab']['concurrent']['cases']:
 m=c['paired_medians'];a=dict(c['case'])
 for lane in ['ordinary','lua']:
  for key in ['commands_per_second','p99_us']: a[lane+'_'+key+'_delta_pct']=change(m[lane+'.'+key])
  a[lane+'_all_samples_at_least_10000']=all(p[arm][lane+'.samples']>=10000 for p in c['pairs'] for arm in ['parent','peer'])
  a[lane+'_minimum_samples']=min(p[arm][lane+'.samples'] for p in c['pairs'] for arm in ['parent','peer'])
 a['total_cpu_ns_per_total_op_delta_pct']=change(m['total_cpu_ns_per_total_op'])
 a['server_cpu_ns_per_total_op_delta_pct']=change(m['server_cpu_ns_per_total_op'])
 a['after_measure_target_pss_kib_delta_pct']=change(m['after_measure.target.pss_kib'])
 con.append(a)
write_csv('concurrent-6-cases.csv',con)
st=[]
for c in R['panels']['ab']['startup']['cases']:
 m=c['paired_medians'];a=dict(c['case']); e=a['path']=='embedded'
 keys=['runtime_construction.wall_ns','runtime_construction.cpu_ns','memory_after_runtime.pss_kib','memory_after_runtime.threads'] if e else ['spawn_to_public_ready_ns','lifetime_children_cpu_seconds','pss_kib','threads']
 a.update(wall_scope=keys[0],wall_delta_pct=change(m[keys[0]]),cpu_scope=keys[1],cpu_delta_pct=change(m[keys[1]]),pss_scope=keys[2],pss_delta_pct=change(m[keys[2]]),thread_ratio=m[keys[3]],paired_observations=6,reported_p99=False)
 st.append(a)
write_csv('startup-6-cases.csv',st)
orders=['peer-first','parent-first']*3
O={'case':{'path':'tcp','mode':'memory','workload':'get'},'orders':orders,'interpretation':'The original frozen pooled-median AA gate passed; actual same-ELF throughput follows execution order in all six pairs. This is not reliable evidence for a code-causal GET gain. No old gates or data were changed; the unstarted demand study adds both order-stratum medians prospectively.','panels':{}}
for panel in ['aa','ab']:
 c=next(c for c in R['panels'][panel]['main']['cases'] if all(c[k]==v for k,v in O['case'].items()))
 O['panels'][panel]={'faster_peer_pairs':c['faster_pairs'],'metrics':{}}
 for name in ['commands_per_second','cpu_ns_per_op','total_cpu_ns_per_op','p99_us']:
  v=c['paired_ratios'][name]
  O['panels'][panel]['metrics'][name]={'paired_ratios':v,'pooled_median':statistics.median(v),'peer_first_median':statistics.median(v[0::2]),'parent_first_median':statistics.median(v[1::2])}
 O['panels'][panel]['second_execution_faster_pairs']=sum(v<1 if order=='peer-first' else v>1 for v,order in zip(c['paired_ratios']['commands_per_second'],orders))
assert O['panels']['aa']['second_execution_faster_pairs']==6
(D/'order-counterexample.json').write_text(json.dumps(O,indent=2,sort_keys=True)+'\n')
M=[]
for c in R['panels']['ab']['main']['cases']:
 m=c['paired_medians'];mark='' if c['all_samples_at_least_10000'] else ' †'
 M.append('| '+ ' | '.join([c['path'],c['mode'],c['workload'],f(m['commands_per_second']),f(m['cpu_ns_per_op']),f(m['total_cpu_ns_per_op']),f(m['p99_us'])+mark,str(c['faster_pairs'])+'/6'])+' |')
C=[]
for c in con:
 mark='' if c['ordinary_all_samples_at_least_10000'] else ' †'
 C.append('| '+ ' | '.join([c['mode'],c['protocol'],f"{c['ordinary_commands_per_second_delta_pct']:+.3f}%",f"{c['ordinary_p99_us_delta_pct']:+.3f}%"+mark,f"{c['lua_commands_per_second_delta_pct']:+.3f}%",f"{c['total_cpu_ns_per_total_op_delta_pct']:+.3f}%"])+' |')
S=[]
for c in st:
 S.append('| '+ ' | '.join([c['path'],c['mode'],c['wall_scope'],f"{c['wall_delta_pct']:+.3f}%",c['cpu_scope'],f"{c['cpu_delta_pct']:+.3f}%",f"{c['pss_delta_pct']:+.3f}%",str(c['thread_ratio'])])+' |')
P=[]
for i,order in enumerate(orders):
 P.append(f"| {i+1} | {order} | {O['panels']['aa']['metrics']['commands_per_second']['paired_ratios'][i]:.6f} | {O['panels']['ab']['metrics']['commands_per_second']['paired_ratios'][i]:.6f} |")
sens=[]
for c in R['panels']['aa']['main']['cases']:
 for metric,limit in [('commands_per_second',.05),('cpu_ns_per_op',.05),('p99_us',.15)]:
  vals=c['paired_ratios'][metric]; groups=[statistics.median(vals[0::2]),statistics.median(vals[1::2])]
  if any(abs(x-1)>limit for x in groups):
   sens.append({'path':c['path'],'mode':c['mode'],'workload':c['workload'],'metric':metric,'pooled':statistics.median(vals),'even_index_stratum_median':groups[0],'odd_index_stratum_median':groups[1]})
(D/'all-main-order-sensitivity.json').write_text(json.dumps({'cases_screened':30,'metrics_screened':90,'original_gate_altered':False,'scope':'Posthoc descriptive sensitivity only; no reclassification or removal of original measurements. Index strata map to opposite execution orders under the frozen case plan.','observations':sens},indent=2)+'\n')

report='''# Session D — completion-count full-feature performance audit

## 结论与交付范围

原 frozen completion-count 研究已经完整运行结束，原协议的所有 A/A median 门均通过，随后执行了完整 A/B。独立指标审计通过 **11,849,651 项断言，0 错误**。这证明数据满足原冻结协议与所列数学/生命周期约束，**不能直接证明 completion-count 是全链路性能改进**。当前交付判断为 **HOLD，不以性能理由建议整体采用**。

最显著的 TCP Memory GET 表面提升为 +9.767%，但只在 3/6 对中更快；同一 ELF 的 A/A 六对均是后运行者更快，足以否定把该汇总提升直接归因于代码的解释。其余 TCP 主格大多接近零，部分吞吐或 CPU 退化；混合连接结果也没有一致的吞吐、尾延迟与 CPU 优势。嵌入式 FCALL 的约 1%–2% 差异来自完整冻结构建的比较，嵌入式执行不走 TCP reactor，因此不能解释为 reactor pending counter 的直接热路径收益。

产品正确性、实际 batch=2 owner 事件与性能结论分开交付。`completion-owner-audit/` 中真实 owner 补充确实验证了 2→1→0 排空；它不消除性能噪声，也不是任意交错/崩溃证明。没有重跑、挑选配对、丢弃不利格，亦没有从 A/B 中扣减 A/A 数值。

## 固定对象与实际规模

- common parent: `e87a0011000a51d958f6ed5e1c817c24e2a9faba`
- candidate: `d5d228eece661e71526b4154a62ac390d3458260`
- actual study: `9a43a86c39b691f3a05aa5b045ea42990ca7da20`
- run: <https://github.com/nazozero/nazo-state/actions/runs/48813408572>
- artifact: `16546492237`, `completion-count-full-feature-lifecycle`
- raw ZIP: 145,248,349 bytes; SHA256 `c787f2c6f8242def7c989f707ffb0065a8bcb6cc46b0a98612cc95a8d285c59c`
- 4,603 archive members; 685,257,659 uncompressed bytes. 原包保存于外部 evidence 目录；不将大型原包或 ELF 复制到源码树。
- 30 主格 × 6 对 × 2 arms × AA/AB = **720 主窗口**；6 并发格同样配对 = **144 并发窗口**；另 **144 冷启动观测**。共 864 个性能窗口及 144 个启动观测。
- 主窗 min 5s AND 1,000 samples；并发使用共同至少 5s deadline，各 lane 至少 1,000 samples。单 lane 因开始稍晚，active time 可略小于 5s，但结束必须越过共同 5s 边界。此点按原 runner 协议审计，并非运行后放宽门。
- 原研究为旧完整 features 与实际 O3 / LTO off / debug=0 / CGU=128 配置；不是最新 A 的 10 features / 默认 ThinLTO 配置。新按需研究单独冻结新配置。
- 所有 AA main/extra 分析完成后才开始任意 AB。AA 主窗：15:44:10–16:14:24 UTC；AB extra 16:14:35 开始，AB 主窗 16:20:43–16:50:57；整体 manifest 16:51:24 UTC 完成。

## 30 主格结果

表中均为六个逐对 candidate/parent 比值的 median 后转换百分比，而非两个总体 median 相除。吞吐正值更快；CPU、P99 正值更高。`CPU/op` 在 TCP 是服务进程，在嵌入式是该唯一进程；`family CPU/op` TCP 包含服务与驱动，嵌入式不重复计入自身。绝对 parent/peer median、样本数和内存比例见 `main-30-cases.csv`，六对完整原值见 `receipt.json`。

`†` 表示至少一个相关窗口不足 10,000 个样本，P99 仅如实描述，不能作为充分尾部改进证据。每个面板 360 主窗中 **156 个不足 10,000 样本**。

| path | mode | workload | T | CPU/op | family CPU/op | P99 | faster pairs |
|---|---|---|---:|---:|---:|---:|---:|
'''+ '\n'.join(M)+'''

## 原协议通过仍不能排除的执行顺序反例

下表是 TCP Memory GET 原始六对吞吐比例。AA 两臂是同一 ELF，比例不是代码效果。顺序平衡没有自动消除本次强烈的先后效应：AA 每对都是后运行者更快，而总体 median 仍落在原 ±5% 门内。

| pair | execution order | AA peer/parent T | AB candidate/parent T |
|---|---|---:|---:|
'''+ '\n'.join(P)+f'''

AA 总 median = {O['panels']['aa']['metrics']['commands_per_second']['pooled_median']:.6f}，peer-first 层 = {O['panels']['aa']['metrics']['commands_per_second']['peer_first_median']:.6f}，parent-first 层 = {O['panels']['aa']['metrics']['commands_per_second']['parent_first_median']:.6f}。原数据、原门和原 complete 状态保持不变。`order-counterexample.json` 还保留两面板的 server/family CPU 与 P99 六对值。尚未证明具体物理原因，不能把 CPU 拓扑、缓存或频率猜测当成结论。

从该反例继承到**尚未开始采样**的 on-demand 研究：所有 AA 主指标须同时通过总 median 与 parent-first、peer-first 两层 median，沿用原阈值和样本量；S 每层 3 对，C/I 每层 12 对。该变更已经加入反证控制，在真实新数据出现之前冻结；不追溯改写旧研究。

## 普通连接与 Lua 并发

以下为两连接共同窗口。普通连接执行 GET，Lua 连接执行 256-iteration EVAL 并产生一次 INCR。family CPU 以两个连接总完成量为分母。全部 72 个 Lua lane / 面板不足 10,000 样本，因此这里不突出 Lua P99；普通连接另 24 个 Sync lane / 面板不足 10,000。

| mode | RESP | ordinary T | ordinary P99 | Lua T | family CPU / total op |
|---|---|---:|---:|---:|---:|
'''+ '\n'.join(C)+'''

Memory/Write 普通连接 P99 有升有降；Sync RESP3 普通吞吐 −1.830%、Lua 吞吐 −1.109%，不能只展示 Write RESP2 Lua +1.234%。本轮是已经激活 Lua 后的暖并发，不能回答首次启用 Lua 时的普通连接排队代价。

## 冷启动、内存与资源

每格六个冷启动配对，只报告实际原值及 median/min/max，不推算冷启动 P99。下表 embedded wall/CPU 仅为 runtime construction；TCP wall 为 spawn→public ready，CPU 为子进程全生命周期，二者范围不同，不能互相合并或视作同一首个业务 ACK 指标。

| path | mode | wall scope | wall Δ | CPU scope | CPU Δ | phase PSS Δ | thread ratio |
|---|---|---|---:|---|---:|---:|---:|
'''+ '\n'.join(S)+'''

此 completion-count 候选没有删除 worker 线程；实际配对 thread ratio 均为 1。PSS/RSS 单格小幅变化及冷构建差异并不等于结构性的零 Lua 资源成本；全部阶段内存、六对值保存在完整收据。下一项按需初始化候选另外改变资源生命周期，必须独立验证首调用与关闭成本。

## 正确性、恢复及证据边界

此文件为独立指标审计；另附 source/build/oracle 审计已由隔离原件审计 run 48837758987 闭合：7,282 检查、0 failures，原 ZIP 及六个性能 ELF（每 arm server/driver/startup）均在隔离 runner 逐字节重算。四个公共 oracle 的实际输出与源码均核验，但其 ELF 与 runtime rlib 本体不在原包，不能将 runner 记载的 hash 宣称为独立字节证明。本机仅取 9,595 字节独审小包，未在共享实验机器读这六个大 ELF。原独立收据 SHA256 为 548587e369c2f48ef28bdf951efd34523d20dd44d94fbe191b2b84ad0d4e3fa1，详见相邻 source/REPORT.md。

主性能 Embedded Write/Sync 包含正常 native-store close/reopen；**主 TCP durable 格由外部 owner 管理服务，没有逐格重开，两个 reopen 字段均为 null**。额外 concurrent Write/Sync 包含 owned server 的正常 shutdown/reopen 与原始回复核验。公共 oracle 含 RESP2/3×Memory/Write/Sync 正常脚本/函数回复及正常关闭/重开；不覆盖物理断电/崩溃持久化，也不能以这些测试推断所有错误、read-only 或任意 completion 交错均已验证。

FCALL calls 主格每脚本 32 次 INCR，最终值按 `(samples+33)*32`；EVALSHA loop 为 10,000 iterations 的纯计算循环。并发格每 EVAL 一次 INCR。审计逐格核公式、原始直方图质量、nearest-rank P99、PID/CPU 去重、时间顺序、完整面板与冻结 AA 门，不替换它们的实际工作量。

## 审计实现与保留反例

`audit_measurements.py` 独立重算原包中的记录，不调用 producer analyzer。最终 `receipt.json` 为 11,849,651 检查、0 错误；ZIP 所有成员 CRC 检查通过。为便于复查，保留第一版审计器和失败收据：它误要求每个 lane 的 active time 均至少 5s，在 3,975,613 检查后拒收真实 shared-deadline 数据。修正为原协议的 shared elapsed / lane finish 边界后重审；22 个 AA、19 个 AB lane 的 active time 略低于 5s，但全部 finish 越过共同 5s 边界。原数据、runner、门与产品未更改。详见 `AUDITOR-CORRECTION.md`。

`render_report.py` 仅从最终独立收据渲染 CSV、完整表及顺序反例，不重复采样。原始失败的 ordinary study Clippy 8-argument 证据及纯工具维护分支保留；实际性能 run 仍归属原 study SHA，不伪装为维护 SHA 的重跑。
'''
report += "\n## 补充：完整主格顺序敏感性与观测 CPU 分区\n\n为避免只挑一个反例，对原 AA 的全部 30 主格、吞吐/服务 CPU/P99 共 90 个指标做同一后验描述检查。只有 TCP GET 的 Memory/Write/Sync 三格、共九项出现至少一个轮次奇偶分组 median 超出原 pooled gate 的数值界限；它们的原 pooled gate 仍通过。分组仅解释稳健性，不改写原验收、不删数据。完整值在 `all-main-order-sensitivity.json`。\n\n原 manifest 的 guest cpuinfo 显示 CPUs 0/1 属于 package 0 / core 0，CPUs 2/3 属于 package 0 / core 1；原 server 使用 0/1/2、driver 使用 3，跨角色共享后一个观测核心组。`observed-cpu-partition.json` 和可复现提取器记录原字段摘要及逐 CPU 映射。这不证明它是执行顺序现象的原因，也不证明云宿主的实际物理布局。尚未采样的 on-demand 协议事前改为按实际 sysfs 整核心组分区，并保留独立 AA 顺序层门。旧 completion/cache 数据及协议保持原样。\n"
(D/'REPORT.md').write_text(report)
summary={'rows':{'main':len(rows),'concurrent':len(con),'startup':len(st)},'counterexample':{'aa_second_execution_faster_pairs':O['panels']['aa']['second_execution_faster_pairs'],'aa_pooled_median':O['panels']['aa']['metrics']['commands_per_second']['pooled_median']},'files':{p.name:{'bytes':p.stat().st_size,'sha256':hashlib.sha256(p.read_bytes()).hexdigest()} for p in [D/'REPORT.md',D/'main-30-cases.csv',D/'concurrent-6-cases.csv',D/'startup-6-cases.csv',D/'order-counterexample.json',D/'all-main-order-sensitivity.json']}}
assert (len(rows),len(con),len(st))==(30,6,6)
(D/'render-receipt.json').write_text(json.dumps(summary,indent=2,sort_keys=True)+'\n')
print(json.dumps(summary))
