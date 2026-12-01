#!/usr/bin/env python3
"""Verify evidence/source identity and regenerate compact check receipts."""
import hashlib,json,re,subprocess
from pathlib import Path
here=Path(__file__).resolve().parent
repo=here.parents[2]
ev=here/'evidence'
def sha(x):return hashlib.sha256(x).hexdigest()
def rows(p):return [json.loads(x) for x in p.read_text().splitlines() if x]
receipts=[json.loads((ev/f'receipt-{s}.json').read_text()) for s in ['a','b']]
for rec in receipts:
 for p,v in rec['compiler_inputs'].items():
  blob=subprocess.check_output(['git','show','957598d:'+p],cwd=repo)
  assert sha(blob)==v['git_lf_sha256'],(rec['site'],p)
 for panel in ['open','batch','count']:
  for r in rows(ev/f"{panel}-{rec['site'].lower()}.jsonl"):
   assert r['binary_sha256']==rec['binaries'][r['arm']]['sha256']
   assert r['script_sha256']==sha((here/'perf81.py').read_bytes().replace(b'\r\n',b'\n'))
 for r in rows(ev/f"gate-level-{rec['site'].lower()}.jsonl"):
  assert r['binary_sha256']==rec['binaries']['study']['sha256']
for p in ['memory-a.jsonl','lifecycle-a.jsonl']:
 rr=rows(ev/p);assert len(rr)==6 and all(r['correct'] and r['errors']==0 for r in rr),p
for s in ['a','b']:
 assert len(rows(ev/f'gate-level-{s}.jsonl'))==12
assert len(rows(ev/'admission-b.jsonl'))==11
for line in (here/'SOURCE_SHA256SUMS').read_text().splitlines():
 expected,p=line.split(maxsplit=1)
 assert sha((repo/p).read_bytes().replace(b'\r\n',b'\n'))==expected,p
lines=['# Round 81 checks','','All commands exited zero on the final source. Ignored entries remain labeled, not counted as executed standalone checks.','']
for name in ['test-default-b.log','test-all-b.log','test-service-b.log','check-all-b.log']:
 text=(ev/name).read_text()
 assert 'error:' not in text and 'FAILED' not in text
 results=re.findall(r'test result: (.+)',text)
 lines += ['## '+name,'','\n'.join('- '+r for r in results) if results else 'All-features/all-targets check completed successfully.','']
lines += ['Ignored cases are child-process entrypoints; directory-sync helper remains inherited, not independently re-executed in this round. Core try_read borrowing/expiry/busy/panic test ran in the all-feature suite.','',
'Source identity: both environment receipts match every Git blob at 957598d after canonical LF normalization; primary performance/gate ELF hashes match those receipts. Final source manifest also verified.','',
'The semantic first attempt lacked redis-py in PYTHONPATH and produced no test result. It was rerun after enabling the existing redis-py 6.4.0 environment; the final semantic-level-a.jsonl is the passing result. No failed engine control was discarded.','',
'This is author-run correctness evidence, not independent reviewer acceptance. Tests cover real kernel sync return/error and process kill; no physical power-loss guarantee is inferred.']
(here/'CHECKS.md').write_text('\n'.join(lines)+'\n')
print('compiler inputs, ELF receipts, manifest, row counts and checks verified')

