"""Local offline viewer of the CNB paired results. Source tables are exported independently."""
from pathlib import Path
import csv,sys
from collections import defaultdict
from html import escape
root=Path(sys.argv[1])
def scan(name):
    with (root/name).open(encoding='utf-8-sig',newline='') as f:yield from csv.reader(f)
tab=iter(scan('absolute.csv'))
headers=next(tab)
metrics=[(6,'吞吐','百万条 / 秒',1e6,3),(7,'CPU','ns / 条',1,2),(10,'P99','ns',1,1),(12,'进程 PSS','MiB',1024,2),(13,'匿名 PSS','MiB',1024,2)]
assert headers[10]=='P99_ns' and headers[13]=='匿名PSS_KiB'
groups=defaultdict(dict)
for host,op,n,size,w,a,*row in tab:
    groups[host,op,int(n),int(size)][a]=[float(x) for x in row]
assert len(groups)==32
ch=iter(scan('versus-main.csv'));next(ch)
changes={}
for host,op,n,size,w,a,metric,old,new,div,delta,win,noise,screen,*pairs in ch:
    changes[(host,op,int(n),int(size),a,metric)]=(float(delta),int(win),float(noise),int(screen),pairs)
requests={}
for row in list(scan('leaves.csv'))[1:]:
    if row[2]!='H46' or row[0]!='iqu':continue
    key=row[3],row[4],row[5],int(row[6]),row[13]
    label='pr' if row[1].startswith('PR') else 'h43'
    assert (key,label) not in requests
    requests[key,label]=row
assert requests
def extra(i):
    field=['吞吐_单位每秒','进程CPU_ns每单位','P99_ns','PSS_KiB','匿名PSS_KiB'][i]
    result=[]
    for panel in ['常规','连接全程']:
        lab=['百万次 / 秒','ns / 次','µs / 连续 16 次','进程 MiB','匿名 MiB'][i]
        group='常驻 64 B · 调用' if panel=='常规' else '建立至关闭 · 连接'
        subset=[(k,row) for (k,label),row in requests.items() if label=='pr' and k[0]==panel and k[4]==field]
        if not subset:continue
        assert len(subset)==(12 if panel=='常规' else 6)
        result.append(f'<h2>iqu · {group}（{lab}）</h2><div><table><thead><tr>'+''.join(f'<th>{s}</th>' for s in ['接口','负载','并发','PR','H43','H46','对 PR','对 H43','H43 自对照'])+'</tr></thead><tbody>')
        for key,row in sorted(subset,key=lambda x:(x[0][1],x[0][3],x[0][2])):
            p,api,op,n,_=key
            before=requests[key,'h43']
            assert row[15]==before[15]
            s={'get':'GET','set':'SET','mixed20':'读写 80/20','open':'不发命令','ping':'1 次 PING','retain':'32 次 PING'}[op]
            a={'commands':'command','request':'request'}[api] if panel=='常规' else '连接'
            result.append(f'<tr><td>{a}</td><td>{s}</td><td>{n}</td>')
            scale,prec=[(1e6,3),(1,2),(1e3,2),(1024,2),(1024,2)][i]
            for pos,num in enumerate([row[14],before[14],row[15]]):
                cls=' class=c' if pos==2 else ''
                result.append(f'<td{cls}>{float(num)/scale:,.{prec}f}</td>')
            for rec in (row,before):
                d=float(rec[16])
                cls='good' if (d if not i else -d)>=0 else 'bad'
                pairs=' · '.join(f'{float(q):+.2f}%' for q in rec[19:])
                result.append(f'<td class={cls} title="{escape(pairs)}">{d:+.2f}%</td>')
            result.append(f'<td>{float(before[17]):.2f}%</td></tr>')
        result.append('</tbody></table></div>')
    if not result:return ''
    return '<br><h2>嵌入式命令与关闭成本</h2><p>这组实验在同一轮交错测量 PR、H43 和 H46。H43 将实例引用绑定到连接，H46 在此基础上释放关闭客户的登记项。PR 的新接口在 main 上不存在。表中 P99 是连续 16 次合计的分位数。另列的 H43 自对照不能充当 PR 自对照。</p>'+''.join(result)
