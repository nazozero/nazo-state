from pathlib import Path
import csv,json,gzip,statistics as s,sys,hashlib,shutil,subprocess,re
D=Path(__file__).resolve().parent
def rows(stage):return list(csv.DictReader((D/stage/'absolute.csv').open()))
def cells(stage):return {(r['panel'],r['profile'],r['cmd'],r['n'],r['width']):r for r in rows(stage)}
def mk(r,phase):
 return float(r[phase+'_qps'])
def t(*c):return '| '+' | '.join(map(str,c))+' |'
cmds='GET SET DEL EXISTS GETDEL INCR SET_NX SET_XX SET_GET SETEX GETEX EXPIRE TTL PERSIST MGET MSET'.split()
C=cells('post')
def mainrow(r):
 return f"{mk(r,'base'):,.0f} → {mk(r,'new'):,.0f}"
lines=['# #120：4 KiB Pipeline GET 与 16 KiB 嵌入式 SET GET','','**裁决：保留 Draft #120 的 bddfb7b，实验修订 b87c9a9 不进入 main。** 参照主线 8c3179143f9427d931bff7b1e2d4f64a2d283e23。PERSIST 的性能回退完整保留，并从本次吞吐阻断统计排除。','', '## 对照与归因','',
'两台指定机器 gb1/bfk。持有原始 ELF 重测 bddfb7b，再用同一版本的客户端、工作量、CPU 预算和配对顺序测实验修订。冻结源码、实际 ELF 和构建收据见 REPRODUCE.md。原生主线在同一接口驱动内使用原泛型 Store；TCP 主线复用原服务器二进制。原生和 TCP 均只运行 Nazo-State。',
'', '历史完整面板的两项吞吐配对比分别为 0.872 和 0.908。同 ELF 复测的完整命令面板分别为 0.9682 和 0.9669；单项六轮/机分别为 0.998 和 1.001。不同观测都保留。当前结果不能把原来两次跌幅归给具体物理机制或共享主机。',
'', 'GET 的 RESP 顺序编码原本将值复制进每连接的 tx，然后在原有 32 KiB 界限冲刷。对 16 个 4 KiB GET 的 pipeline，输出总计 65,680 B，正常会触发两个发送。实验在应当冲刷的最后一个 GET 上，用现有输出前缀、头、借用值和终止符执行一次向量发送。短写或 EAGAIN 时，未交付的借用字节转成连接所有。独立 Linux 发送跟踪 1,024 个 GET，共发 4,203,520 B，两臂都发了 128 次；新路径有 524,288 B 直接来自受保护的值。它消除了部分回复复制，没有消除一次发送。该跟踪是另外的单连接正常写完控制，不冒充 16 连接压测的系统调用计数。',
'', '字节 SET GET 原先在持有写锁时从借用输入构造新的 Box，再移交旧缓冲；泛型驱动在调用 insert 前克隆新值。实验将超出紧凑行容量的短键值在入锁前准备，直接查找堆行、交换所有权，保留过期状态及同步返回的旧值。另建仅将复制挪回锁内的控制；同一算法不同 ELF，以及同一诊断 ELF 的运行时位置控制分别记录。锁外准备依然需要一次新值分配和一次输入复制。其他普通读写、TTL、写后恢复及分配器保持原合同。',
'','## 两项主要负载的绝对结果','',t('面板 (12 对专项，6 对全表)','命令','主线 次/s','受测 次/s','逐轮中位比'),t('---','---','---:','---:','---:')]
keys=[('tcp','4K-pipeline','GET','16','4096'),('embedded','uniform-default','SET_GET','4','16384')]
for stage in ['pre','post']:
 for k in keys:
  r=cells(stage)[k];lines.append(t(stage+' 全表',k[2],f"{mk(r,'base'):,.0f}",f"{mk(r,'new'):,.0f}",f"{float(r['ratio_qps']):.4f}"))
def group(phase):
 d={}
 for f in sorted(D.glob('*-'+phase+'.jsonl')):
  for x in map(json.loads,f.read_text().splitlines()):
   k=x['work'],x['host'],x['r']; assert x['arm'] not in d.setdefault(k,{}); d[k][x['arm']]=x
 return d
