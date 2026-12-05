import csv,sys,statistics,json
from pathlib import Path
D=Path(__file__).parent;stage=sys.argv[1]
def read(n,file='absolute'):return list(csv.DictReader((D/n/(file+'.csv')).open()))
def select(rows,prof,cmd,n,w):
 return next(x for x in rows if (x['profile'],x['cmd'],int(x['n']),int(x['width']))==(prof,cmd,n,w))
def q(x):return f"{float(x):,.0f}"
def pct(x):return f"{float(x)*100:.2f}%"
a=read(stage);pairs=read(stage,'pairs')
eligible=[x for x in a if int(x['pairs'])>=5 and x['cmd']!='PERSIST' and x['ratio_qps']]
bad=[x for x in eligible if float(x['ratio_qps'])<.95]
out=[];p=out.append
p(f'# 两机 Nazo-State 完整面板 {stage}\n')
p(f'候选对照生产 8c317914。{len(a)} 个场景，{len(pairs):,} 对；{len(eligible)} 格有足够吞吐样本，排除已获准仅保留数据的 PERSIST。{len(bad)} 格配对中位低于 95%。两臂各取绝对吞吐中位，百分比则先逐轮相除再取中位。吞吐单位均为次/s。\n')
p('|命令（64 B）|嵌入式 1 调用者 主线 → 候选|嵌入式 4 调用者 主线 → 候选|TCP 16 连接 P1 主线 → 候选|')
p('|---|---:|---:|---:|')
for c in 'GET SET DEL EXISTS GETDEL INCR SET_NX SET_XX SET_GET SETEX GETEX EXPIRE TTL PERSIST MGET MSET'.split():
 cells=[select(a,prof,c,n,64) for prof,n in [('uniform-default',1),('uniform-default',4),('tail',16)]]
 p('|'+c.replace('_',' ')+'|'+'|'.join(q(x['base_qps'])+' → '+q(x['new_qps']) for x in cells)+'|')
p('\n|重点场景|值（B）|调用者或连接数|主线|候选|配对比|胜轮/总轮|');p('|---|---:|---:|---:|---:|---:|---:|')
targets=[select(a,*x) for x in [('uniform-default','SET_GET',4,16384),('uniform-default','GETDEL',4,16384),('4K-pipeline','GET',16,4096),('uniform-default','GETEX',1,64),('zipf-default','EXISTS',4,64),('zipf-default','INCR',4,64)]]
for x in targets:p('|'+ '|'.join([x['profile']+' '+x['cmd'],x['width'],x['n'],q(x['base_qps']),q(x['new_qps']),pct(x['ratio_qps']),x['wins']+'/'+x['pairs']])+'|')
p('\n|百万键值大小（B）|主线服务 PSS（MiB）|候选服务 PSS（MiB）|');p('|---:|---:|---:|')
for x in a:
 if x['panel']=='size':p(f"|{x['width']}|{float(x['base_server_pss_mib']):.2f}|{float(x['new_server_pss_mib']):.2f}|")
p('\n|未过线场景|命令|调用者或连接数|值（B）|主线|候选|配对比|胜轮/总轮|');p('|---|---|---:|---:|---:|---:|---:|---:|')
for x in bad:p('|'+ '|'.join([x['profile'],x['cmd'],x['n'],x['width'],q(x['base_qps']),q(x['new_qps']),pct(x['ratio_qps']),x['wins']+'/'+x['pairs']])+'|')
(d:=D/stage/'TABLES.md').write_text('\n'.join(out)+'\n',encoding='utf-8')
print(d,len(bad))

