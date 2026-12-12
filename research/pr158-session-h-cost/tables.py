"""Render absolute medians and within-round effects from the versioned JSONL."""
from collections import defaultdict
from pathlib import Path
from statistics import median
import json

root = Path(__file__).resolve().parent / 'results'

def table(file, baseline, variants):
    data = defaultdict(dict)
    for line in (root / (file+'.jsonl')).read_text().splitlines():
        x = json.loads(line)
        k = (x.get('layer','TCP'),x['op'],x['n'],x.get('p',64),x.get('size',64))
        ix = x['arm'],x['r']
        assert ix not in data[k]
        data[k][ix] = x
    print(f'\n### {file} 对 {baseline}\n')
    print('|场景|组别|命令/s|CPU ns/op|P99 µs|PSS KiB|吞吐变化|CPU 变化|P99 变化|PSS 变化|')
    print('|---|---|---:|---:|---:|---:|---:|---:|---:|---:|')
    for (layer,op,n,p,size),block in sorted(data.items()):
        for a in [baseline,*variants.split()]:
            vals,changes=[],[]
            for metric in ['qps','cpu','p99' if layer=='TCP' else 'p99max64','pss']:
                relative=[]
                absolute=[]
                for r in range(6):
                    old=block[baseline,r]
                    actual=block[a,r]
                    assert actual['work']==old['work'] and actual['work']>0
                    absolute.append(actual[metric]/(1000 if metric.startswith('p99') else 1))
                    relative.append(100*(actual[metric]/old[metric]-1))
                wins=sum(x>0 if metric=='qps' else x<0 for x in relative)
                vals.append(f'{median(absolute):,.{1 if metric in ("qps","pss") else 2}f}')
                changes.append('—' if a==baseline else f'{median(relative):+.2f}% ({wins})')
            label=f'{layer} {op} {n}×{p} {size}B' if layer=='TCP' else f'{layer} {op} ×{n}'
            print('|'+ '|'.join([label,a,*vals,*changes])+'|')

print('# H 同机六轮明细')
print('\n每组取六个进程的绝对中位数。变化逐轮除以同轮对照后取中位数，括号为有利轮数。TCP 场景为连接数 × Pipeline 深度。TCP CPU 和 PSS 只列服务进程，客户端 CPU 另见原始 cli 字段。P99 是同步请求批次延迟。嵌入式为各线程 64 次操作的批 P99 取最慢线程。mget 每次读四键，mix 为 80% GET 和 20% SET。所有组使用同一容器，观测窗口之间未重新取舍样本。')
for desc in [
    ('matrix8','prf1','null8 ac8'),
    ('matrix7','hclean','null7 af7'),
    ('matrix7','null7','af7'),
    ('matrix7','prf1','af7'),
    ('matrix7','main','af7'),
    ('matrix6','prf1','lone hclean hread'),
    ('matrix6','hclean','null6 hread'),
    ('matrix6','main','prf1 hclean hread'),
    ('layout5','prf1','nullf1 alayout'),
    ('matrix5','foundation','ha5 hsolo hclean hstrict'),
    ('matrix5','main','hsolo hclean hstrict'),
    ('matrix5','hsolo','hclean hstrict'),
    ('confirm4','foundation','hpair hrep'),
    ('matrix4','hfinal','hnull hrep main'),
    ('matrix4','main','hrep'),
    ('matrix3','main','fresh foundation repeat2 hpair hfinal'),
    ('matrix3','fresh','hfinal'),
    ('matrix3','foundation','repeat2 hpair hfinal'),
    ('embedded3','foundation','htick hfinal'),
    ('cuts','labnormal','labnull labnocounters labnoreport labnoprobe'),
    ('matrix2','foundation','repeat2 hiobs hgate htick htotal hlane'),
    ('matrix2','main','fresh htotal'),
    ('confirm2','fresh','foundation htotal'),
    ('long2','foundation','repeat2 htotal'),
    ('embedded2','foundation','htick'),
]:
    if (root / (desc[0]+'.jsonl')).exists():
        table(*desc)
