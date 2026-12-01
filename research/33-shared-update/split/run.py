import csv, json, statistics, subprocess, sys
from collections import Counter, defaultdict
from pathlib import Path

binary = Path(sys.argv[1]).resolve()
raw = Path("raw")
raw.mkdir(exist_ok=True)
commands = []
rows = []
for rep in range(6):
    modes = ["plain","samples"] if rep % 2 == 0 else ["samples","plain"]
    if not rep: modes.insert(0,"audit")
    for mode in modes:
        n=32768 if mode == "audit" else 524288
        cmd=[str(binary),"2,3,4,5",str(n),str(412+rep),mode]
        output=subprocess.check_output(cmd,text=True,timeout=180)
        dest=raw/f"{mode}-{rep}.jsonl"
        dest.write_text(output)
        block = [json.loads(line) for line in output.splitlines()]
        assert len(block) == 8
        for shards in block[0]["all_shards"]:
            assert len(shards)==80 and sorted(Counter(shards).values()) == [4]*20
        for set_id in [0,1]:
            one_set=[r for r in block if r['set']==set_id]
            assert len({tuple(r['active_keys']) for r in one_set})==1
            for r in one_set:
                assert r['per_key_final'] == n//4 and len(set(r['key_shards'])) == r['width']
        commands.append({"file":str(dest),"argv":cmd})
        for r in block: r['rep']=rep
        rows.extend(block)
        print(dest,flush=True)
Path("commands.jsonl").write_text("".join(json.dumps(c)+"\n" for c in commands))
def write(path,x):
    with Path(path).open('w',newline='') as f:
        w=csv.DictWriter(f,list(x[0]))
        w.writeheader()
        w.writerows(x)
data = []
for row in rows:
    r={k:row[k] for k in ['mode','rep','seed','set','table','position','layout','width','calls','ops_s','cpu_ns_op','rss_kib_ready','pss_kib_ready','exact_key_owner_changes','adjacent_returns']}
    for q in ['p95_ns','p99_ns','p999_ns']: r[q] = (row['api'] or {}).get(q)
    data.append(r)
write('results.csv',data)
pairs=defaultdict(list)
summary=[]
for mode in ['plain','samples']:
    for layout in ['private','shared']:
        subset=[r for r in data if r['mode']==mode and r['layout']==layout]
        for width in [4,16]:
            arm=[r for r in subset if r['width']==width]
            metrics={k:statistics.median(r[k] for r in arm) for k in ['ops_s','cpu_ns_op','rss_kib_ready','pss_kib_ready']+(['p95_ns','p99_ns','p999_ns'] if mode=='samples' else [])}
            summary.append(dict(mode=mode,layout=layout,width=width,pairs=len(arm),**{k:metrics.get(k) for k in ['ops_s','cpu_ns_op','rss_kib_ready','pss_kib_ready','p95_ns','p99_ns','p999_ns']}))
        for rep in range(6):
            for set_id in [0,1]:
                pair={r['width']:r for r in subset if r['rep']==rep and r['set']==set_id}
                for k in ['ops_s','cpu_ns_op']+(['p95_ns','p99_ns','p999_ns'] if mode=='samples' else []):
                    pairs[(mode,layout,k)].append(pair[16][k]/pair[4][k])
write('summary.csv',summary)
write('paired.csv',[dict(mode=m,layout=l,metric=k,ratios=len(xs),median=statistics.median(xs),minimum=min(xs),maximum=max(xs),above_one=sum(x>1 for x in xs)) for (m,l,k),xs in pairs.items()])
