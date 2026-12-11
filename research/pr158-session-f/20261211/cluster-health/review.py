import argparse, binascii, collections, datetime, hashlib, itertools, json, math, pathlib, random, re, statistics, struct, subprocess, tarfile, zipfile
parser=argparse.ArgumentParser(description='Read-only independent reconstruction of F health run 48771154880. Full mode verifies original ZIP including server ELFs. --retained-only verifies retained non-ELF evidence and recomputes all metrics without that ZIP; omitted server ELFs remain recorded identities. Both modes need local Git objects for base3207/harness7411. Never compiles or executes a recorded binary.')
parser.add_argument('--repo', type=pathlib.Path, default=pathlib.Path('/workspace/scratch/7762e8fd4970/perf-f'))
parser.add_argument('--artifact-dir', type=pathlib.Path, default=pathlib.Path('/workspace/scratch/7762e8fd4970/validation/health-run-48771154880'))
parser.add_argument('--artifact-zip', type=pathlib.Path)
parser.add_argument('--retained-only', action='store_true', help='Verify retained non-server-ELF evidence and recompute all source/measurement/gate results without the original ZIP. Server ELF hashes are recorded identities only, never rehashed in this mode.')
parser.add_argument('--original-members', type=pathlib.Path, help='Required for --retained-only; original-members.json from the retained research bundle')
parser.add_argument('--retained-archive', type=pathlib.Path, help='Optional raw-evidence.tar.xz: additionally stream-verify its exact member set and bytes against original-members.json')
parser.add_argument('--extraction-receipt', type=pathlib.Path)
parser.add_argument('--output', type=pathlib.Path, default=pathlib.Path('/workspace/scratch/7762e8fd4970/validation/health-review-48771154880-recomputed.json'))
cli=parser.parse_args()
if cli.retained_only and not cli.original_members:
    parser.error('--retained-only requires --original-members')
if cli.retained_archive and not cli.retained_only:
    parser.error('--retained-archive requires --retained-only')
R=cli.artifact_dir.resolve()
REPO=cli.repo.resolve()
BASE='3207c15d75d926846fde6d3e368d4de81a4dca3d'
HARNESS='7411d47f631994b5248470fb3f216ed2519fe898'
Z=cli.artifact_zip.resolve() if cli.artifact_zip else R.with_suffix('.zip')
extraction_path=cli.extraction_receipt.resolve() if cli.extraction_receipt else R.with_name(R.name+'-extraction.json')
checks=collections.Counter(); failures=[]
def check(v, label, detail=None):
 checks[label.split(':')[0]]+=1
 if not v: failures.append({'check':label,'detail':detail})
def close(a,b,label):
 check(isinstance(a,(float,int)) and math.isfinite(a) and math.isclose(a,b,rel_tol=1e-12,abs_tol=1e-8),label,[a,b])
def sha(b):return hashlib.sha256(b).hexdigest()
def hashfile(p):
 h=hashlib.sha256()
 with p.open('rb') as f:
  for b in iter(lambda:f.read(1024*1024),b''):h.update(b)
 return h.hexdigest()
def readj(p):return json.loads((R/p).read_text())
def dt(s):return datetime.datetime.fromisoformat(s)
def rel(s):return s.split('/pr158-f-health-results/',1)[1]
def git(*args):return subprocess.check_output(['git','-C',str(REPO),*args])
def blobs(ref, paths):
 raw=subprocess.check_output(['git','-C',str(REPO),'cat-file','--batch'],input=b''.join((ref+':'+p+'\n').encode() for p in paths))
 pos=0; out={}
 for p in paths:
  end=raw.index(b'\n',pos);header=raw[pos:end].split();check(len(header)==3 and header[1]==b'blob','git:blob:'+p)
  size=int(header[2]);out[p]=raw[end+1:end+1+size];pos=end+size+2
 check(pos==len(raw),'git:batch_consumed')
 return out
# Full mode rehashes the uploaded ZIP including both server ELFs. Retained
# mode verifies only available evidence bytes and clearly labels omitted ELFs.
EXPECTED_ZIP_SHA='01478a51d40c0eb1c07e2d49a9d1d393c77c07bd989bd25dff27ff644597765c'
EXPECTED_ZIP_BYTES=39657986
SERVER_MEMBERS=('builds/parent/server','builds/candidate/server')
ELF_MEMBERS=(*SERVER_MEMBERS,'wire/wire-driver')
inventory=readj('file-hashes.json')['files'];members={};elf_headers={};retained_archive=None
if cli.retained_only:
    original=json.loads(cli.original_members.read_text())
    check(len(original)==1958,'retained:original_member_count')
    check({n for n,v in original.items() if not v['included']}==set(SERVER_MEMBERS),'retained:only_two_omitted_server_ELFs')
    extraction={n:{'bytes':v['bytes'],'sha256':v['sha256'],'extracted':v['included']} for n,v in original.items()}
    zipsha=EXPECTED_ZIP_SHA;archive_bytes=EXPECTED_ZIP_BYTES
    actual_files={str(f.relative_to(R)) for f in R.rglob('*') if f.is_file()}
    check(actual_files=={n for n,v in original.items() if v['included']},'retained:exact_extracted_file_set',sorted(actual_files^{n for n,v in original.items() if v['included']}))
    for name,v in original.items():
        check(not pathlib.PurePosixPath(name).is_absolute() and '..' not in pathlib.PurePosixPath(name).parts,'retained:relative_path:'+name)
        entry={k:v[k] for k in ('bytes','sha256')};members[name]=entry
        if name in inventory:check(inventory[name]==entry,'retained:original_inventory:'+name)
        else:check(name=='file-hashes.json','retained:unlisted_member',name)
        if v['included']:
            path=R/name;check(path.is_file() and path.stat().st_size==v['bytes'] and hashfile(path)==v['sha256'],'retained:available_bytes:'+name)
            if name in ELF_MEMBERS:
                with path.open('rb') as stream:header=stream.read(64)
                check(header[:4]==b'\x7fELF' and header[4:6]==b'\x02\x01' and struct.unpack('<H',header[18:20])[0]==62,'retained:ELF_header:'+name)
                elf_headers[name]={'format':'ELF64 little endian x86-64','verification':'available_bytes_rehashed',**entry}
        else:
            elf_headers[name]={'verification':'recorded_identity_only_NOT_rehashed','format':'not_independently_observed_in_retained_mode',**entry}
    if cli.retained_archive:
        archive_hash=hashfile(cli.retained_archive);tar_members={}
        with tarfile.open(cli.retained_archive,'r:xz') as t:
            for info in t:
                check(info.isfile() and info.name not in tar_members,'retained:tar_regular_unique:'+info.name)
                h=hashlib.sha256();size=0
                with t.extractfile(info) as stream:
                    for data in iter(lambda:stream.read(1024*1024),b''):h.update(data);size+=len(data)
                entry={'bytes':size,'sha256':h.hexdigest()};tar_members[info.name]=entry
                check(info.name in original and original[info.name]['included'] and entry==members.get(info.name),'retained:tar_member_bytes:'+info.name)
        check(set(tar_members)=={n for n,v in original.items() if v['included']},'retained:tar_exact_member_set')
        retained_archive={'path':str(cli.retained_archive),'bytes':cli.retained_archive.stat().st_size,'sha256':archive_hash,'members':len(tar_members),'all_member_bytes_rehashed':True}
