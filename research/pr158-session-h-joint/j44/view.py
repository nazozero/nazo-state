"""Summarise report accuracy by workload. Never assume this synthetic exposure is production frequency."""
from collections import defaultdict
import csv,json,statistics as st,sys
from pathlib import Path
dest=Path(sys.argv[1])
z=defaultdict(list)
for f in sorted((dest/'original').glob('totals-*/long.jsonl')):
    for ln in f.read_bytes().splitlines():
        d=json.loads(ln)
        z[f.parent.name,d['n'],d['size'],d['threshold'],d['arm']].append(d)
assert z
med=st.median
with (dest/'reading.csv').open('w',newline='',encoding='utf-8-sig') as stream:
    out=csv.writer(stream)
    out.writerow(['容器','写者','报告调用者','查询后休息_us','版本','命令对每秒','CPU_ns每对_含报表','16对P99_ns','PSS_KiB','六轮总查询','键越界次数','载荷越界次数','字段不符次数','报告最少键','报告最多键','首个停写报告中位_ns','样本内报告P50中位_ns','样本内报告P99中位_ns','写入吞吐配对变化_%','CPU配对变化_%','16对P99配对变化_%','吞吐AA绝对中位_%','吞吐较优轮数'])
    for (host,n,r,pause,a),rows in sorted(z.items()):
        assert len(rows)==6 and sorted(u['r'] for u in rows)==list(range(6))
        assert all((u['first_keys'],u['first_bytes'])==(n,40*n) for u in rows)
        tot=lambda k:sum(x[k] for x in rows)
        metric=lambda k:round(med(x[k] for x in rows),3)
        def diff(k,arm):
            def val(b):return {x['r']:x[k] for x in z[host,n,r,pause,b]}
            d=val('anchor')
            return [100*(v/d[i]-1) for i,v in val(arm).items()]
        def rp(i):return med(x['report_latency'][i] for x in rows) if r else ''
        out.writerow([host.split('-')[-1],n,r,pause,a,*map(metric,('qps','cpu','p99','pss')),*map(tot,('samples','bad_keys','bad_bytes','mismatch')),min(x['min_keys'] for x in rows) if r else '',max(x['max_keys'] for x in rows) if r else '',metric('settled_ns'),rp(0),rp(2),*(round(med(diff(k,a)),4) for k in ('qps','cpu','p99')),round(med(map(abs,diff('qps','self'))),4),sum(d>0 for d in diff('qps',a))])
print('checked and exported',len(z),'report groups')
