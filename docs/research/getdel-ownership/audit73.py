"""Recompute the #73 corpus receipt. Optional argument: directory of extracted tables."""
import csv
import hashlib
import io
import json
from pathlib import Path
import re
import statistics
import sys
import urllib.request

groups = {'closed':[7304075663,7304076644,7304077482],'segments':[7304080202],
          'allocator_futex':[7304078399],'open':[7304079233],'pacing':[7304081202],
          'linked_traces':[7304082150,7304083091]}
data={}; hashes={}
for group,ids in groups.items():
    data[group]=[]
    for cid in ids:
        ext='jsonl' if group=='linked_traces' else 'csv'
        if len(sys.argv)>1:
            text=(Path(sys.argv[1])/f'f42source73-{cid}.{ext}').read_text()
        else:
            url=f'https://api.github.com/repos/nazozero/nazo-state/issues/comments/{cid}'
            with urllib.request.urlopen(url) as reply: body=json.load(reply)['body']
            text=re.search(r'```'+ext+r'\n([\s\S]+?)\n```',body).group(1)+'\n'
        hashes[cid]=hashlib.sha256(text.encode()).hexdigest()
        rows=[json.loads(l) for l in text.splitlines()] if ext=='jsonl' else list(csv.DictReader(io.StringIO(text)))
        data[group].extend(rows)
counts={k:len(v) for k,v in data.items()}
assert list(counts.values())[:5]==[528,156,56,80,16]
for g in ('closed','segments','open','pacing'):
    assert all(int(r['errors'])==0 for r in data[g])
assert all(r['oracle']=='True' for r in data['allocator_futex'])
def med(v):return round(statistics.median(v),5)
sites={}
for site in ('1','2'):
    rows={(r['engine'],r['mode'],int(r['rep']),int(r['sample'])):r for r in data['closed']
          if r['site']==site and r['work']=='getdel'}
    def ratios(mode,sample,field,reverse=False):
        pairs=[(int(rows['nazo',mode,i,sample][field]),int(rows['kevy',mode,i,sample][field])) for i in range(6)]
        return [b/a if reverse else a/b for a,b in pairs]
    sites[site]={}
    for mode in ('value','exists','defer','defer_exists'):
        assert ('nazo',mode,0,0) in rows
        v=ratios(mode,0,'cpu_ns')
        sites[site][mode]={'rate':med(ratios(mode,0,'wall_ns',True)),'cpu':med(v),'cpu_N_over_K_rounds':sum(i>1 for i in v),
                           'p999':med(ratios(mode,4,'api_p999'))}
open_gate={}
for fenced in ('True','False'):
    rr=[r for r in data['open'] if r['trace']=='False' and r['fenced']==fenced]
    open_gate[fenced]=dict(pass_count=sum(r['cpu_accounting_qualified']=='True' for r in rr),total=len(rr))
print(json.dumps({'source':'https://github.com/nazozero/nazo-state/issues/73','counts':counts,
                  'record_total_excluding_linked_traces':sum(list(counts.values())[:5]),
                  'csv_or_jsonl_sha256_including_final_lf':hashes,'getdel_paired':sites,
                  'untraced_open_gate_by_fenced':open_gate},indent=2))
