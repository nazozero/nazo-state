#!/usr/bin/env python3
import csv
import json
from collections import defaultdict
from pathlib import Path
from statistics import median

here = Path(__file__).resolve().parent
raw = [json.loads(line) for line in (here/'raw.jsonl').read_text().splitlines()]
engines = ['nazo','kevy','kivi','redis','valkey']
profiles = ['get32','set32','mix32','mix32-p16','hot-incr','get4096','get65536']
assert len(raw)==175
assert {(r['round'],r['profile'],r['engine']) for r in raw} == {
    (i,p,e) for i in range(5) for p in profiles for e in engines}
results = defaultdict(lambda: defaultdict(dict))
for p in profiles:
    for e in engines:
        rows = [r for r in raw if (r['profile'],r['engine']) == (p,e)]
        assert len(rows)==5 and all(r['validated'] for r in rows)
        vals = {
            'ops_s': [r['ops']*1e9/r['ns'] for r in rows],
            'p99_us': [r['batch_p99_ns']/1000 for r in rows],
            'p999_us': [r['batch_p999_ns']/1000 for r in rows],
            'server_cpu_us_op': [r['processes_cpu_ticks']*1e6/r['ticks_per_s']/r['ops'] for r in rows],
            'after_pss_mib': [r['after_kib']['Pss']/1024 for r in rows],
        }
        record={}
        for name, vs in vals.items():
            record[name] = median(vs)
            record[name+'_min'] = min(vs)
            record[name+'_max'] = max(vs)
        results[p][e]=record
with (here/'summary.csv').open('w', newline='') as f:
    writer = csv.DictWriter(f, fieldnames=['profile','engine',*results[profiles[0]][engines[0]]])
    writer.writeheader()
    for p in profiles:
        for e in engines: writer.writerow(dict(profile=p,engine=e,**results[p][e]))
with (here/'tables.md').open('w') as f:
    names=['Nazo #133','Kevy 7.0.0','KiviDB 1.2.2','Redis 8.12.0','Valkey 9.2.1']
    for metric,title,fmt in [
        ('ops_s','完成吞吐（千条命令/秒）',lambda x:f'{x/1000:,.1f}'),
        ('p99_us','批次往返 P99（微秒）',lambda x:f'{x:,.1f}'),
        ('server_cpu_us_op','服务端 CPU（微秒/命令）',lambda x:f'{x:.2f}'),
        ('after_pss_mib','结束时连接仍打开的服务进程 PSS（MiB）',lambda x:f'{x:.2f}')
    ]:
        print('## '+title+'\n',file=f)
        print('| 场景 | '+' | '.join(names)+' |',file=f)
        print('|---|'+'---:|'*5,file=f)
        for p in profiles: print('| '+p+' | '+' | '.join(fmt(results[p][e][metric]) for e in engines)+' |',file=f)
        print(file=f)
print(sum(row['ops'] for row in raw), 'measured checked operations')