else:
    zipsha=hashfile(Z);archive_bytes=Z.stat().st_size
    check(zipsha==EXPECTED_ZIP_SHA,'archive:zipsha');check(archive_bytes==EXPECTED_ZIP_BYTES,'archive:zipbytes')
    extraction=json.loads(extraction_path.read_text())
    with zipfile.ZipFile(Z) as z:
        check(len(z.namelist())==len(set(z.namelist())),'archive:unique_names')
        for inf in z.infolist():
            h=hashlib.sha256();n=0;header=b''
            with z.open(inf) as f:
                for data in iter(lambda:f.read(1024*1024),b''):
                    if not n:header=data[:64]
                    h.update(data);n+=len(data)
            entry={'bytes':n,'sha256':h.hexdigest()};members[inf.filename]=entry
            check(n==inf.file_size,'archive:size:'+inf.filename)
            check({k:extraction[inf.filename][k] for k in entry}==entry,'archive:extraction_receipt:'+inf.filename)
            if inf.filename in inventory:check(inventory[inf.filename]==entry,'archive:original_inventory:'+inf.filename)
            else:check(inf.filename=='file-hashes.json','archive:unlisted_member',inf.filename)
            if extraction[inf.filename]['extracted']:
                check((R/inf.filename).is_file() and (R/inf.filename).stat().st_size==n and hashfile(R/inf.filename)==entry['sha256'],'archive:extracted:'+inf.filename)
            else:check(inf.filename in SERVER_MEMBERS,'archive:not_extracted',inf.filename)
            if inf.filename in ELF_MEMBERS:
                check(header[:4]==b'\x7fELF' and header[4:6]==b'\x02\x01' and struct.unpack('<H',header[18:20])[0]==62,'archive:ELF:'+inf.filename)
                elf_headers[inf.filename]={'format':'ELF64 little endian x86-64','verification':'original_ZIP_bytes_rehashed',**entry}
    check(set(members)==set(extraction),'archive:extraction_members')
manifest={arm:readj(f'builds/{arm}/manifest.json') for arm in ('parent','candidate')}
omitted=set(inventory)-set(members)
expected_omitted={f'builds/{arm}/deps/{n}' for arm,m in manifest.items() for n in m['frozen_dependencies']}
check(omitted==expected_omitted,'archive:only_intentionally_omitted_dependency_files',sorted(omitted^expected_omitted))
# Source identity reconstructed from immutable Git objects and a minimal unified patch parser.
parent=manifest['parent'];cand=manifest['candidate'];srcpaths=sorted(parent['source_sha256'])
tracked=git('ls-tree','-r','--name-only',BASE,'--','src','crates','Cargo.toml','Cargo.lock').decode().splitlines()
check(set(tracked)==set(srcpaths),'source:complete_tracked_map')
source=blobs(BASE,srcpaths)
check(set(srcpaths)==set(cand['source_sha256']),'source:same_paths')
for p,b in source.items():check(sha(b)==parent['source_sha256'][p],'source:parent:'+p)
def apply_patch(text,patch):
 pl=patch.splitlines(keepends=True);i=0;hunks=0;out=text
 while i<len(pl):
  match=re.match(r'@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@',pl[i])
  if not match:i+=1;continue
  i+=1;old=[];new=[];hunks+=1
  while i<len(pl) and not pl[i].startswith(('@@ ','diff --git ')):
   l=pl[i]
   if l.startswith((' ','-')):old.append(l[1:])
   if l.startswith((' ','+')):new.append(l[1:])
   i+=1
  check(len(old)==int(match.group(2) or 1) and len(new)==int(match.group(4) or 1),'patch:hunk_counts')
  old=''.join(old);new=''.join(new)
  check(out.count(old)==1,'patch:unique_exact_context')
  out=out.replace(old,new,1)
 return out,hunks
