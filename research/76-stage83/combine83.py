import argparse,csv,gzip,hashlib,json,statistics as stat
from pathlib import Path

parser=argparse.ArgumentParser(description='Summarize the three acceptance panels without pooling measurement scopes.')
parser.add_argument('root',type=Path)
a=parser.parse_args()
root=a.root

def csv_rows(path):
    with path.open(encoding='utf-8-sig',newline='') as stream:
        return list(csv.DictReader(stream))

def number(value):
    return None if value in (None,'','null','NA','None','insufficient') else float(value)

def collect(path,rules,scenario,arms):
    if not path.is_file():
        return []
    if path.suffix=='.gz':
        with gzip.open(path,'rt',encoding='utf-8') as f:
            rows=json.load(f)['raw']
    else:
        rows=json.loads(path.read_text(encoding='utf-8'))['raw'] if path.suffix=='.json' else csv_rows(path)
    out=[]
    site={'native':'native','native tuned':'native','Memory TCP':'memory','Sync TCP':'sync'}[scenario]
    identity=json.loads((root/f'{site}-elf.json').read_text(encoding='utf-8'))['executables']
    for row in rows:
        record={target:row.get(source) for target,source in rules.items()}
        if not record.get('throughput'):
            continue
        arm=record['arm']
        if scenario in {'native','native tuned'}:
            assert row['status']=='recorded' and row['errors']==0 and row['oracle']['passed']
            elf=identity['baseline' if arm=='af3f425' else 'candidate']
            assert row['elf_sha256']==elf['elf_sha256']
        elif scenario=='Memory TCP':
            assert row['correct']=='True' and row['returncode']=='0' and row['errors']=='0'
            if arm in ('legacy','candidate'):
                elf=identity['baseline' if arm=='legacy' else 'candidate']
                assert row['expected_elf_sha256']==elf['elf_sha256']
        else:
            assert row['errors']=='0'
            if arm in ('baseline','candidate'):
                assert row['elf_sha256']==identity[arm]['elf_sha256']
        if scenario=='Sync TCP':
            suite=row['id'].rsplit('-',3)[0]
            record['cell']=f"{suite}/{row['cell']}/{row['work']}/{row['clients']}c/{row['value']}B/P{row['depth']}"
        elif scenario in {'native','native tuned'}:
            record['cell']=f"{row['cell']}/{row['durability']}/{row['work']}/{row['workers']}c/{row['payload']}B"
            record['samples']=row['roles']['latency']['samples']
        else:
            record['cell']=str(record['cell'])
        record['panel']=scenario
        record['arm']=arms.get(record['arm'],record['arm'])
        record['rep']=int(record['rep'])
        for role in ('read','write'):
            for pctl in ('p95','p99','p999'):
                field=f'{role}_{pctl}_ns'
                if scenario in {'native','native tuned'}:
                    scope=row['roles'][f'{role}_latency']
                    record[field]=scope.get(f'{pctl}_ns')
                    count=scope.get('samples',0)
                else:
                    record[field]=row.get(field)
                    count=row.get(f'{role}_samples',0)
                if pctl=='p999' and number(record[field]) is not None:
                    assert int(count)>=100000,(scenario,record)
        for key in measures:
            record[key]=number(record[key])
        if record['p999_ns'] is not None and record.get('samples') not in (None,'','NA'):
            assert int(record['samples'])>=100000,(scenario,record)
        out.append(record)
    return out

measures=['throughput','cpu_ns_op','rss_kib','pss_kib','p95_ns','p99_ns','p999_ns','server_cpu_ns_op','client_cpu_ns_op']
measures+=[f'{role}_{pctl}_ns' for role in ('read','write') for pctl in ('p95','p99','p999')]
dims={'arm':'arm','rep':'rep','pass':'pass_name','p95_ns':'p95_ns','p99_ns':'p99_ns','p999_ns':'p999_ns','samples':'samples'}
common={'cell':'cell',**dims}
native_fields=common|{
    'throughput':'throughput','cpu_ns_op':'cpu_ns_per_op','rss_kib':'rss_kib','pss_kib':'pss_kib',
    'server_cpu_ns_op':'','client_cpu_ns_op':'',
}
native_names={'af3f425':'af3f425','kevy-7.0.0':'Kevy 7.0.0'}
rows=collect(root/'native/native-summary.json.gz',native_fields,'native',native_names)
rows+=collect(root/'native/native-tuning.json',native_fields,'native tuned',native_names)
rows+=collect(root/'memory/memory-rounds.csv',dims|{
    'cell':'case','throughput':'ops_per_s','cpu_ns_op':'total_ns_op','rss_kib':'total_rss_kib','pss_kib':'total_pss_kib',
    'p95_ns':'aggregate_p95_ns','p99_ns':'aggregate_p99_ns','p999_ns':'aggregate_p999_ns','samples':'aggregate_samples',
    'server_cpu_ns_op':'server_ns_op','client_cpu_ns_op':'client_ns_op',
},'Memory TCP',{'legacy':'fc14d56a','redis':'Redis 8.12.0','valkey':'Valkey 9.2.1'})
rows+=collect(root/'sync/wire-rounds.csv',common|{
    'throughput':'ops_s','cpu_ns_op':'total_cpu_ns_op','rss_kib':'combined_rss_kib','pss_kib':'combined_pss_kib',
    'server_cpu_ns_op':'server_cpu_ns_op','client_cpu_ns_op':'client_cpu_ns_op',
},'Sync TCP',{'baseline':'fc14d56a','redis':'Redis 8.12.0 AOF always','valkey':'Valkey 9.2.1 AOF always'})


