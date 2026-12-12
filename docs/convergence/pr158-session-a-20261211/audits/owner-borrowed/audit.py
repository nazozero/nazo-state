from pathlib import Path
import hashlib,json,re,shlex,zipfile
R=Path(__file__).resolve().parent
metadata=json.loads((R/'artifacts.json').read_text())
sha=lambda b:hashlib.sha256(b).hexdigest()
owner_sources={'parent':'8d74bc7f29a14ecb51203c5e14297300d0f29631','candidate':'f0e607e983cf6d8323ff25f985e1a12676bfd72a'}
bridge_pair=json.loads((R.parent/'borrowed-bridge-current/tools/research/borrowed_bridge_pair.json').read_text())
bridge_pair_hash=sha((R.parent/'borrowed-bridge-current/tools/research/borrowed_bridge_pair.json').read_bytes())
owner=[];bridge=[];summary=None;owner_contract=None;verified_members=0

def check(value,label):
 if not value:raise AssertionError(label)

for meta in metadata:
 path=R/(meta['group']+'-'+str(meta['id'])+'.zip');raw=path.read_bytes()
 check(len(raw)==meta['bytes'] and 'sha256:'+sha(raw)==meta['digest'],'GitHub artifact digest '+path.name)
 with zipfile.ZipFile(path) as z:
  check(z.testzip() is None,'CRC '+path.name)
  load=lambda name:json.loads(z.read(name))
  record={k:meta[k] for k in ['id','name','bytes','digest']}
  record['crc_passed']=True
  if meta['group']=='owner':
   arm,config=re.search(r'owner-(parent|candidate)-(full|no-lua|minimal)-',meta['name']).groups()
   status,plan,features,binaries=map(load,['status.json','plan.json','features.json','binaries.json'])
   files=load('files.json')
   for name,entry in files.items():
    data=z.read(name);check(len(data)==entry['bytes'] and sha(data)==entry['sha256'],'internal file '+name)
   verified_members+=len(files)
   check(status['status']=='correctness-passed' and status['runtime_passed'] and not status['performance_accepted'],'owner status')
   count=12 if config=='minimal' else 16
   check(plan['profile']=='test' and plan['configuration']==config and plan['required_test_count']==count,'owner plan')
   check(plan['base']=='5e8c32034265a12b35a156f99495fdf901088594','owner base')
   check({k:v['sha'] for k,v in plan['sources'].items()}==owner_sources,'owner sources')
   contract=(plan['oracle_files'],plan['gate_sha256'])
   if owner_contract is None:owner_contract=contract
   check(contract==owner_contract,'owner common oracle bytes')
   expected=plan['sources'][arm]['features']
   actual=features['actual_artifacts']
   for item in actual:
    name=item['target']['name']
    if name in ['nazo_state','nazo_state_server']:
     check(sorted(item['features'])==expected['core' if name=='nazo_state' else 'server'],'owner actual feature')
     check(item['fresh'] is False,'owner fresh compilation')
     for k,v in {'opt_level':'0','debuginfo':2,'debug_assertions':True,'overflow_checks':True}.items():check(item['profile'][k]==v,'owner actual profile '+k)
   compiled_lua=[a for a in actual if a['target']['name'].startswith(('lua_','nazo_lua_')) or a['target']['name']=='omnilua']
   check(bool(compiled_lua)==(config=='full'),'Lua dependency presence')
   check(bool(features['first_party_rustc']),'actual rustc commands')
   for line in features['first_party_rustc']:
    words=shlex.split(line.split('Running `',1)[1].rstrip('`'));flags={}
    for i,w in enumerate(words):
     if w=='-C':
      k,_,v=words[i+1].partition('=');flags[k]=v
    check(flags.get('opt-level','0')=='0' and flags.get('debuginfo')=='2','owner rustc O0/debug2')
   commands=[(name,load(name)) for name in z.namelist() if name.startswith('commands/') and name.endswith('.json')]
   done=status['completed_tests'];check(len(done)==count,'owner runtime count')
   check({(d['binary'],d['test']) for d in done}=={(binary,test) for binary,tests in plan['required_tests'].items() for test in tests},'owner exact roster')
   for d in done:
    entries=[(name,c) for name,c in commands if len(c['argv'])>1 and c['argv'][0]==binaries[d['binary']]['path'] and c['argv'][1]==d['test']]
    check(len(entries)==1,'one actual test process')
    name,c=entries[0];stem=name[:-5];out=z.read(stem+'.stdout');err=z.read(stem+'.stderr')
    check(c['exit']==0 and c['status']=='completed' and '--exact' in c['argv'],'exact command complete')
    check(sha(out)==d['stdout_sha256'] and sha(err)==d['stderr_sha256'],'test output digests')
    text=out.decode();check(re.search(r'^running 1 test\s*$',text,re.M) and re.search(r'^test result: ok\. 1 passed; 0 failed; 0 ignored;',text,re.M),'actual one-test pass')
    check('test '+d['test']+' ...' in text,'actual test name')
   record.update(arm=arm,configuration=config,source=owner_sources[arm],actual_tests=count,verified_files=len(files),profile='O0 ordinary test, debuginfo=2',runtime_passed=True)
   owner.append(record)
  elif 'paired-summary' in meta['name']:
   summary=load('paired-summary.json');check(summary['pass'] and summary['debug_only'] and not summary['performance_measured'],'paired summary status')
  else:
   receipt=load('receipt.json');arm=receipt['arm'];config=receipt['configuration'];count=43 if config=='full-core' else 36
   check(receipt['pass'] and receipt['source_sha']==bridge_pair['arms'][arm] and receipt['source_tree']==bridge_pair['source_trees'][arm],'bridge source/pass')
   check(receipt['pair_sha256']==bridge_pair_hash and receipt['test_roster_sha256']==bridge_pair['test_roster_sha256'],'bridge frozen pair/roster')
   check(receipt['common_test_files']==bridge_pair['common_test_files'],'bridge common source hashes')
   check(receipt['expected_test_count']==len(receipt['test_results'])==count,'bridge runtime count')
   check(receipt['build']['exit_code']==0 and not receipt['build']['timed_out'] and sha(z.read(receipt['build']['log']))==receipt['build']['log_sha256'],'bridge actual build')
   verified_members+=1
   for artifact in load('artifacts.json').values():
    check(artifact['fresh'] is False,'bridge actual fresh binary')
    for k,v in {'opt_level':'0','debuginfo':0,'debug_assertions':True,'overflow_checks':True,'test':True}.items():check(artifact['profile'][k]==v,'bridge actual profile '+k)
   selected={(target,name) for target,names in receipt['selected_tests'].items() for name in names}
   check({(t['target'],t['name']) for t in receipt['test_results']}==selected,'bridge exact selected roster')
   for test in receipt['test_results']:
    data=z.read(test['log']);verified_members+=1
    check(sha(data)==test['log_sha256'] and test['pass'] and test['exit_code']==0 and not test['timed_out'],'bridge raw individual result')
    text=data.decode();check(re.search(r'^test '+re.escape(test['name'])+r' \.\.\. ok$',text,re.M) and re.search(r'^test result: ok\. 1 passed; 0 failed; 0 ignored; 0 measured;',text,re.M),'bridge one exact execution')
   for binary,listing in receipt['binary_listings'].items():
    data=z.read(listing['listing']['log']);verified_members+=1;check(sha(data)==listing['listing']['log_sha256'],'bridge raw inventory')
   record.update(arm=arm,configuration=config,source=receipt['source_sha'],actual_tests=count,layout=receipt['layout'],profile='O0 explicit debug=0',runtime_passed=True)
   bridge.append(record)