p='crates/nazo-state-server/src/cluster.rs'
patch=(R/'candidate-source.patch').read_text();inputpatch=(R/'inputs/cluster-health.patch').read_text()
check(re.findall(r'^diff --git a/(\S+) b/\S+$',patch,re.M)==[p],'patch:only_cluster_file')
patched,hunks=apply_patch(source[p].decode(),patch);patched_input,hunks_input=apply_patch(source[p].decode(),inputpatch)
check(patched==patched_input and hunks==hunks_input==1,'patch:one_identical_healthy_hunk')
check(sha(patched.encode())==cand['source_sha256'][p],'source:candidate_cluster')
for s,b in source.items():check(sha(patched.encode() if s==p else b)==cand['source_sha256'][s],'source:candidate:'+s)
changed=[p for p in srcpaths if parent['source_sha256'][p]!=cand['source_sha256'][p]]
check(changed==[p],'source:sole_change',changed)
for arm,m in manifest.items():
 check(m['head']==BASE and m['head_tree']==git('rev-parse',BASE+'^{tree}').decode().strip(),'source:head:'+arm)
 check(m['complete'] is True and m['sources_unchanged'] is True and m['exit_code']==0,'build:complete:'+arm)
 check(m['source_diff_sha256']==sha(b'' if arm=='parent' else patch.encode()),'source:diff:'+arm)
# Archived harness and helpers are checked against their exact Git source, without using them to recompute results.
inputs=readj('inputs.json');inputpaths={n:('.github/workflows/'+n if n.endswith('.yml') else 'tools/research/pr158_session_f/'+n) for n in inputs}
harness_blobs=blobs(HARNESS,list(inputpaths.values()))
for n,digest in inputs.items():check(sha(harness_blobs[inputpaths[n]])==digest==hashfile(R/'inputs'/n),'harness:input:'+n)
meta=readj('measurement/metadata.json');orchestration=readj('orchestration.json');preflight=readj('preflight-contracts.json');wire=readj('wire/receipt.json')
check(orchestration['base']==BASE and orchestration['complete'] is True,'orchestration:complete')
check(orchestration['harness_source'][0]==HARNESS and orchestration['harness_source'][1]==git('rev-parse', HARNESS+'^{tree}').decode().strip(),'harness:head')
for path,digest in meta['helper_sha256'].items():
 if '/inputs/' in path:data=(R/'inputs'/path.split('/inputs/')[1]).read_bytes()
 else:data=git('show',BASE+':'+path.split('/source/')[1])
 check(sha(data)==digest,'harness:helper:'+path)
check(hashfile(R/'inputs/build_full.py')==orchestration['builder_sha256'],'harness:builder')
check(sha(inputpatch.encode())==orchestration['patch_sha256'],'harness:patch')
# Build profile, features, byte identities, and dependency manifest evidence.
expected_features={'nazo_state':['fixed-clock','json','key-watch','persistence','probabilistic','search','timeseries','vector'],'nazo_state_server':['default','probabilistic','sentinel','timeseries','vector'],'nazo-state-server':['default','probabilistic','sentinel','timeseries','vector']}
expected_profile={'opt_level':'3','debuginfo':0,'debug_assertions':False,'overflow_checks':False,'test':False}
expected_env={'CARGO_INCREMENTAL':'0','CARGO_BUILD_JOBS':'2','CARGO_PROFILE_RELEASE_OPT_LEVEL':'3','CARGO_PROFILE_RELEASE_LTO':'off','CARGO_PROFILE_RELEASE_DEBUG':'0','CARGO_PROFILE_RELEASE_CODEGEN_UNITS':'128'}
for arm,m in manifest.items():
 raw=[json.loads(l) for l in (R/f'builds/{arm}/build.jsonl').read_text().splitlines()]
 artifacts=[x for x in raw if x.get('reason')=='compiler-artifact' and x['target']['name'] in expected_features]
 check(len(artifacts)==3 and artifacts==m['artifacts'],'build:actual_cargo_artifacts:'+arm)
 for a in artifacts:
  n=a['target']['name'];check(a['features']==expected_features[n] and a['profile']==expected_profile and a['target']['edition']=='2024','build:features_profile:'+arm+':'+n)
 check({k:m['environment'][k] for k in expected_env}==expected_env,'build:global_profile:'+arm)
 check(m['command'][1:]==['build','--offline','--locked','--release','--message-format=json-render-diagnostics','-p','nazo-state-server','--bin','nazo-state-server'],'build:command:'+arm,m['command'])
 check(m['server']['sha256']==members[f'builds/{arm}/server']['sha256'],'build:ELF_identity_binding:'+arm)
 deps=m['frozen_dependencies'];check(len(deps)==138,'build:dependency_count:'+arm)
 for role in ('core_rlib','service_rlib'):check(deps[pathlib.Path(m[role]['path']).name]==m[role]['sha256'],'build:library_in_closure:'+arm+':'+role)
 identity=preflight['identities']['baseline' if arm=='parent' else arm]
 check(identity['receipt']==m and identity['receipt_sha256']==hashfile(R/f'builds/{arm}/manifest.json'),'build:original_receipt:'+arm)
 check({pathlib.Path(k).name:v for k,v in identity['verified_dependency_files'].items()}==deps,'build:preflight_dependency_attestation:'+arm)
 for n,s in deps.items():check(inventory[f'builds/{arm}/deps/{n}']['sha256']==s,'build:inventory_dependency:'+arm+':'+n)
 copied='baseline' if arm=='parent' else arm
 check((R/f'measurement/receipts/{copied}.json').read_bytes()==(R/f'builds/{arm}/manifest.json').read_bytes(),'build:verbatim_receipt_copy:'+arm)
