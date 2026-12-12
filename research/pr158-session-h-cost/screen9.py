"""Apply the fixed MGET4 rule, including both complete A/A series."""
import json
import math
from pathlib import Path
from statistics import median

root = Path(__file__).resolve().parent / 'results'
rows = [json.loads(s) for s in (root / 'matrix9.jsonl').read_text().splitlines()]
data = {(x['r'], x['arm']):x for x in rows}
assert len(rows) == len(data) == 24
assert all((x['op'],x['size'],x['n'],x['p'],x['work'])==('mget',64,16,16,7372800) for x in rows)
print('# MGET4 固定复核，24 个进程\n')
print('两版先按轮内两次同 ELF 结果取几何平均再配对。CPU 为服务 ns/op，P99 为整批 µs，PSS 为 KiB。A/A 按固定别名相对原名算，不按大小重排。\n')
print('|指标|轮次|hclean|a7|A/A H|A/A a7|a7 相对 H|')
print('|---|---|---:|---:|---:|---:|---:|')
verdict={}
for k in ['qps','cpu','p99','pss']:
    div=1000 if k=='p99' else 1
    def fmt(a,b,aa,bb,e):
        return f'{a/div:,.2f}|{b/div:,.2f}|{aa:+.2f}%|{bb:+.2f}%|{e:+.2f}%'
    block=[]
    for r in range(6):
        a,b,c,d=(data[r,t][k] for t in ('hclean','sameh9','af7','samea9'))
        h=math.sqrt(a*b)
        j=math.sqrt(c*d)
        vals=(h,j,100*(b/a-1),100*(d/c-1),100*(j/h-1))
        block.append(vals)
        print(f'|{k}|{r+1}|{fmt(*vals)}|')
    mid=list(map(median,zip(*block)))
    print(f'|{k}|中位|{fmt(*mid)}|')
    signed,absolute=(5,8) if k=='p99' else (3,5)
    noise=[median(abs(v[i]) for v in block) for i in [2,3]]
    valid=max(map(abs,mid[2:4]))<=signed and max(noise)<=absolute
    bad=sum(v[-1]<0 if k=='qps' else v[-1]>0 for v in block)
    verdict[k]=(valid,noise,bad,abs(mid[-1])>max(3,*noise) and bad>=5)
print()
for k,(valid,noise,bad,flag) in verdict.items():
    status='未决' if not valid else '触发实质损失' if flag else '未触发实质损失'
    print(f'- {k} A/A 绝对偏差中位 {noise[0]:.2f}% / {noise[1]:.2f}%，a7 不利 {bad}/6，{status}。')
if not all(verdict[k][0] for k in ('qps','cpu')):
    print('\n吞吐或 CPU 的同 ELF 对照未过，不签署整体结论。')