focus=[]
for phase in ['baseline','gate','position','lock']:
 d=group(phase)
 for (work,host,r),arms in sorted(d.items()):
  row=dict(phase=phase,work=work,host=host,round=r)
  for a,x in arms.items():
   for k in ('qps','cpu_us','server_cpu_us','client_cpu_us','p99_us','hold_ns','wait_ns','samples','verified','count','seed'):
    if x.get(k) is not None:row[a+'_'+k]=x[k]
  for a in arms:
   for b in arms:
    if a!=b:row[a+'_over_'+b]=arms[a]['qps']/arms[b]['qps']
  focus.append(row)
 if phase in ['baseline','gate']:
  for work in ('get','get-long','rmw','getdel'):
   arm='prior' if phase=='baseline' else 'new'
   v=[a for k,a in d.items() if k[0]==work];assert len(v)==12
   med=lambda a:s.median(t[a]['qps'] for t in v)
   lines.append(t(phase+' 专项',work,f"{med('base'):,.0f}",f"{med(arm):,.0f}",f"{s.median(t[arm]['qps']/t['base']['qps'] for t in v):.4f}"))
def emit(p,rr):
 with p.open('w',newline='',encoding='utf-8') as f:
  w=csv.DictWriter(f,list(dict.fromkeys(k for r in rr for k in r)),lineterminator='\n');w.writeheader();w.writerows(rr)
emit(D/'focus-pairs.csv',focus)
locks=[r for r in focus if r['phase']=='lock']
if locks:
 lines+=['', '同 ELF 每 32 次抽一次样，共 '+str(sum(r['inside_samples']+r['outside_samples'] for r in locks))+' 个临界区样本。各轮平均持锁时间再取中位，锁内复制 '+f"{s.median(r['inside_hold_ns'] for r in locks):.1f}"+' ns，锁外准备 '+f"{s.median(r['outside_hold_ns'] for r in locks):.1f}"+' ns。原始等待时间、带探针吞吐和未插桩吞吐分别保留。']
lines+=['','## 16 条命令','', '各臂吞吐绝对中位，单位次/s，主线 → 本轮实验修订。嵌入式 8,192 键/64 B，TCP 4 服务核 + 4 客户端核、16 连接、P1、每轮 131,072 命令。MGET/MSET 每条四键。', '',t('命令','嵌入式 1 调用者','嵌入式 4 调用者','TCP Memory'),t('---','---:','---:','---:')]
for c in cmds:lines.append(t(c.replace('_',' '),*[mainrow(C[k]) for k in [('embedded','uniform-default',c,'1','64'),('embedded','uniform-default',c,'4','64'),('tcp','tail',c,'16','64')]]))
lines+=['','## 完整边界','',t('值 B','主线服务 PSS (MiB)','修订服务 PSS (MiB)'),t('---:','---:','---:')]
for w in ['31','64','81']:
 r=C['size','million-new-instance','GET','16',w];lines.append(t(w,*[f"{float(r[a+'_server_pss_mib']):.2f}" for a in ['base','new']]))
bad=[r for r in C.values() if int(r['pairs'])>=5 and r['ratio_qps'] and float(r['ratio_qps'])<.95 and r['cmd']!='PERSIST'];assert bad
allr=rows('post')
lines+=['',f"最终 {len(allr)} 个场景，{sum(int(r['pairs']) for r in allr)} 对，{sum(int(r['correct']) for r in allr)} 对通过回复和状态检查。排除 PERSIST 后，至少五对的场景中仍有 {len(bad)} 个吞吐配对中位未达 0.95。以下逐格列出；CPU、PSS、所有尾延迟、PERSIST、开放负载等见完整表。", '', t('路径','场景','命令','调用者','字节','主线 次/s','修订 次/s','配对比'),t(*(['---']*8))]
for r in bad:lines.append(t(*[r[k] for k in ['panel','profile','cmd','n','width']],f"{mk(r,'base'):,.0f}",f"{mk(r,'new'):,.0f}",f"{float(r['ratio_qps']):.4f}"))
lines+=['','[完整绝对表](post/absolute.csv) · [2,102 对逐轮表](post/pairs.csv) · [专项逐轮结果](focus-pairs.csv) · [原 ELF 面板](pre/absolute.csv) · [复现方法](REPRODUCE.md)。Linux release 188 通过、9 项按项目设置忽略。未认证真实掉电、长期稳定性、物理核独占或竞品性能。']
lines+=['','gb1 的三臂 gate 专项 15:54:31.453–15:54:39.965；另行运行的发送跟踪 15:54:37.712–37.820 在其中重叠了 108 ms，编译该跟踪库也与此短窗邻近。保留全部轮次，不用专项单独签署吞吐。两次完整面板均未运行该探针。']
(D/'REPORT.md').write_text('\n'.join(lines)+'\n',encoding='utf-8')
print('non-PERSIST blocked',len(bad));print('boundary',[(x,sum(1 for f in (D/x/'raw').glob('*boundary*') for l in gzip.open(f,'rt') if json.loads(l)['status']=='OK')) for x in ['pre','post']])
