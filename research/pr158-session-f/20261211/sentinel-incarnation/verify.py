#!/usr/bin/env python3
"""Recheck retained Sentinel evidence and reconstruct both source trees from Git."""
import argparse, hashlib, io, json, pathlib, re, subprocess, tempfile, zipfile
BASE='4b416d3c74691510a3a2bec69d119de93d9d2979'
HEAD='7a5a45deda8132178b4800aca7f4b9eb354d2d17'
ZIP_SHA='11d711364e20c506662b5798ababc0117cc198d7f65040573fbbd498c1348953'
COMMON='ea89431fa3deebdce8070845cb10b0aaf66b18b96307c68c72918f4245cd1068'
DELTA='bf34658ad9375950679329ba750b956b99a47040a28ea760cb03aa0d7a5b6ac7'
FEATURES=['default','probabilistic','sentinel','timeseries','vector']
MARKERS=['stale lifecycle observations crossed ownership',"same-auth REMOVE/re-add reused the removed owner's transport or timers"]
a=argparse.ArgumentParser();a.add_argument('--repo',type=pathlib.Path,required=True);a.add_argument('--zip',type=pathlib.Path,required=True);a.add_argument('--output',type=pathlib.Path,required=True);args=a.parse_args()
checks=0
def check(ok, label):
 global checks
 checks+=1
 if not ok: raise AssertionError(label)
def sha(data): return hashlib.sha256(data).hexdigest()
def git(*argv): return subprocess.check_output(['git','-C',str(args.repo),*argv])
raw=args.zip.read_bytes();check(sha(raw)==ZIP_SHA,'original ZIP SHA')
with zipfile.ZipFile(io.BytesIO(raw)) as z:
 check(z.testzip() is None,'ZIP CRC')
 names=[x.filename for x in z.infolist() if not x.is_dir()]
 check(len(names)==len(set(names)),'unique ZIP paths')
 check(all(not pathlib.PurePosixPath(n).is_absolute() and '..' not in pathlib.PurePosixPath(n).parts for n in names),'safe ZIP paths')
 data={n:z.read(n) for n in names}
check(sha(data['common.patch'])==COMMON,'common patch identity');check(sha(data['candidate.patch'])==DELTA,'candidate patch identity')
load=lambda n: json.loads(data[n])
run=load('run.json');check(run['base']==BASE and run['harness_head']==HEAD,'frozen commits')
check(all(run[x] is True for x in ['complete','passed','final_source_unchanged','common_tests_identical']),'run complete')
check(run['performance_eligible'] is False,'correctness only')
for p,h in run['harness_files'].items(): check(sha(git('show',f'{HEAD}:tools/research/pr158_session_f/{p}'))==h,'harness '+p)
builds={arm:load(arm+'-build/manifest.json') for arm in ['parent','candidate']}
check(set(builds['parent']['source_sha256'])==set(builds['candidate']['source_sha256']),'source path equality')
paths=sorted(builds['parent']['source_sha256']);check(len(paths)==520,'520 source inputs')
# Read all baseline source objects in a single Git batch; the newly-added oracle is absent.
proc=subprocess.run(['git','-C',str(args.repo),'cat-file','--batch'],input=''.join(f'{BASE}:{p}\n' for p in paths).encode(),stdout=subprocess.PIPE,check=True)
s=io.BytesIO(proc.stdout);base={}
for p in paths:
 header=s.readline().decode().strip()
 if header.endswith(' missing'):
  check(p.endswith('/sentinel/incarnation_tests.rs'),'only new oracle absent from base');continue
 oid,kind,size=header.split();check(kind=='blob','baseline blob '+p);b=s.read(int(size));check(s.read(1)==b'\n','batch framing');base[p]=b
changed=['crates/nazo-state-server/src/sentinel.rs','crates/nazo-state-server/src/sentinel/monitor.rs','crates/nazo-state-server/src/sentinel/timeout_tests.rs','crates/nazo-state-server/src/sentinel/incarnation_tests.rs']
with tempfile.TemporaryDirectory(prefix='f-sentinel-review-') as td:
 t=pathlib.Path(td);subprocess.run(['git','init','-q',str(t)],check=True)
 for p in changed:
  if p in base:
   f=t/p;f.parent.mkdir(parents=True,exist_ok=True);f.write_bytes(base[p])
 source_maps={}
 for arm,patch in [('parent','common.patch'),('candidate','candidate.patch')]:
  subprocess.run(['git','-C',str(t),'apply','--whitespace=error-all','-'],input=data[patch],check=True)
  hashes={p:sha((t/p).read_bytes() if p in changed else base[p]) for p in paths}
  check(hashes==builds[arm]['source_sha256'],arm+' exact reconstructed source set')
  for p,h in hashes.items():check(h==builds[arm]['source_sha256'][p],arm+' source '+p)
  source_maps[arm]=hashes