check(parent['repo']==cand['repo'] and parent['environment']==cand['environment'] and parent['rustc']==cand['rustc'],'build:same_checkout_target_compiler_environment')
check(set(parent['frozen_dependencies'])==set(cand['frozen_dependencies']),'build:same_dependency_names')
depchanges=[n for n,s in parent['frozen_dependencies'].items() if cand['frozen_dependencies'][n]!=s]
check(depchanges==[pathlib.Path(cand['service_rlib']['path']).name] and parent['core_rlib']['sha256']==cand['core_rlib']['sha256'],'build:only_service_dependency_changed',depchanges)
check(preflight['identities']['baseline']['contract']==preflight['identities']['candidate']['contract'],'build:equal_contracts')
check(preflight['passed'] is True and all({k:v for k,v in mi.items() if k!='retained_receipt_path'}==preflight['identities'][role] for role,mi in meta['identities'].items()),'build:preflight_matches_measurement')
check(wire['binary']['sha256']==members['wire/wire-driver']['sha256'] and wire['complete'] is True and wire['exit_code']==0 and wire['source_unchanged'] is True,'wire:binary_receipt')
check(wire['source']['sha256']==sha(git('show',BASE+':tools/redis_compat/pr158_performance/driver.rs')),'wire:original_source')
check('--extern' not in wire['command'] and wire['command'][1:15]==['--edition=2024','--cfg','wire_only','--check-cfg','cfg(wire_only)','--check-cfg','cfg(embedded_commands)','-C','opt-level=3','-C','lto=off','-C','debuginfo=0','-C'] and 'codegen-units=128' in wire['command'],'wire:std_profile')
check((R/'measurement/receipts/wire.json').read_bytes()==(R/'wire/receipt.json').read_bytes(),'wire:verbatim_receipt')
steps=orchestration['steps']
for i,s in enumerate(steps):
 check(s['complete'] is True and s['exit_code']==0 and s['elapsed_seconds']<s['timeout_seconds'],'orchestration:step_complete:'+s['label'])
 for stream in ('stdout','stderr'):check(hashfile(R/rel(s[stream]))==s[stream+'_sha256'],'orchestration:log:'+s['label']+':'+stream)
 if i:check(dt(steps[i-1]['ended_utc'])<=dt(s['started_utc']),'orchestration:serial:'+s['label'])
# Independent cell reconstruction, without importing original summarizer or gate.
rows=[json.loads(l) for l in (R/'measurement/runs.jsonl').read_text().splitlines()]
args=meta['arguments'];rng=random.Random(15820261211);schedule=[]
for stage,blocks,arms in (('aa',2,(('A1','baseline'),('A2','baseline'))),('ab',4,(('A','baseline'),('B','candidate')))):
 for block in range(blocks):
  cases=list(enumerate(itertools.product(('standalone','cluster'),('get','mixed50'),(1,4))));rng.shuffle(cases)
  for ordinal,(surface,work,clients) in cases:
   for pos,(arm,role) in enumerate(arms if (ordinal+block)%2==0 else reversed(arms)):
    schedule.append(dict(stage=stage,block=block,arm=arm,binary_role=role,surface=surface,workload=work,clients=clients,position=pos,name=f'{stage}-b{block:02d}-{surface}-{work}-c{clients}-p{pos}-{arm}'))
check(len(rows)==meta['completed_cells']==96 and meta['complete'] is True,'measurement:complete96')
check(meta['schedule']==schedule,'measurement:independent_schedule')
check(args['clients']==[1,4] and args['aa_blocks']==2 and args['ab_blocks']==4 and args['ms']==1000 and args['max_ms']==5000 and args['min_pooled_batches']==1000,'measurement:frozen_budget')
all_ports=[];all_pids=[];cell_audit=[];all_driver_stderr=[];server_logs=[];capacity_nodes=capacity_conns=capacity_pings=0;rebuilt=[];metrics=('commands_per_second','p99_us','cpu_ns_per_command','owner_cpu_ns_per_command','rss_kib','pss_kib')
def hist(p):
 out=collections.Counter()
 for l in p.read_text().splitlines():
  n,c=map(int,l.split());check(n>=0 and c>0,'hist:positive');out[n]+=c
 return out
def quantile(h,p):
 rank=math.ceil(sum(h.values())*p/100);count=0
 for n,c in sorted(h.items()):
  count+=c
  if count>=rank:return n/1000
 raise ValueError('empty hist')
def raw_request(trace,port,parts,response,label):
 encoded=[str(x).encode().hex() for x in parts]
 found=[x for x in trace if x.get('port')==port and x.get('request_hex')==encoded]
 check(any(x.get('response')==response for x in found),'wiretrace:'+label)
