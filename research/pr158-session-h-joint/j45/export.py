"""Write human-readable paired native results, including every adverse result and all aliases."""
import csv,statistics as st,json,sys
from pathlib import Path
from collections import defaultdict
root=Path(sys.argv[1])
groups=defaultdict(dict)
metrics=['qps','cpu','p50','p95','p99','p999','Pss','anon','file','Rss','wait']
labels=['吞吐_条每秒','CPU_ns每条','P50_ns','P95_ns','P99_ns','P99.9_ns','PSS_KiB','匿名PSS_KiB','文件PSS_KiB','RSS_KiB','就绪等待_ns每条']
med=st.median
def write(value):return round(value,6)
arms=['base','self','pr','roll','reuse','local']
for data in sorted((root/'original').glob('native-*/short.jsonl')):
    for s in data.read_bytes().splitlines():
        x=json.loads(s)
        x['file']=x['memory_kib']['Pss_File']
        x['wait']=x['runqueue_ns']/x['work']
        case=(data.parent.name[7:],x['op'],x['n'],x['size'],x['work'])
        key=(x['r'],x['arm'])
        assert key not in groups[case]
        groups[case][key]=x
assert len(groups)==32 and all(len(v)==36 for v in groups.values())
with (root/'by-round.csv').open('w',newline='',encoding='utf-8-sig') as f,(root/'absolute.csv').open('w',newline='',encoding='utf-8-sig') as g,(root/'versus-main.csv').open('w',newline='',encoding='utf-8-sig') as h:
    w,tab,c=[csv.writer(t) for t in (f,g,h)]
    head=['容器','操作','调用者','基础字节','完成命令数']
    w.writerow(head+['轮次','实际顺序_从1开始','版本']+labels+['该批次监测CPU的steal_ticks'])
    tab.writerow(head+['版本']+labels)
    c.writerow(head+['版本','指标','main绝对中位','该版绝对中位','绝对中位数之比变化_%','逐对变化中位_%','更优轮数','同ELF偏移绝对中位_%','触发检查']+[str(i)+'轮_%' for i in range(1,7)])
    for case,z in sorted(groups.items()):
        for item in sorted(z.values(),key=lambda x:x['index']):
            w.writerow([*case,item['r']+1,item['index']+1,item['arm'],*(write(item[k]) for k in metrics),item['steal_ticks']])
        for a in arms:
            tab.writerow([*case,a,*(write(med(z[i,a][k] for i in range(6))) for k in metrics)])
            if a=='base':continue
            for k,l in zip(metrics,labels):
                def values(role):
                    return [z[r,role][k] for r in range(6)]
                b,t,aa=map(values,('base',a,'self'))
                if min(b)<=0:continue
                def relative(q):return [100*(j/i-1) for j,i in zip(q,b)]
                diffs=relative(t)
                noise=med(map(abs,relative(aa)))
                sign=1 if k=='qps' else -1
                won=sum(d*sign>0 for d in diffs)
                bad=sum(d*sign<0 for d in diffs)
                screen=bad>=5 and abs(med(diffs))>max(5,noise)
                c.writerow([*case,a,l,write(med(b)),write(med(t)),write(100*(med(t)/med(b)-1)),write(med(diffs)),won,write(noise),int(screen),*map(write,diffs)])
print('native exports complete')
