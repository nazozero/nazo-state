from pathlib import Path
import json,csv,collections,statistics as st,sys
p=Path(__file__).parent
def read(name):return list(csv.DictReader((p/name).open(encoding="utf-8-sig")))
def raw(file):
 if not file.is_file():file=p/'receipts'/file.name
 return [json.loads(l) for l in file.read_text().splitlines()]
a=read('compact-absolute.csv');pairs=read('compact-pairs.csv')
def table(cols,rows):
 return '\n'.join(['| '+' | '.join(cols)+' |','|'+ '|'.join('---' for _ in cols)+'|']+['| '+' | '.join(map(str,r))+' |' for r in rows])
def num(v,d=0):return f'{float(v):,.{d}f}'
def name(x):
 return ('逐笔 Sync' if x['contract']=='ack' else ('并行目录 Write + 屏障' if x['contract']=='async_existing' else '新普通目录 Write + 屏障'))+'，'+x['n']+' 调用者，'+('同热键' if x['dist']=='hot' else '独立键')+'，'+('16 KiB' if x['width']=='16384' else '64 B')
ar=('base','new','kevy')
head=['负载','主线 次/s','候选 次/s','Kevy 次/s','主线 P99 ms','候选 P99 ms','Kevy P99 ms','胜 Kevy / 12']
summary=table(head,[[name(x)]+[num(x[c+'_ops_s']) for c in ar]+[num(x[c+'_p99_ms'],3) for c in ar]+[x['wins_kevy']] for x in a])
target=[x for x in pairs if (x['n'],x['width'],x['contract'],x['dist'])==('4','16384','ack','independent')]
rounds=table(['容器','轮','主线 次/s','候选 次/s','Kevy 次/s','候选 P99 ms','Kevy P99 ms'],[[x['host'],x['round']]+[num(x[c+'_ops_s']) for c in ar]+[num(x[c+'_p99_ms'],3) for c in ('new','kevy')] for x in target])
(p/'ABSOLUTE.md').write_text(summary+'\n\n'+table(['目标场景','CPU µs/op','P95 ms','P99 ms','RSS MiB','PSS MiB','热重开 ms'],[[{'base':'主线','new':'候选','kevy':'Kevy'}[c]]+[num(a[0][c+'_'+k],3) for k in ('cpu_us_op','p95_ms','p99_ms','rss_mib','pss_mib','reopen_ms')] for c in ar])+'\n',encoding='utf8');(p/'ROUNDS.md').write_text(rounds+'\n',encoding='utf8')
M=collections.defaultdict(list)
for h in ['gb1','bfk']:
 for x in raw(p/(h+'-maint.jsonl')):M[x['width'],x['format']].append(x)
maint=table(['每键字节','格式','Checkpoint 前已分配 KiB','Checkpoint 后已分配 KiB','Checkpoint ms','重开 ms'],[[w,kind]+[num(st.median(z[k] for z in obs)/scale,2) for k,scale in [('allocated_before',1024),('allocated_after',1024),('checkpoint_us',1000),('reopen_us',1000)]] for (w,kind),obs in M.items()])
D=collections.defaultdict(list)
for h in ['gb1','bfk']:
 for x in raw(p/(h+'-compact.jsonl')):D[x['n'],x['w'],x['cmd'],x['dist'],x['arm']].append(x['allocation_bytes'])
disks=table(['负载','主线 MiB','候选 MiB','Kevy MiB'],[[name(x)]+[num(st.median(D[int(x['n']),int(x['width']),x['contract'],x['dist'],c])/1048576,3) for c in ar] for x in a])
(p/'SPACE.md').write_text('每轮写入并校验 128 个键。生命周期时间包含系统调用及等待。块计数取容器文件系统报告的 st_blocks。\n\n'+maint+'\n\n以下磁盘块数在正式配对驱动退出后采样，数据路径包含预填充和全部覆盖历史。\n\n'+disks+'\n',encoding='utf8')
