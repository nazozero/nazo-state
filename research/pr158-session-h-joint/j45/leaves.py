"""Format the direct parent comparisons. No cross-host or cross-interface averages."""
import csv,sys
from pathlib import Path
root=Path(sys.argv[1])
metrics={'qps':'吞吐_单位每秒','cpu':'进程CPU_ns每单位','p50':'P50_ns','p95':'P95_ns','p99':'P99_ns','p999':'P99.9_ns','pss':'PSS_KiB','anon':'匿名PSS_KiB','rss':'RSS_KiB','cli':'客户CPU_ns每单位'}
stages=[(40,'local','H35','H40'), (42,'direct','PR a5f80385','H42'), (43,'bound','PR a5f80385','H43'), (44,'local','H35','H44'), (46,'local','H43','H46'), (46,'local','PR a5f80385','H46')]
names={'observed':'LRU 开','short':'常规','large':'大值','service':'TCP 历史','long':'连接全程'}
def number(x):return round(float(x),6)
def unit(j,r):
    if j in (43,46) and r['panel']=='long':return '连接','16个连接'
    if j==44 and r['panel']=='long':return '写入移出对','16个命令对'
    if r['surface']=='native':return '调用','单条抽样'
    if r['surface']=='tcp':return '命令','TCP 整批'
    return '调用','16次调用'
with (root/'leaves.csv').open('w',newline='',encoding='utf-8-sig') as f:
    w=csv.writer(f)
    w.writerow(['容器','父版本','变更版','面板','接口','操作','并发','基本字节或报告者','批大小','报告休息_us','完成工作量','计量单位','尾延迟单位','指标','父版本中位','变更版中位','配对变化中位_%','面板同ELF偏差绝对中位_%','触发不利筛查']+[f'配对{i}_%' for i in range(1,7)])
    for j,c,a,b in stages:
        src=root.parent/('checked-j'+str(j))/'pairs.csv'
        assert src.is_file(),src
        count=0
        for r in csv.DictReader(src.open()):
            ref='pr' if j==46 and a.startswith('PR') else 'anchor'
            if (r['candidate'],r['reference'])!=(c,ref) or r['metric'] not in metrics:continue
            assert r['group'].split('-')[-1] in ('pu5','iqu')
            host=r['group'].split('-')[-1]
            name=names[r['panel']]
            if j==44 and r['panel']=='long':name='跨分片读报表'
            w.writerow([host,a,b,name,r['surface'],r['op'],r['n'],r['bytes_or_readers'],r['batch'],r['threshold_or_pause'],r['work'],*unit(j,r),metrics[r['metric']],*(number(r[k]) for k in ('baseline','actual','paired_pct','aa_absdev','screen',*(f'r{i}' for i in range(1,7))))])
            count+=1
        assert count
        print('exported',b,count)