check(len(owner)==6 and sum(r['actual_tests'] for r in owner)==88,'owner full completed matrix')
check(len(bridge)==4 and sum(r['actual_tests'] for r in bridge)==158,'bridge full completed matrix')
for config in ['full-core','without-search-core']:
 rows={r['arm']:r for r in bridge if r['configuration']==config}
 check(rows['parent']['layout']==rows['candidate']['layout'],'unchanged borrowed layout')
 check(rows['candidate']['layout']==summary['configurations'][config]['candidate_layout'],'paired summary raw layout')
 check(summary['configurations'][config]['passed_per_arm']==rows['candidate']['actual_tests'],'paired summary raw count')
report={'schema':1,'owner':{'run_id':48815275672,'source_pair':owner_sources,'actual_tests':88,'artifacts':owner,'correctness_verified':True,'performance_accepted':False,'previous_failure_run':48812144945,'previous_failure_boundary':'six E0308 jobs, zero runtime tests; unchanged assertions with exact shared type/format corrections'},'borrowed':{'run_id':48815562057,'source_pair':bridge_pair['arms'],'actual_tests':158,'artifacts':bridge,'correctness_verified':True,'performance_accepted':False,'layout_equal_within_each_configuration':True},'github_artifacts_verified':len(metadata),'raw_zip_bytes':sum(a['bytes'] for a in metadata),'checksummed_internal_evidence_members':verified_members,'elf_scope':'actual artifact identity, compiler features/profile, digest and execution command; ELF payloads are not in these correctness artifacts','storage':'original raw ZIPs remain in their GitHub runs; no duplicate archival or runtime repeats'}
(R/'audit-summary.json').write_text(json.dumps(report,indent=2,sort_keys=True)+'\n')
print(json.dumps({'owner_actual_tests':88,'borrowed_actual_tests':158,'github_artifacts_verified':len(metadata),'checksummed_evidence':verified_members,'performance_accepted':False}))