h=['''<!doctype html><html lang="zh-CN"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>嵌入式复测 · Nazo-State #158</title>
<style>
*{box-sizing:border-box}body{max-width:1240px;margin:auto;padding:3.5vw;color:#142a37;background:#f6f8f9;font:15px/1.65 system-ui,"Microsoft YaHei",sans-serif}
h1{font-size:clamp(26px,3.2vw,39px);line-height:1.2;margin:8px 0 16px;letter-spacing:-.04em}h2{font-size:20px;margin:6px 0}p{margin:7px 0 14px;color:#475b66;max-width:92ch}
header{border-top:4px solid #126965;padding:19px 0 8px}header small{font-size:13px;letter-spacing:.12em;font-weight:700;color:#126965}
section{display:none}input{position:absolute;left:-200vw}label{display:inline-block;margin:6px 2px 6px 0;border:1px solid #c7d6da;border-radius:7px;padding:6px 16px;background:white;cursor:pointer}
input:focus-visible+label{outline:3px solid #ffb562}input:checked+label{background:#124f51;color:white;border-color:#124f51}
div{overflow-x:auto;border:1px solid #dce3e6;border-radius:10px;margin:5px 0 22px}
table{width:100%;border-collapse:collapse;white-space:nowrap;font-variant-numeric:tabular-nums;background:white;font-size:14px}
th,td{text-align:right;padding:8px 11px;border-bottom:1px solid #e4ecee}th:first-child,td:first-child{text-align:left}th{background:#eaf0f2;font-weight:600;color:#304651}
tbody tr:hover{background:#f3f9ff}tbody tr:nth-child(5n+1) td{border-top:1px solid #cfdbdf}
strong{font-weight:700}td.c{background-color:#eef7f5;font-weight:700}td.good{color:#067364}td.bad{color:#a64c24}td.watch{background:#fff1df;color:#963b0c}
code{color:#1d5c72}a{color:#07576b;text-underline-offset:3px}
@media print{label,input{display:none}section{display:block;page-break-before:always}section:first-of-type{page-break-before:auto}table{font-size:9px}th,td{padding:4px}div{overflow:visible}}
''']
for i in range(len(metrics)):h.append(f'#t{i}:checked~#m{i}'+'{display:block}')
h.append('''</style><header><small>NAZO-STATE · PR #158 · 会话 H · CNB</small><h1>嵌入式命令成本复测</h1>
<p>每台容器 16 个场景，6 轮交错配对。基准为同机 <code>main 6b95449d</code>，PR 为 <code>a5f80385</code>。H33 减少全局争用，H35 加入原所有者复用，H40 再缩小堆覆盖记账范围。三者逐层叠加。另列 H43 和 H46 的单独测试。所有候选仍待 A 集成复验。</p>
<p>各列是绝对中位数。右侧仅对比 H40 与 main 的同轮变化。橙底表示至少五轮不利，且中位损失同时超过 5% 和同机同文件 A/A 的绝对偏移中位。点击指标切换，悬停在变化列查看六轮。</p></header>''')
for i,(_,caption,*_) in enumerate(metrics):
    h.append(f'<input id=t{i} type=radio name=view '+('checked' if not i else '')+f'><label for=t{i}>{caption}</label>')
title={'get':'GET','set':'SET','varset':'变长 SET','mix':'读写 80/20','mget':'四键 MGET'}
for i,(col,label,unit,scale,prec) in enumerate(metrics):
    h.append(f'<section id=m{i}>')
    for host in ('iqu','pu5'):
        h.append(f'<h2>{host} · {label}（{unit}）</h2><div><table><thead><tr>'+''.join(f'<th>{s}</th>' for s in ['操作','并发','值 B','main','PR','H33','H35','H40','配对变化','更优','A/A'])+'</tr></thead><tbody>')
        for (nm,op,n,size),z in sorted(groups.items(),key=lambda item:(item[0][3],item[0][2],list(title).index(item[0][1]))):
            if nm!=host:continue
            x,win,noise,watch,pairs=changes[nm,op,n,size,'local',headers[col]]
            pairlist='  ·  '.join(f'{float(a):+.2f}%' for a in pairs)
            sizes=f'{size} ↔ {size+1}' if op=='varset' else f'{size}'
            cls='watch' if watch else ('good' if (x if col==6 else -x)>=0 else 'bad')
            h.append(f'<tr><td>{title[op]}</td><td>{n}</td><td>{sizes}</td>')
            for a in ('base','pr','roll','reuse','local'):
                attr=' class=c' if a=='local' else ''
                h.append(f'<td{attr}>{z[a][col-6]/scale:,.{prec}f}</td>')
            h.append(f'<td class={cls} title="{escape(pairlist)}">{x:+.2f}%</td><td>{win}/6</td><td>{noise:.2f}%</td></tr>')
        h.append('</tbody></table></div>')
    h.append(extra(i))
    h.append('</section>')
h.append('''<h2>如何解读</h2>
<p>同机默认发布构建，原生字节接口，每调用者 64 个独立键。GET 包含值返回和内容核对，MGET 每次交付四个值。P99 为轮换抽样的单次调用，进程 PSS 包括驱动和映射文件。两台配置不同，不合并排名。</p>
<p>新增嵌入命令接口不在主线上，另与同功能 PR 比较。连接、报告和原生调用分别使用自己的计量单位。TCP 不计入本轮通过条件。所有轮次、绝对值和不利结果均保留在配套表格中。</p>
<p><a href="absolute.csv">绝对中位</a> 　<a href="by-round.csv">全部 1,152 个窗口</a> 　<a href="versus-main.csv">逐轮变化</a> 　<a href="leaves.csv">单独改动</a> 　<a href="reading.csv">报表交错</a> 　<a href="https://github.com/nazozero/nazo-state/pull/158">PR #158</a></p></html>''')
s=''.join(h)
assert s.count('<tbody>')==20 and s.count('<tr>')==270 and s.count('title="')==340, (s.count('<tbody>'),s.count('<tr>'),s.count('title="'))
(root/'index.html').write_text(s,encoding='utf8')
print('HTML: (32 native + 18 session) cases x five views')
