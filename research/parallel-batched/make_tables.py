#!/usr/bin/env python3
"""Render retained metrics; never pool latency samples or run a benchmark."""
import argparse
import csv
import fcntl
import json
from pathlib import Path
import statistics


def load(path):
    return json.loads(path.read_text())


def rows(path):
    return [json.loads(line) for line in path.read_text().splitlines()]


def median(values):
    return statistics.median(values)


def fmt(value, digits=3):
    return '—' if value is None else f'{value:.{digits}f}'


def ratio(value):
    if value['median'] is None:
        return '—'
    return f'{value["median"]:.3f} [{value["minimum"]:.3f}, {value["maximum"]:.3f}]'


def table(lines, columns, data):
    lines += ['| '+' | '.join(columns)+' |', '| '+' | '.join(['---']*len(columns))+' |']
    lines += ['| '+' | '.join(map(str, row))+' |' for row in data]
    lines.append('')


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument('--root', type=Path, required=True, help='parent containing results/')
    ap.add_argument('--out', type=Path, required=True)
    ap.add_argument('--lock', type=Path, default=Path('/tmp/nazo-state-round5-timing.lock'))
    args = ap.parse_args()
    with args.lock.open('a') as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        args.out.mkdir(parents=True, exist_ok=True)
        screen = rows(args.root/'results/adjacent-screen/rows.jsonl')
        tail = rows(args.root/'results/qualified-tail/rows.jsonl')
        if len(screen) != 105 or len(tail) != 57:
            raise ValueError('incomplete frozen matrix')
        lines = ['# 完整数值表', '',
            '每格为3个独立过程；绝对值为三个过程指标的中位数。比值先在同rep内配对，再取中位数和[min,max]。',
            '延迟先在各过程、各角色、各边界单独计算分位，未跨轮合并样本。吞吐与CPU采用无逐请求时钟的throughput pass。',
            'RSS/PSS为测量窗口的采样峰值；PSS是观察下界。base为原af3f425，s3/s4为两个独立构建，kevy为官方Embedded 7.0.0 Always。', '',
            '## 无探针相邻筛选：绝对值', '']
        keys = ('work', 'threads', 'payload', 'variant')
        data = []
        for key in sorted({tuple(r[k] for k in keys) for r in screen}):
            selected = [r for r in screen if tuple(r[k] for k in keys) == key]
            if len(selected) != 3:
                raise ValueError('unpaired screen cell')
            data.append(list(key)+[fmt(median(r['ops_s'] for r in selected), 1),
                fmt(median(r['cpu_ns_op'] for r in selected)/1000),
                fmt(median(r['worker_cpu_ns_op'] for r in selected)/1000),
                fmt(median(r['sampled_peak']['rss_kib'] for r in selected)/1024),
                fmt(median(r['sampled_peak']['pss_kib'] for r in selected)/1024)])
        table(lines, ['work','callers','bytes','variant','op/s','process CPU µs/op','worker CPU µs/op','RSS MiB','PSS MiB'], data)
        lines += ['## 无探针相邻筛选：全部配对比例', '',
                  '吞吐>1有利；CPU与内存<1有利。列出的有利轮数只按指标方向，不替代5%采用门。', '']
        data = []
        for pair in load(args.root/'results/adjacent-screen/pairs.json'):
            m = pair['metrics']
            data.append([pair['work'],pair['threads'],pair['payload'],pair['ratio'],
                ratio(m['ops_s']),m['ops_s']['favorable'],ratio(m['cpu_ns_op']),
                m['cpu_ns_op']['favorable'],ratio(m['sampled_peak.rss_kib']),ratio(m['sampled_peak.pss_kib'])])
        table(lines, ['work','callers','bytes','ratio','TP [min,max]','TP有利/3','CPU [min,max]','CPU有利/3','RSS','PSS'], data)
        flat = []
        for row in tail:
            for role in ('read','write','transaction'):
                if not row['roles'][role]['operations']:
                    continue
                for boundary in ('api','request'):
                    hist = row['roles'][role][boundary]
                    if hist['samples'] < 100000 or hist['p999_ns'] is None:
                        raise ValueError('unqualified active role')
                    flat.append({k:row[k] for k in ('id','rep','work','threads','payload','variant')} |
                        dict(role=role,boundary=boundary,samples=hist['samples'],
                             p95_ns=hist['p95_ns'],p99_ns=hist['p99_ns'],p999_ns=hist['p999_ns']))
        if len(flat) != 198:
            raise ValueError('unexpected qualified population count')
        with (args.out/'TAIL_POPULATIONS.csv').open('w', newline='') as stream:
            writer = csv.DictWriter(stream, fieldnames=list(flat[0]))
            writer.writeheader()
            writer.writerows(flat)
        for boundary in ('api','request'):
            lines += [f'## 合格 {boundary} 延迟：角色绝对值（µs）', '']
            data = []
            keys = ('work','threads','payload','variant','role')
            selected = [r for r in flat if r['boundary'] == boundary]
            for key in sorted({tuple(r[k] for k in keys) for r in selected}):
                values = [r for r in selected if tuple(r[k] for k in keys) == key]
                if len(values) != 3:
                    raise ValueError('unpaired latency role')
                data.append(list(key)+[min(r['samples'] for r in values)] +
                    [fmt(median(r[q] for r in values)/1000) for q in ('p95_ns','p99_ns','p999_ns')] +
                    [f'[{min(r["p999_ns"] for r in values)/1000:.3f}, {max(r["p999_ns"] for r in values)/1000:.3f}]'])
            table(lines, ['work','callers','bytes','variant','role','每轮最少samples','P95','P99','P99.9','P99.9范围'], data)
        lines += ['## 合格API尾部：全部配对比例', '']
        data = []
        for pair in load(args.root/'results/qualified-tail/pairs.json'):
            for role in ('read','write','transaction'):
                prefix = 'roles.'+role+'.api.'
                m = pair['metrics']
                if m[prefix+'p999_ns']['median'] is None:
                    continue
                data.append([pair['work'],pair['threads'],pair['ratio'],role,
                    ratio(m[prefix+'p95_ns']),ratio(m[prefix+'p99_ns']),ratio(m[prefix+'p999_ns']),
                    m[prefix+'p999_ns']['favorable']])
        table(lines, ['work','callers','ratio','role','P95 [min,max]','P99 [min,max]','P99.9 [min,max]','P99.9有利/3'], data)
        lines += ['## 普通Store守卫', '',
                  'F原客户端、8192 keys、独立throughput/latency；tx2使用两个标量，payload=64是配置字段。', '']
        data = []
        for pair in load(args.root/'results/ordinary-memory/pairs.json'):
            m = pair['metrics']
            data.append([pair['work'],pair['threads'],pair['payload'],pair['pass_name'],
                ratio(m['throughput']),ratio(m['cpu_ns_per_op']),ratio(m['rss_kib']),ratio(m['pss_kib']),ratio(m['p999_ns'])])
        table(lines, ['work','callers','bytes','pass','TP','CPU/op','RSS','PSS','总体P99.9'],data)
        lines += ['## 冷路径绝对值', '',
                  'warm file cache，1024 live keys；timing与memory为不同新进程。RSS为含进程启动的VmHWM，PSS为采样峰值下界。', '']
        data = []
        for row in load(args.root/'results/cold-final/summary.json'):
            c=row['case']
            data.append([c['payload'],c['acknowledged'],c['image'],row['variant'],
                fmt(row['open_wall_ns_median']/1e6),fmt(row['checkpoint_wall_ns_median']/1e6),
                fmt(row['open_rss_hwm_kib_median']/1024),fmt(row['open_pss_sampled_peak_kib_median']/1024)])
        table(lines, ['bytes','ACK历史','image','variant','open ms','checkpoint ms','open RSS MiB','open PSS MiB'],data)
        lines += ['checkpoint额外snapshot副本的12过程观测单列在对应审计；不能用open内存值代替checkpoint峰值。', '']
        (args.out/'RESULTS_TABLES.md').write_text('\n'.join(lines))
        print(json.dumps(dict(screen_processes=len(screen),tail_processes=len(tail),
            tail_operations=sum(r['operations'] for r in tail),qualified_populations=len(flat),
            tables=str(args.out/'RESULTS_TABLES.md'),populations=str(args.out/'TAIL_POPULATIONS.csv'))))


if __name__ == '__main__':
    main()
