"""655 H. Preserve raw samples in collection order. Derive medians and paired effects."""
import csv
import json
import statistics as stats
import sys
from collections import defaultdict
from pathlib import Path

EXPECTED = {"final":1728,"finalA":216,"finalAPI":324,"finalTCP":144,"finalTCP4":72,"finalTCP1":48,"finalEvents":27}
METRICS = ['qps','cpu','p50','p95','p99','p999','pss','anon','rss','cli']
PCTS = ['p50','p95','p99','p999']
IDS = ['series','mode','layer','op','n','size','keys','p']
DELTA = ['qps','cpu','p99','pss']

def write(path, rows):
    keys = list(dict.fromkeys(k for r in rows for k in r))
    with open(path, 'w', newline='', encoding='utf8') as f:
        w = csv.DictWriter(f, fieldnames=keys, lineterminator='\n')
        w.writeheader()
        w.writerows(rows)

def ingest(paths):
    for src in paths:
        for i, line in enumerate(src.read_text().splitlines(),1):
            obj = json.loads(line)
            vec = obj.pop('batch64',None)
            if vec is not None:
                obj.update(zip(('b50_ns','b95_ns','b99_ns','b999_ns'),vec))
            if 'events' in obj:
                obj.update(zip(('malloc','calloc','realloc','free','bytes'),obj.pop('events')))
            yield {'series':src.stem,'seq':i,**obj}

def groups(rows):
    out = defaultdict(dict)
    for row in rows:
        if row['series']=='finalEvents':
            continue
        v = dict(row)
        if v.get('surface'):
            v.update(layer=v['surface'],mode='builtin',n='1')
        if v.get('p'):
            v.update(layer='tcp',mode='server')
        key = tuple(v.get(k,'') for k in IDS)
        r,a = int(v['r']), v['arm'].removesuffix('-builtin')
        assert (a,r) not in out[key]
        data = {m:float(v[m]) for m in METRICS if v.get(m)}
        if v.get('b50_ns'):
            data.update((p,float(v['b'+p[1:]+'_ns'])/1000) for p in PCTS)
        if v.get('p'):
            for p in PCTS: data[p]/=1000
        data['work'] = int(v['work'])
        assert abs(data['qps'] - 1e9*data['work']/float(v['ns'])) < data['qps']*1e-6 + 1
        assert all(data[p]>0 for p in PCTS)
        assert sorted(data[p] for p in PCTS)==[data[p] for p in PCTS]
        out[key][a,r] = data
    return out

def report(rows):
    arms,pairs = [],[]
    for key,cs in sorted(groups(rows).items()):
        identity = dict(zip(IDS,key))
        want = ['head','aa','ship'] if key[0]=='finalAPI' else ['base','head','aa','ship']
        assert set(cs)=={(a,r) for a in want for r in range(6)}, key
        assert len({v['work'] for v in cs.values()}) == 1
        for a in want:
            med = {m:round(stats.median(cs[a,r][m] for r in range(6)),6)
                   for m in cs[a,0]}
            arms.append({**identity,'arm':a,**med})
        for b in [a for a in want if a in ('base','head')]:
            record = {**identity,'reference':b}
            for m in DELTA:
                effects = [(cs['ship',r][m]/cs[b,r][m]-1)*100 for r in range(6)]
                noise = [abs(cs['aa',r][m]/cs['head',r][m]-1)*100 for r in range(6)]
                pair = stats.median(effects)
                bad = sum(d<0 if m=='qps' else d>0 for d in effects)
                aa = stats.median(noise)
                for i,d in enumerate(effects):
                    record[m+str(i+1)] = round(d,4)
                record[m+'_pct'] = round(pair,4)
                record[m+'_adverse'] = bad
                record[m+'_aa_abs_pct'] = round(aa,4)
                if m in ('qps','cpu'):
                    record[m+'_flag'] = int(bad>=5 and abs(pair)>=5 and abs(pair)>2*aa)
            record['p99_us_diff'] = round(stats.median(cs['ship',r]['p99']-cs[b,r]['p99'] for r in range(6)),5)
            pairs.append(record)
    return arms,pairs

if __name__=='__main__':
    # pack results/ at the end of collection; otherwise regenerate summaries from raw files
    dest = Path(sys.argv[2]) if len(sys.argv)>2 else Path('results')
    dest.mkdir(exist_ok=True)
    if sys.argv[1]=='pack':
        final = [Path(k+'.jsonl') for k in EXPECTED]
        for f in final: assert len(f.read_text().splitlines()) == EXPECTED[f.stem], f
        write(dest/'raw.csv',list(ingest(final)))
        diag = [Path(k+'.jsonl') for k in (
            'initial','ablate','ablate8','change','usage','retainA','aevents','evt5','evt6',
            'screen12','screen2','screen3','screen4','screen4A','screen5','screen5A',
            'screen6','screen6A','screen7','screen7A','smoke','checkA')]
        if all(f.exists() for f in diag):
            write(dest/'screen.csv',list(ingest(diag)))
    with (dest/'raw.csv').open(newline='', encoding='utf8') as f:
        arms,pairs = report(csv.DictReader(f))
    write(dest/'medians.csv',arms)
    write(dest/'pairs.csv',pairs)
    for ref in ('head','base'):
        for metric in ('qps','cpu'):
            flagged = [r for r in pairs if r['reference']==ref and r[metric+'_flag']]
            print(ref,metric,'flags:',len(flagged))
            for r in flagged:
                print(*(r[k] for k in IDS[1:]),r[metric+'_pct'],r[metric+'_aa_abs_pct'])