for index,(row,scheduled) in enumerate(zip(rows,schedule)):
 name=row['name'];d=R/'measurement'/name;n=row['clients'];cluster=row['surface']=='cluster'
 check({k:row[k] for k in scheduled}==scheduled,'cell:schedule:'+name)
 check(readj(f'measurement/{name}/result.json')==row,'cell:rowcopy:'+name)
 check(row['binary_sha256']==members['builds/'+('parent' if row['binary_role']=='baseline' else 'candidate')+'/server']['sha256'],'cell:binary:'+name)
 check(row['pipeline']==16 and row['mode']=='memory' and row['keys_per_client']==64 and row['value_bytes']==32 and row['cpu_sharing_allowed'] is True,'cell:configuration:'+name)
 if index:check(dt(rows[index-1]['ended_utc'])<dt(row['started_utc']),'cell:serial:'+name)
 events=json.loads((d/'driver-events.json').read_text());samples=json.loads((d/'process-samples.json').read_text());drivers=json.loads((d/'drivers.json').read_text());processes=json.loads((d/'processes.json').read_text());cap=json.loads((d/'connection-capacity.json').read_text());trace=json.loads((d/'topology-wire.json').read_text());topo=json.loads((d/'topology-before.json').read_text())
 check(len(events)==n*3 and len(drivers)==n and len(processes)==(3 if cluster else 1),'cell:participant_count:'+name)
 for j,e in enumerate(events):
  check(e['client']==j%n,'events:client_order:'+name)
  if j<n:check(e['value']=={'phase':'ready'},'events:ready:'+name)
  elif j<2*n:check(e['value']=={'phase':'measured'},'events:measured:'+name)
  if j:check(events[j-1]['monotonic_ns']<=e['monotonic_ns'],'events:monotonic:'+name)
 ready=max(e['monotonic_ns'] for e in events[:n]);measured=max(e['monotonic_ns'] for e in events[n:2*n]);finished=min(e['monotonic_ns'] for e in events[2*n:]);before=samples['before'];after=samples['after'];release=samples['release_begin_monotonic_ns'];end=samples['measured_barriers_observed_monotonic_ns']
 check(ready<=min(x['sample_begin_monotonic_ns'] for x in before) and max(x['sample_end_monotonic_ns'] for x in before)<=release<=samples['release_end_monotonic_ns']<=measured<=end<=min(x['sample_begin_monotonic_ns'] for x in after) and max(x['sample_end_monotonic_ns'] for x in after)<=finished,'events:sample_boundaries:'+name)
 check(all(x['sample_begin_monotonic_ns']<=x['sample_end_monotonic_ns'] for x in before+after),'events:samples_order:'+name)
 final=[e['value'] for e in events[2*n:]];check(row['per_client']==final,'cell:original_client_results:'+name)
 pooled=collections.Counter()
 for j,result in enumerate(final):
  h=hist(d/f'client-{j}.hist');pooled.update(h)
  check(sum(h.values())==result['batches'] and result['commands']==16*result['batches'],'hist:client_counts:'+name)
  check(result['final_state_verified'] is True and result['debug_assertions'] is False and result['minimum_batches_met'] is True,'driver:correctness:'+name)
  check(result['batches']>=math.ceil(1000/n) and result['seconds']>=1 and result['seconds']<5.1,'driver:sample_budget:'+name)
  close(result['p50_us'],quantile(h,50),'hist:client_p50:'+name);close(result['p99_us'],quantile(h,99),'hist:client_p99:'+name);close(result['commands_per_second'],result['commands']/result['seconds'],'driver:rps:'+name)
  dr=drivers[j];all_pids.append(dr['pid']);check(dr['client']==j and dr['cpus']==[([2,3])[j%2]],'driver:affinity:'+name)
  env=dr['environment'];check(env['OWNER']==f'{{f-bench}}:c{j}:' and env['KEYS']==env['RESIDENT_KEYS']=='64' and env['VALUE_BYTES']=='32' and env['PIPELINE']=='16' and env['MIN_BATCHES']==str(math.ceil(1000/n)) and env['MAX_MS']=='5000' and env['BATCH_LIMIT']=='1000000','driver:environment:'+name)
  check(dr['command'][1:]==['tcp',str(row['owner_port']),row['workload'],'1000'],'driver:argv:'+name)
  stderr=d/f'client-{j}.stderr.log'
  if stderr.stat().st_size:all_driver_stderr.append(str(stderr.relative_to(R)))
 check(hist(d/'pooled.hist')==pooled,'hist:pooled_matches_raw:'+name)
 commands=sum(r['commands'] for r in final);batches=sum(r['batches'] for r in final);wall=(end-release)/1e9;seconds=final[0]['seconds'] if n==1 else wall
 raw=dict(commands=commands,batches=batches,seconds=seconds,barrier_wall_seconds=wall,release_skew_ns=samples['release_end_monotonic_ns']-release,commands_per_second=commands/seconds,barrier_wall_commands_per_second=commands/wall,p50_us=quantile(pooled,50),p99_us=quantile(pooled,99))
 check(sum(pooled.values())==batches>=1000,'hist:total_count:'+name)
 nodes=[]
 for f,l,proc in zip(before,after,processes):
  check(f['pid']==l['pid']==proc['pid'] and f['node']==l['node']==proc['name'] and f['owner']==l['owner']==proc['owner'] and l['cpu_ns']>=f['cpu_ns'],'process:identity_cpu:'+name)
  delta=l['cpu_ns']-f['cpu_ns'];node=dict(node=l['node'],pid=l['pid'],owner=l['owner'],cpu_total_ns=delta,cpu_ns_per_command=delta/commands,rss_kib=l['rss_kib'],pss_kib=l['pss_kib'],lifetime_peak_rss_kib=l['peak_rss_kib'],cpu_sample_window_seconds=(l['sample_begin_monotonic_ns']-f['sample_begin_monotonic_ns'])/1e9);nodes.append(node)
  check(proc['connection_limit']==128 and proc['command'][2]=='128','process:cli_capacity:'+name)
  check(proc['cpus']==([0] if proc['owner'] else [1]),'process:affinity:'+name)
  check(proc['command'][0]==meta['identities'][row['binary_role']]['binary'],'process:binary:'+name)
  all_pids.append(proc['pid']);all_ports.append(proc['port'])
  if proc['bus']:all_ports.append(proc['bus'])
  log=R/rel(proc['log']);server_logs.append({'path':str(log.relative_to(R)),'bytes':log.stat().st_size,'sha256':hashfile(log)})
 check(row['per_node']==nodes and len(before)==len(after)==len(nodes)==len(processes),'process:all_nodes_accounted:'+name)
 owner=[x for x in nodes if x['owner']];check(len(owner)==1,'process:one_owner:'+name);owner=owner[0]
 raw.update(cpu_ns_per_command=sum(x['cpu_total_ns'] for x in nodes)/commands,owner_cpu_ns_per_command=owner['cpu_ns_per_command'],rss_kib=sum(x['rss_kib'] for x in nodes),pss_kib=sum(x['pss_kib'] for x in nodes),owner_rss_kib=owner['rss_kib'],owner_pss_kib=owner['pss_kib'])
 for k,v in raw.items():close(row[k],v,'recompute:'+name+':'+k)
 check(row['final_state_verified'] is True and row['reportable'] is True and row['min_batches_per_client']==math.ceil(1000/n) and row['min_pooled_batches']==1000,'cell:reportable:'+name)
 # Every node has five simultaneously held sockets, observable maxclients=128, two PING rounds and closure before driver-ready.
 check(cap['schema']=='pr158-session-f-connection-capacity-v1' and cap['complete'] is True and cap['all_opened_connections_closed'] is True and cap['expected_maxclients']==128 and cap['driver_connections']==4 and cap['control_connections']==1 and cap['simultaneous_connections_per_node']==5 and cap['ping_rounds']==2,'capacity:contract:'+name)
 check(len(cap['nodes'])==len(processes) and dt(row['started_utc'])<=dt(cap['started_utc'])<=dt(cap['ended_utc'])<min(dt(e['observed_utc']) for e in events),'capacity:before_drivers:'+name)
 for cn,proc in zip(cap['nodes'],processes):
  capacity_nodes+=1;capacity_conns+=len(cn['connections'])
  check(cn['node']==proc['name'] and cn['port']==proc['port'] and cn['connections']==[dict(index=i,opened=True,closed=True) for i in range(5)],'capacity:connections:'+name)
  expected=[dict(connection=0,command=['CONFIG','GET','maxclients'],reply=['*',[['$','6d6178636c69656e7473'],['$','313238']]])]+[dict(connection=i,command=['PING'],round=rn,reply=['+','PONG']) for rn in range(2) for i in range(5)]
  check(cn['requests']==expected,'capacity:exact_raw_replies:'+name);capacity_pings+=10
  raw_request(trace,cn['port'],['CONFIG','GET','maxclients'],expected[0]['reply'],'config:'+name)
 # Independent topology and exact owner/MOVED checks.
 check(row['owner_slot']==8705==binascii.crc_hqx(b'f-bench',0)&16383,'topology:slot:'+name)
 owners=[x for x in processes if x['owner']];check(len(owners)==1 and owners[0]['port']==row['owner_port'] and owners[0]['name']==topo['owner'],'topology:owner:'+name)
 for proc in processes:raw_request(trace,proc['port'],['SET','{f-bench}:topology-probe','value'],['+','OK'] if proc['owner'] else ['-',f"MOVED 8705 127.0.0.1:{row['owner_port']}"],'routing:'+name)
 raw_request(trace,row['owner_port'],['GET','{f-bench}:topology-probe'],['$','76616c7565'],'probeget:'+name);raw_request(trace,row['owner_port'],['DEL','{f-bench}:topology-probe'],[':','1'],'probecleanup:'+name)
 if cluster:
  expected=topo['expected'];check([x[:2] for x in expected]==[[0,5460],[5461,10922],[10923,16383]] and len({x[4] for x in expected})==3 and [x[3] for x in expected]==[x['port'] for x in processes],'topology:full_three_primary_ranges:'+name)
  fields={'cluster_state':'ok','cluster_slots_assigned':'16384','cluster_slots_ok':'16384','cluster_slots_pfail':'0','cluster_slots_fail':'0','cluster_known_nodes':'3','cluster_size':'3'}
  for which,snapshot in (('before',topo['snapshot']),('after',json.loads((d/'topology-after.json').read_text()))):
   check(len(snapshot)==3,'topology:snapshot_count:'+name)
   for sr in snapshot:
    check(all(sr['info'].get(k)==v for k,v in fields.items()) and sr['slots']==expected,'topology:snapshot:'+name+':'+which)
    node_lines=[line.split() for line in sr['nodes'].splitlines()];check(len(node_lines)==3 and all('master' in q[2].split(',') and q[3]=='-' and q[7]=='connected' for q in node_lines),'topology:primary_flags:'+name)
  for j in range(n):
   for ki in (0,63):raw_request(trace,row['owner_port'],['CLUSTER','KEYSLOT',f'{{f-bench}}:c{j}:k{ki:07d}'],[':','8705'],'keyslot:'+name)
 else:check(topo['expected'] is None and topo['snapshot'] is None and row['topology_verified'] is False,'topology:standalone:'+name)
 rebuilt.append({**{k:row[k] for k in scheduled},**raw})
 cell_audit.append({**scheduled,**raw,'per_client_batches':[v['batches'] for v in final],'per_client_seconds':[v['seconds'] for v in final],'histogram_bins':len(pooled),'p99_rank':math.ceil(batches*.99),'samples_above_p99_rank':batches-math.ceil(batches*.99),'driver_final_checks':[v['final_state_verified'] for v in final],'service_processes':len(nodes),'all_capacity_connections_closed':cap['all_opened_connections_closed'],'started_utc':row['started_utc'],'ended_utc':row['ended_utc']})
