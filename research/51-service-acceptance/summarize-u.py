"""Summarize independent processes. Medians are across runs, with every raw run retained."""
import argparse
from collections import defaultdict
import json
from pathlib import Path
from statistics import median

def read(path):
    return [json.loads(x) for x in path.read_text().splitlines() if x.strip()]

def span(values):
    a = [x for x in values if x is not None]
    return [round(median(a),5),round(min(a),5),round(max(a),5)] if a else None

def summarize(folder):
    scales={}
    probes={}
    for suite in ('scale','valkey','saturation','pilot','sync','tail'):
        file=folder/(suite+'.jsonl')
        if not file.exists(): continue
        groups=defaultdict(list)
        for row in read(file):
            group=((row['arm'],row['active'],row['idle'],row['rate']) if 'active' in row else
                   (row['arm'],row['case'],row['delay_us']))
            groups[group].append(row)
        for group,rows in groups.items():
            items=defaultdict(list)
            for row in rows:
                n=row['completed']
                items['dropped'].append(row['dropped'])
                items['before_cutoff'].append(row['before_cutoff'])
                items['completed'].append(n)
                items['cutoff_pct'].append(100*row['before_cutoff']/row['offered'])
                if 'active' in row:
                    hz=100
                    mp=file.with_suffix('.manifest.json')
                    if mp.exists():
                        hz=json.loads(mp.read_text()).get('clock_hz',hz)
                    wall=row['wall_ns']/1e9
                    sus=row['server_ticks']*1e6/hz/n
                    cus=row['client_cpu_ns']/1e3/n
                    items['completed_per_wall_s'].append(n/wall)
                    items['cutoff_per_s'].append(row['before_cutoff']/row['seconds'])
                    items['drain_ms'].append((wall-row['seconds'])*1000)
                    items['service_cpu_us'].append(sus)
                    items['client_cpu_us'].append(cus)
                    items['total_cpu_us'].append(sus+cus)
                    for role in ('server','client'):
                        for metric in ('Rss','Pss'):
                            items[role+'_'+metric+'_KiB'].append(row['peak_kib'][role][metric])
                    for stage,stats in zip(row['ordered_stages'],row['latency_ns']):
                        for q in ('p95','p99','p999'):
                            items[stage+'_'+q+'_ms'].append(stats[q]/1e6 if stats[q] is not None else None)
                else:
                    for stage in ('e2e_ns','tcp_ns','generator_ns'):
                        for q in ('p95','p99','p999','max'):
                            v=row[stage].get(q)
                            items[stage+'_'+q+'_ms'].append(v/1e6 if v is not None else None)
                    if 'sync' in row:
                        items['fsync_p50_ms'].append(row['sync']['real_ns']['p50']/1e6)
                        items['fsync_full_p50_ms'].append(row['sync']['full_ns']['p50']/1e6)
                        items['fsync_max_ms'].append(row['sync']['real_ns']['max']/1e6)
                        items['fsync_calls'].append(row['sync']['calls'])
                    if 'aggressor' in row:
                        a=row['aggressor']
                        items['aggressor_cmd_per_s'].append(a['commands']/(a['wall_ns']/1e9))
                    for name,t in row.get('trace',{}).items():
                        items[name+'_spans'].append(t['durations_ns']['count'])
                        items[name+'_overlaps'].append(t['overlap_tcp_ns']['count'])
                        items[name+'_max_ms'].append(t['durations_ns'].get('max',0)/1e6)
            dest=scales if 'active' in rows[0] else probes
            dest['/'.join(map(str,(suite,*group)))]={'runs':len(rows),'stats':{k:span(v) for k,v in items.items()}}
    return {'format':'[median,min,max] across independent process runs','scale':scales,'isolation':probes}

if __name__=='__main__':
    p=argparse.ArgumentParser()
    p.add_argument('folder',type=Path)
    args=p.parse_args()
    print(json.dumps(summarize(args.folder),indent=2,ensure_ascii=False))