iface=root/'native/interface-rows.jsonl'
if iface.exists():
    with gzip.open(root/'native/interface-plan.json.gz','rt',encoding='utf-8') as handle:
        registered=json.load(handle)
    for line in iface.read_text(encoding='utf-8').splitlines():
        item=json.loads(line)
        assert item['status']=='recorded' and item['errors']==0
        assert item['elf_sha256']==registered['program'][item['arm']]['sha256']
        if item['p999_ns'] is not None:
            assert item['samples']>=100000
        data={k:number(item.get(k)) for k in measures}
        data.update(cpu_ns_op=item['cpu_ns_per_op'],panel='native interfaces',
                    cell=f"{item['work']}/{item['threads']}c/{item['payload']}B/{item['keys']}keys",
                    arm={'kevy-7.0.0':'Kevy 7.0.0'}.get(item['arm'],item['arm']),rep=item['rep'],
                    **{'pass':{'rate':'throughput','tail':'latency'}[item['mode']]})
        rows.append(data)

groups={}
for row in rows:
    key=tuple(row[k] for k in ('panel','cell','pass','arm'))
    rep=row['rep']
    values=groups.setdefault(key,{})
    assert rep not in values,(key,rep)
    values[rep]=row

with (root/'seven-metrics.csv').open('w',encoding='utf-8',newline='') as f:
    w=csv.writer(f)
    w.writerow(['panel','cell','pass','arm','process_count','metric','median','min','max','available'])
    for key,runs in sorted(groups.items()):
        for metric in measures:
            values=[r[metric] for r in runs.values() if r[metric] is not None]
            stats=[stat.median(values),min(values),max(values),len(values)] if values else ['', '', '', 0]
            w.writerow([*key,len(runs),metric,*stats])

with (root/'paired-metrics.csv').open('w',encoding='utf-8',newline='') as f:
    w=csv.writer(f)
    w.writerow(['panel','cell','pass','reference','metric','pairs','median_ratio','min_ratio','max_ratio','favorable','threshold_breach','repetitions_and_ratios'])
    for key,ref in sorted(groups.items()):
        if key[-1]=='candidate':
            continue
        can=groups.get((*key[:3],'candidate'),{})
        for metric in measures:
            pairs=[(rep,can[rep][metric]/ref[rep][metric]) for rep in sorted(can.keys()&ref.keys())
                   if can[rep][metric] is not None and ref[rep][metric] not in (None,0)]
            if not pairs:
                continue
            values=[ratio for _,ratio in pairs]
            median=stat.median(values)
            good=sum(r>1 if metric=='throughput' else r<1 for r in values)
            upper=1.10 if metric.endswith(('p95_ns','p99_ns','p999_ns')) else 1.05
            breach=(median<.95 if metric=='throughput' else median>upper) if len(values)>=5 else None
            w.writerow([*key,metric,len(values),median,min(values),max(values),good,breach,json.dumps(pairs)])

with (root/'paired-metrics.csv').open(encoding='utf-8') as pairs, (root/'history-breaches.csv').open('w',encoding='utf-8',newline='') as f:
    reader=csv.DictReader(pairs)
    writer=csv.DictWriter(f,fieldnames=reader.fieldnames)
    writer.writeheader()
    for row in reader:
        if row['reference'] in {'fc14d56a','af3f425'} and row['threshold_breach']=='True':
            writer.writerow(row)

sources={}
for path in sorted(root.rglob('*')):
    if not path.is_file() or path.name=='SHA256SUMS' or '__pycache__' in path.parts:
        continue
    data=path.read_bytes()
    if path.suffix not in {'.gz','.tar'}:
        data=data.replace(b'\r\n',b'\n')
    sources[path.relative_to(root).as_posix()]=hashlib.sha256(data).hexdigest()
(root/'SHA256SUMS').write_text(''.join(f'{h}  {p}\n' for p,h in sources.items()),encoding='utf-8')
print(f'{len(rows)} combined measurement rows, {len(groups)} aggregate cells by panel/pass/arm')