check(len(all_ports)==len(set(all_ports)),'cleanup:unique_reserved_ports')
check(len(all_pids)==len(set(all_pids)),'cleanup:unique_process_ids')
check(not all_driver_stderr,'driver:all_stderr_empty',all_driver_stderr)
check(not [x for x in members if x.endswith('/failure.json')],'measurement:no_failure_receipts')
# Paired AA and AB reconstruction and audit against stored summaries.
groups=collections.defaultdict(dict)
for r in rebuilt:groups[(r['stage'],r['surface'],r['workload'],r['clients'],r['block'])][r['arm']]=r
comparisons=[];aa=[];all_adverse=[];summary=readj('measurement/summary.json');gate=readj('measurement/aa-gate.json');bounds={'commands_per_second':(.95,1.05),'cpu_ns_per_command':(.95,1.05),'p99_us':(.85,1.15)}
for stage,blocks in (('aa',2),('ab',4)):
 for surface,work,n in itertools.product(('standalone','cluster'),('get','mixed50'),(1,4)):
  c={'stage':stage,'surface':surface,'workload':work,'clients':n,'pairs':blocks,'metrics':{}};gatecase={'surface':surface,'workload':work,'clients':n,'metrics':{}};left,right=('A1','A2') if stage=='aa' else ('A','B')
  stored=next(x for x in summary['comparisons'] if (x['stage'],x['surface'],x['workload'],x['clients'])==(stage,surface,work,n))
  for metric in metrics:
   paired=[]
   for block in range(blocks):
    arms=groups[(stage,surface,work,n,block)];check(set(arms)=={left,right},'pairs:complete')
    a,b=arms[left][metric],arms[right][metric];ratio=b/a;adverse=(ratio<1 if metric=='commands_per_second' else ratio>1)
    pair=dict(block=block,left=a,right=b,ratio=ratio,percent_change=(ratio-1)*100,adverse=adverse,left_cell=arms[left]['name'],right_cell=arms[right]['name'])
    paired.append(pair)
    if adverse:all_adverse.append(dict(stage=stage,surface=surface,workload=work,clients=n,metric=metric,**pair))
   changes=[x['percent_change'] for x in paired];ratios=[x['ratio'] for x in paired]
   result=dict(pairs=paired,median_left=statistics.median(x['left'] for x in paired),median_right=statistics.median(x['right'] for x in paired),median_paired_ratio=statistics.median(ratios),median_percent_change=statistics.median(changes),min_percent_change=min(changes),max_percent_change=max(changes),max_absolute_percent_change=max(map(abs,changes)),adverse_pair_count=sum(x['adverse'] for x in paired))
   c['metrics'][metric]=result
   original=stored['metrics'][metric]
   for k in ('median_percent_change','min_percent_change','max_percent_change','max_absolute_percent_change'):close(original[k],result[k],'summary:'+stage+':'+surface+':'+work+':'+str(n)+':'+metric+':'+k)
   check(original['pairs']==[{k:p[k] for k in ('block','left','right','ratio','percent_change')} for p in paired],'summary:raw_pairs')
   if stage=='aa' and metric in bounds:
    lo,hi=bounds[metric];gr=dict(median_paired_ratio=result['median_paired_ratio'],bounds=[lo,hi],passed=lo<=result['median_paired_ratio']<=hi,pair_ratios=ratios,pairs_outside_median_gate_bounds=[x['block'] for x in paired if not lo<=x['ratio']<=hi]);gatecase['metrics'][metric]=gr
    originalgate=next(x for x in gate['cases'] if (x['surface'],x['workload'],x['clients'])==(surface,work,n));check(originalgate['passed'] is True and not originalgate['errors'] and originalgate['gates'][metric]['inclusive_bounds']==[lo,hi],'aa:reported_bounds')
    close(originalgate['gates'][metric]['median_paired_ratio'],result['median_paired_ratio'],'aa:recomputed_median')
    check(originalgate['gates'][metric]['passed']==gr['passed'],'aa:recomputed_gate')
  comparisons.append(c)
  if stage=='aa':gatecase['passed']=all(x['passed'] for x in gatecase['metrics'].values());aa.append(gatecase)
