"""Replay the F smoke tables from immutable raw measurements, without benchmarking."""
import argparse
import csv
import hashlib
import json
import math
from pathlib import Path

def sha(data):
    return hashlib.sha256(data).hexdigest()

def rows(path):
    return [json.loads(line) for line in path.read_bytes().splitlines()]

parser=argparse.ArgumentParser(description=__doc__)
parser.add_argument('path',type=Path,help='integration-evidence directory on the frozen SHA')
args=parser.parse_args()
e=args.path
wire=rows(e/'wire-smoke.jsonl')
header=wire.pop(0)
assert len(wire)==32 and header['args']['ops']==65536
pairs={}
for mode in ('memory','sync'):
    for case in ('get1','exists1','two','eight'):
        data=[]
        for rep in (1,2):
            pair=[r for r in wire if (r['mode'],r['case'],r['round'])==(mode,case,rep)]
            assert len(pair)==2 and all(r['record']=='timed' and r['ops']==65536 and r['depth']==32 for r in pair)
            a,b=[next(r for r in pair if r['arm']==name) for name in ('dynamic','baseline')]
            total=lambda x:x['client_cpu_ns']+x['server_cpu_ns']
            data.append(dict(rep=rep,throughput=b['elapsed_ns']/a['elapsed_ns'],
                             server_cpu_per_op=a['server_cpu_ns']/b['server_cpu_ns'],
                             client_cpu_per_op=a['client_cpu_ns']/b['client_cpu_ns'],
                             combined_cpu_per_op=total(a)/total(b)))
        pairs[mode+'/'+case]=data

raw={sha(line):json.loads(line) for line in (e/'native-raw.jsonl').read_bytes().splitlines(keepends=True)}
table=list(csv.DictReader((e/'native-smoke.csv').open()))
assert len(raw)==len(table)==8 and set(raw)=={r['raw_sha256'] for r in table}
for row in table:
    rec=raw[row['raw_sha256']]
    measurement=rec['result']['measurement']
    n=measurement['operations']
    wt=measurement['workers'][0]['elapsed_seconds']
    role='transactions' if row['work']=='tx2' else 'read_operations'
    assert rec['config']['seed']==int(row['seed']) and rec['config']['workload']==row['work']
    assert n==measurement[role]==int(row['ops'])==2_000_000
    assert rec['result']['warmup']['operations']==256000 and rec['result']['warmup']['errors']==0
    assert rec['result']['oracle']['passed'] and rec['result']['oracle']['verified_keys']==8192
    assert measurement['latency']['samples']==measurement['errors']==0
    for key,expected in [('wall_s',wt),('ops_s', n/wt),('process_cpu_ns_op',measurement['client_cpu_ns']/n),
                         ('worker_cpu_ns_op',measurement['worker_cpu_ns']/n)]:
        assert math.isclose(float(row[key]),expected,rel_tol=1e-9),(key,expected)
    assert measurement['elapsed_seconds']==2.0
native={}
for case in ('read','tx2'):
    rr=[]
    for rep in ('1','2'):
        pair=[r for r in table if r['rep']==rep and r['work']==case]
        a,b=[next(r for r in pair if r['arm']==name) for name in ('integration','af')]
        ratio=lambda key:float(a[key])/float(b[key])
        rr.append(dict(rep=rep,throughput=ratio('ops_s'),process_cpu_op=ratio('process_cpu_ns_op'),
                       rss=ratio('rss_peak_kib'),pss=ratio('pss_peak_kib')))
    native[case]=rr
print(json.dumps(dict(wire_checked_replies=len(wire)*65536,wire_pairs=pairs,
                      wire_elf=header['binary_sha256'],native_measurement_processes=len(table),native_pairs=native,
                      source_file_sha256={f:sha((e/f).read_bytes()) for f in ['wire-smoke.jsonl','native-smoke.csv','native-raw.jsonl']},
                      qualifications=['two repetitions per formal cell vs five required','no request latency samples',
                                      'wire timed commands read-only in both store modes',
                                      'native CSV uses actual single worker elapsed time; raw aggregate elapsed_seconds and ops/s encode the nominal 2 s driver parameter']),indent=2))
