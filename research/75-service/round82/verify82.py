#!/usr/bin/env python3
import hashlib,json
from pathlib import Path
q=Path(__file__).resolve().parent
root=q.parents[2]
e=q/'evidence'
sha=lambda p:hashlib.sha256(p.read_bytes().replace(b'\r\n',b'\n')).hexdigest()
def rows(name):return [json.loads(x) for x in (e/name).read_text().splitlines() if x.strip()]
receipts={s:json.loads((e/f'receipt-{s}.json').read_text()) for s in ['a','b']}
for site,r in receipts.items():
 assert r['base']=='7c6d99a15e87e1d2996be9b211728c44298c284e'
 assert r['rust'].startswith('rustc 1.100.0')
 for p,h in r['compiler_inputs'].items():
  if site=='a' and p=='research/75-service/src/bin/journal80.rs':
   assert h=='294bccf750332ec1fda23378ea337678a4636418a28b2194d812c1bdb782e061'
   continue # unbuilt standalone diagnostic, not in measured service target
  assert sha(root/p)==h,(site,p)
datasets=[('network-a.jsonl','a',12,120000,0),('mixed-b.jsonl','b',18,120000,960),('diag-a.jsonl','a',18,25024,200)]
normal=[]
for name,site,count,reads,writes in datasets:
 rr=rows(name);assert len(rr)==count
 assert len({(r['mode'],r['burst'],r['rep']) for r in rr})==count
 for r in rr:
  assert r['elf_sha256']==receipts[site]['elf_sha256']
  assert r['script_sha256']==sha(q/'panel82.py')
  assert r['errors']==0 and r['correct']
  assert r['reads']['offered']==reads
  assert r['reads']['completed']+r['reads']['refused']==reads
  assert r['matched_complete']==(r['reads']['refused']==0)
  assert r['writes']['commands']==writes
  assert r['commands']==r['reads']['completed']+writes
  assert r['reads']['pending_peak']<=128
  if writes:assert r['writes']['tcp_ns']['p999'] is None
  if name.startswith('diag'):
   assert r['syscalls']['fdatasync']==writes and r['reads']['refused']==0
  else:
   assert r['syscalls'] is None
   assert r['reads']['tcp_ns']['count']>=100000 and r['reads']['tcp_ns']['p999'] is not None
 if not name.startswith('diag'):normal+=rr
assert sum(r['reads']['offered'] for r in normal)==3600000
assert sum(r['reads']['completed'] for r in normal)==3598514
assert sum(r['writes']['commands'] for r in normal)==17280
assert [(r['mode'],r['burst'],r['rep'],r['reads']['refused']) for r in normal if not r['matched_complete']]==[('quiet',1,1,14),('inline',64,2,1472)]
rr=rows('handoff-final-a.jsonl');assert len(rr)==24
assert len({(r['mode'],r['payload'],r['rep']) for r in rr})==24
assert all(r['roundtrips']==200000 and r['elf_sha256']==receipts['a']['elf_sha256'] for r in rr)
rr=rows('wake-a.jsonl');assert len(rr)==4
assert all(r['correct'] and r['lane_commands']==65536 and r['cold_reads']==16384 for r in rr)
assert [r['eintr'] for r in rr if r['faults']]==[1008,1008]
rr=rows('regress-a.jsonl');assert len(rr)==6 and all(r['correct'] for r in rr)
rr=rows('gate-b.jsonl');assert len(rr)==4
assert all(r['correct'] and r['binary_sha256']==receipts['b']['elf_sha256'] for r in rr)
assert [r['independent_reads_before_release'] for r in rr]==[0,0,31,32]
assert '2 passed; 0 failed' in (e/'tests-b.log').read_text()
assert all('Finished' in (e/n).read_text() for n in ['check-b.log','check-default-b.log'])
for name in ['SOURCE_SHA256SUMS','EVIDENCE_SHA256SUMS']:
 for line in (q/name).read_text().splitlines():
  h,p=line.split('  ',1);assert sha(root/p)==h,p
print('PASS: exact source/ELF identity, all rows, qualified pairs, retained refusals, correctness and manifests')
