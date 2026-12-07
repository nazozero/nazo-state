import csv
import json
import statistics
import sys
from collections import defaultdict
from pathlib import Path

root = Path(__file__).resolve().parent
groups = defaultdict(lambda: defaultdict(dict))
for line in (root / 'rounds.jsonl').read_text().splitlines():
    x = json.loads(line)
    assert x['verified_rows'] == x['rows']
    ds = groups[x['mode'],x['work'],x['bytes'],x['callers']][x['engine']]
    assert x['round'] not in ds
    ds[x['round']] = x
results = []
for k, d in groups.items():
    n, peer = d['nazo'], d['kevy']
    assert n.keys() == peer.keys() == {1,2,3,4}
    out = dict(zip(['mode','work','bytes','callers'], k))
    def med(ds, field):
        return statistics.median(x[field] for x in ds.values())
    for field in ['qps','cpu_ns_op','p99_us','p999_us','pss_kib','rss_kib','reopen_ms']:
        for name,a in d.items():
            out[f'{field}_{name}']=None if a[1][field] is None else round(med(a,field),3)
    ratio = [n[r]['qps']/peer[r]['qps'] for r in n]
    out['median_paired_qps_ratio']=round(statistics.median(ratio),3)
    out['min_paired_qps_ratio']=round(min(ratio),3)
    out['max_paired_qps_ratio']=round(max(ratio),3)
    results.append(out)
with (root/'summary.csv').open('w') as f:
    writer=csv.DictWriter(f,fieldnames=list(results[0]));writer.writeheader();writer.writerows(results)
for x in results:
    print(x['mode'], x['work'], x['bytes'], x['callers'], f"{x['qps_nazo']/1e6:.3f}/{x['qps_kevy']/1e6:.3f} M/s", f"{x['median_paired_qps_ratio']:.2f} [{x['min_paired_qps_ratio']:.2f},{x['max_paired_qps_ratio']:.2f}]", f"cpu {x['cpu_ns_op_nazo']}/{x['cpu_ns_op_kevy']} p99 {x['p99_us_nazo']}/{x['p99_us_kevy']} pss {x['pss_kib_nazo']}/{x['pss_kib_kevy']} reopen {x['reopen_ms_nazo']}/{x['reopen_ms_kevy']}")