for p,h in run['common_test_sha256'].items():
 check(source_maps['parent'][p]==h and source_maps['candidate'][p]==h,'unchanged shared oracle '+p)
summary={}
for arm in ['parent','candidate']:
 b=builds[arm];r=load(arm+'/results.json')
 check(r==run[arm],arm+' run/result identity')
 check(b['complete'] and b['source_unchanged'] and b['base']==BASE,arm+' build complete')
 check(r['binary_sha256']==b['binary_sha256'],arm+' ELF receipt identity')
 check(b['build']['exit_code']==0 and b['build']['complete'],arm+' compile succeeded')
 check(sha(data[arm+'-build/'+b['build']['log']])==b['build']['log_sha256'],arm+' build log hash')
 messages=[]
 for line in data[arm+'-build/build.log'].decode().splitlines():
  try: messages.append(json.loads(line))
  except ValueError: pass
 selected=b['selected_artifact'];check(selected in messages,arm+' actual artifact in Cargo stdout')
 check(selected['features']==FEATURES,arm+' default service features')
 check(selected['profile']=={'debug_assertions':True,'debuginfo':0,'opt_level':'0','overflow_checks':True,'test':True},arm+' O0 libtest profile')
 check(any(x.get('reason')=='build-finished' and x.get('success') is True for x in messages),arm+' Cargo build-finished true')
 check(len(r['results'])==10 and r['complete'] and r['all_match_expected'],arm+' 10 complete observations')
 for index,row in enumerate(r['results']):
  log=data[arm+'/'+row['log']];text=log.decode();check(sha(log)==row['log_sha256'],arm+' log '+row['test'])
  expected=arm=='candidate' or index>=2
  check(row['expected_passed']==expected and row['passed']==expected and row['exit_code']==(0 if expected else 101),arm+' exact outcome')
  check(row['matches_expected'] and not row['external_timeout'] and row['process_error'] is None,arm+' no timeout/process error')
  command=row['command'];check(row['test'] in command and '--exact' in command and '--test-threads=1' in command,arm+' exact invocation')
  check('running 1 test' in text and ('test '+row['test']) in text,arm+' nonzero named test')
  summaries=re.findall(r'^test result: (ok|FAILED)\. (\d+) passed; (\d+) failed; (\d+) ignored;',text,re.M)
  check(bool(summaries) and summaries[-1]==(('ok','1','0','0') if expected else ('FAILED','0','1','0')),arm+' final exact summary')
  if not expected: check(MARKERS[index] in text,arm+' precise known marker')
 first=data[arm+'/'+r['results'][0]['log']].decode();flags=re.findall(r'incarnation oracle: .*: (true|false)$',first,re.M)
 check(flags==(['false']*6 if arm=='parent' else ['true']*6),arm+' six stale-result observations')
 second=data[arm+'/'+r['results'][1]['log']].decode();check(('fresh_info=true closed=true' if arm=='candidate' else 'fresh_info=false closed=false') in second,arm+' peer replacement result')
 if arm=='candidate':check('accepted: 6' in second and 'closed: {1, 2}' in second and '3: "beta", 4: "beta", 5: "alpha", 6: "alpha"' in second,'same-auth replacement and unrelated reuse')
 summary[arm]={'passed':sum(x['passed'] for x in r['results']),'expected_failures':sum(not x['passed'] for x in r['results']),'sources':len(paths),'binary_sha256_recorded_not_rehashed':b['binary_sha256']}
check(builds['parent']['build']['cwd']==builds['candidate']['build']['cwd'],'same sequential checkout path')
check(builds['parent']['environment']==builds['candidate']['environment'],'same build environment/target')
for name in names:
 if name.endswith('.log.receipt.json'):
  receipt=load(name);check(receipt['complete'] and receipt['exit_code']==0,'successful command receipt '+name)
  check(sha(data[str(pathlib.PurePosixPath(name).parent / receipt['log'])])==receipt['log_sha256'],'command log hash '+name)
full=data['candidate-all-lib.log'].decode();check(re.findall(r'^test result: ok\. (\d+) passed; (\d+) failed; (\d+) ignored;.*$',full,re.M)[-1]==('166','0','0'),'full candidate lib166')
report={'schema':'f-sentinel-incarnation-independent-review/v1','base':BASE,'harness_head':HEAD,'zip_sha256':ZIP_SHA,'checks':checks,'failures':0,'archive_files':len(names),'arms':summary,'full_candidate_lib':{'passed':166,'failed':0,'ignored':0},'source_delta_paths':[p for p in paths if source_maps['parent'][p]!=source_maps['candidate'][p]],'binary_rehash':False,'binary_note':'Original artifact excludes libtest ELF bytes; hashes are runner records cross-checked between build and execution receipts, not local ELF rehashes.','scope':'O0 same-source correctness; no performance, complete advance-phase, or SET/RESET revision claim.'}
args.output.write_text(json.dumps(report,indent=2)+'\n');print(json.dumps(report,indent=2))