check(all(x['passed'] for x in aa) and gate['passed'] is True and not gate['errors'],'aa:all_cases_passed')
check(max(dt(r['ended_utc']) for r in rows if r['stage']=='aa')<dt(meta['aa_gate']['checked_utc'])<min(dt(r['started_utc']) for r in rows if r['stage']=='ab'),'aa:gate_preceded_first_ab')
# Supporting coverage and limits, without claiming new O3 correctness tests.
prior=readj('inputs/prior-correctness.json');check(len([p for p in inputs if p.endswith('.log')])==8,'prior:four_per_arm_test_logs')
for p in inputs:
 if p.endswith('.log'):
  t=(R/'inputs'/p).read_text();check('test result: ok. 1 passed; 0 failed;' in t,'prior:passing_log:'+p)
result={'schema':'pr158-session-f-health-independent-review-v1','run_id':48771154880,'job_id':149935333497,'artifact_id':16517288262,'reviewer':'session F / cluster_audit','method':'Read-only independent reconstruction; no compiler/server/workload executed; no harness or gate modified; histogram and CPU formulas independently implemented, not imported from original summarizer.','pass':not failures,'check_counts':dict(checks),'failures':failures,'archive':{'path':str(Z),'bytes':archive_bytes,'sha256':zipsha,'members':len(members),'uncompressed_bytes':sum(v['bytes'] for v in members.values()),'all_member_hashes_recomputed':not cli.retained_only,'all_extracted_hashes_recomputed':True,'extracted_members':sum(v['extracted'] for v in extraction.values()),'original_inventory_files':len(inventory),'omitted_dependency_files':len(omitted),'dependency_byte_limit':'The upload intentionally excludes 276 dependency binaries (138 per arm). Their original inventory and build/preflight hashes agree and are internally verified; this offline review cannot rehash those omitted bytes. Server ELFs and shared wire ELF are present in the original ZIP and were independently streamed and rehashed.','elf_files':elf_headers},'source':{'base':BASE,'harness':HARNESS,'source_paths_per_arm':len(srcpaths),'all_source_hashes_reconstructed_from_git':True,'changed_paths':changed,'candidate_cluster_sha256':cand['source_sha256']['crates/nazo-state-server/src/cluster.rs'],'candidate_patch_sha256':sha(patch.encode()),'input_patch_sha256':sha(inputpatch.encode()),'hunks':hunks,'frozen_inputs':len(inputs),'helpers':meta['helper_sha256'],'prior_correctness':prior},'build':{'rustc':parent['rustc'],'environment':parent['environment'],'features':expected_features,'profile':expected_profile,'dependency_count_per_arm':138,'byte_identical_dependency_hashes':138-len(depchanges),'changed_dependencies':depchanges,'core_rlib_sha256':parent['core_rlib']['sha256'],'service_rlib_sha256':{a:m['service_rlib']['sha256'] for a,m in manifest.items()},'wire_source_sha256':wire['source']['sha256'],'elapsed_build_seconds':{a:m['elapsed_seconds'] for a,m in manifest.items()},'profile_evidence_limit':'Global Cargo profile environment plus actual Cargo artifact profiles and features; not a per-rustc invocation trace.'},'measurement':{'cell_count':len(rows),'cases':8,'aa_blocks':2,'ab_blocks':4,'stage_cells':dict(collections.Counter(r['stage'] for r in rows)),'metrics_recomputed':list(metrics),'commands_total':sum(r['commands'] for r in rebuilt),'batches_total':sum(r['batches'] for r in rebuilt),'clients_total':sum(r['clients'] for r in rows),'native_final_state_checks':sum(r['clients'] for r in rows),'all_histograms_and_pooled_quantiles_match':True,'all_process_measurements_match':True,'per_cell':cell_audit,'clock':meta['clock'],'started_utc':meta['started_utc'],'ended_utc':meta['ended_utc'],'aa_checked_utc':meta['aa_gate']['checked_utc'],'budget':{k:args[k] for k in ('ms','max_ms','min_pooled_batches','max_batches','keys','value_bytes')},'pipeline':16,'hash_tag':'{f-bench}','owner_slot':8705},'capacity':{'cell_receipts':len(rows),'nodes':capacity_nodes,'simultaneous_per_node':5,'expected_and_observed_maxclients':128,'opened_and_closed_connections':capacity_conns,'successful_ping_replies':capacity_pings,'all_closure_before_driver_ready':True,'closure_evidence':'Each node receipt records five opens/five closes and two complete PING rounds. Source uses one ExitStack to hold all node pools simultaneously and exits it before setting complete/yielding fixture; timestamps end before any driver-ready event.'},'cleanup':{'service_processes':capacity_nodes,'driver_processes':sum(r['clients'] for r in rows),'unique_recorded_pids':len(set(all_pids)),'reserved_ports':len(all_ports),'unique_reserved_ports':len(set(all_ports)),'driver_stderr_nonempty':all_driver_stderr,'server_logs':server_logs,'failure_receipts':[],'evidence':'Every driver is explicitly waited with required zero exit code. Successful run_cell exits the fixture ExitStack; all server callbacks terminate and wait, escalate to kill plus wait if needed. Only after that return is runs.jsonl appended. 96 successful cells and a zero-exit orchestrator establish completion of these cleanup calls.','limit':'No independent after-run OS process snapshot or dedicated per-server exit-code/termination-time receipt was retained; this is code-path/completion evidence, not a separately observed final process census.'},'aa_gate':{'all_passed':all(x['passed'] for x in aa),'ratio':'A2/A1','statistic':'median of two paired ratios for each case, inclusive frozen thresholds','cases':aa,'no_retry_trim_or_drift_correction':True},'comparisons':comparisons,'all_adverse_pairs':all_adverse,'environment':{'platform':meta['platform'],'original_affinity':meta['original_affinity'],'cpu_masks':meta['cpu_masks'],'cpu_placement':meta['cpu_placement'],'cpu_siblings':meta['cpu_siblings'],'scope':meta['scope']},'limitations':['Four A/B pairs per case are descriptive, with no statistical-confidence or production-P99 claim.','Closed-loop P16 batch latency is a pooled nearest-rank histogram upper bound, not command latency and not coordinated-omission corrected.','Two A/A pairs gate medians only; an individual pair can lie outside those median bounds. No measured pair is dropped.','The 1000 pooled-batch floor extends slow baseline Cluster cells beyond the requested one-second minimum. Arm durations and sample counts are retained exactly.','Memory is the sum of measured-end service RSS/PSS, not an allocation trace or steady-state/peak-memory guarantee.','Server owner and peer share one physical SMT group; all clients share the other. Affinity is not exclusive host-core reservation. cpu.max was not recorded.','Native Memory only; normal topology configuration persistence is exercised, but no WAL/Sync throughput, crash durability or failover under load is measured.','Prior four health tests per arm are inherited earlier correctness evidence, not a new correctness suite run against these exact O3 ELFs.']}
result['archive'].update(mode='retained-only' if cli.retained_only else 'full-original-ZIP', original_zip_bytes_and_sha_verified=not cli.retained_only, server_ELF_bytes_verified=not cli.retained_only, retained_archive=retained_archive, available_files_rehashed=sum(v['extracted'] for v in extraction.values()), mode_limit=('Original ZIP and two server ELF identities are recorded only. All 1956 retained files including wire ELF are actually rehashed; every source, measurement, gate, capacity and paired-result check still executes.' if cli.retained_only else 'Original ZIP and both server ELF bytes were independently stream-rehashed; omitted dependency binaries remain unavailable in either mode.'))
if cli.retained_only:
    result['archive']['dependency_byte_limit']='CI upload omits 276 dependency binaries (138 per arm); they remain receipt-only in both modes. In retained mode, the original ZIP and two server ELFs are also unavailable and have RECORDED identities only. Only 1956 retained file bytes, including wire ELF, are actually rehashed; source, metric and gate recomputation is independent of server ELF availability.'
OUT=cli.output;OUT.write_text(json.dumps(result,indent=2,ensure_ascii=False)+'\n')
print(json.dumps({'pass':result['pass'],'checks':sum(checks.values()),'failures':failures,'cells':len(rows),'source_paths':len(srcpaths),'archive_members':len(members),'dependencies':len(parent['frozen_dependencies']),'capacity_nodes':capacity_nodes,'capacity_connections':capacity_conns,'pids':len(all_pids),'ports':len(all_ports),'commands':result['measurement']['commands_total'],'batches':result['measurement']['batches_total'],'json':str(OUT)},ensure_ascii=False))

if failures:
    raise SystemExit(1)
