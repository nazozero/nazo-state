"""The independent inline audit, preserved with only an optional output argument.

Strict identity checks require the original recorded worktrees, build receipts
and ELF files. These objects are not made portable by the evidence archive.
Use review_results.py for portable archived-receipt arithmetic reconstruction.
"""
from pathlib import Path
from datetime import datetime, timezone
import argparse
import hashlib, json, math, random, statistics, subprocess

R=Path('/workspace/scratch/3dd28f6bb068/nazo-state/research/persistence-sync-concurrency')
T=R/'evidence/qualified-tail-steady-v2'
parser=argparse.ArgumentParser(description=__doc__)
parser.add_argument('--out',type=Path,default=R/'evidence/tail-independent-audit-v1.json')
OUTPUT=parser.parse_args().out
assert not OUTPUT.exists(), 'refuse to overwrite audit'
DIGESTS={}
def blob(p):
 p=Path(p); b=p.read_bytes(); DIGESTS[str(p)]=hashlib.sha256(b).hexdigest(); return b
def read(p): return json.loads(blob(p))
def digest(p): return hashlib.sha256(blob(p)).hexdigest()
def check(ok, label):
 if not ok: raise AssertionError(label)
def close(a,b): return math.isclose(a,b,rel_tol=1e-12,abs_tol=1e-9)
def stats(v): return {'min':min(v),'median':statistics.median(v),'max':max(v)}
manifest=read(T/'tail-plan.json'); execution=read(T/'execution.json')
check(execution['complete'] and execution['returncode']==0,'execution incomplete')
check(execution['plan_sha256']==digest(T/'tail-plan.json'),'execution plan hash')
check(execution['stdout_sha256']==digest(T/'execution.stdout.log'),'execution stdout hash')
check(execution['stderr_sha256']==digest(T/'execution.stderr.log') and not blob(T/'execution.stderr.log'),'execution stderr')
check(manifest['minimum_samples']==100000 and manifest['no_pooling_across_processes'] and manifest['stop_mode']=='keep-callers','tail manifest scope')
check(manifest['generator_sha256']==digest(R/'bench/tail_plan.py') and manifest['runner_sha256']==digest(R/'bench/run.py'),'controller identities')
check(len(manifest['groups'])==6,'group count')
fixed='af3f425c13d345e168eddb91dec60ee53baee237'
root=R.parents[1]
master_builds={}; identity_report={}
firstargs=manifest['groups'][0]['argv']
for variant,flag in [('baseline','--baseline-build'),('candidate','--candidate-build')]:
 d=Path(firstargs[firstargs.index(flag)+1]); raw=blob(d/'build.json'); b=json.loads(raw)
 registered=manifest['build_identities'][variant]
 check(hashlib.sha256(raw).hexdigest()==registered['build_receipt_sha256'],variant+' build receipt hash')
 check(b['binary_sha256']==registered['binary_sha256']==digest(Path(b['binary'])),variant+' actual ELF hash')
 check(b['source_files']==registered['source_files'] and b['source_unchanged_during_build'],variant+' source registration')
 for name,expected in b['source_files'].items(): check(digest(Path(b['source'])/name)==expected,variant+' source '+name)
 check(b['build_script_sha256']==digest(R/'bench/build.py'),variant+' builder source')
 for name in ['src/store.rs','src/lib.rs','Cargo.toml','Cargo.lock','rust-toolchain.toml']:
  frozen=subprocess.check_output(['git','-C',str(root),'show',fixed+':'+name])
  check(hashlib.sha256(frozen).hexdigest()==b['source_files'][name],variant+' fixed unchanged input '+name)
 if variant=='baseline':
  for name in ['src/commit.rs','src/journal.rs','src/durable.rs']:
   frozen=subprocess.check_output(['git','-C',str(root),'show',fixed+':'+name])
   check(hashlib.sha256(frozen).hexdigest()==b['source_files'][name],'baseline production '+name)
 else:
  s1=read(R/'evidence/build-epoch-two-v1/s1-copied-source.json')
  for name in ['src/commit.rs','src/journal.rs','src/durable.rs']:
   check(b['source_files'][name]==s1[name]['sha256'],'candidate not frozen S1 '+name)
 master_builds[variant]=b
 identity_report[variant]={'binary':b['binary'],'binary_sha256':b['binary_sha256'],'build_receipt_sha256':registered['build_receipt_sha256'],'source':b['source'],'source_files':b['source_files']}
for k in ['rustc','build_environment']: check(master_builds['baseline'][k]==master_builds['candidate'][k],'compiler/build environment equality')
for name in ['Cargo.toml','Cargo.lock','main.rs']:
 key='research/persistence-sync-concurrency/bench/'+name
 check(master_builds['baseline']['source_files'][key]==master_builds['candidate']['source_files'][key],'same harness '+name)

cases=[]; metrics_checked=0; populations=0; inactive=0; memory_samples=0; worker_total=0; case_qualification={}; paired=[]
role_names=['read','write','transaction']
seen=set()
for group in manifest['groups']:
 D=Path(group['output']); env=read(D/'environment.json'); args=env['arguments']; plan=read(D/'plan.json'); builds=read(D/'builds.json'); pairs=read(D/'pairs.json')
 check(args['repetitions']==1 and args['passes']=='latency' and args['stop_mode']=='keep-callers','group pass/rep/stop')
 check(args['works']==group['work'] and int(args['threads'])==group['threads'] and args['operations']==group['operations_per_thread'],'group workload/quota')
 check(args['payloads']=='64,4096' and args['variants']==group['variants'],'group payload/order')
 check(env['runner_sha256']==manifest['runner_sha256']==digest(D/'run-source.py'),'archived runner')
 for v in ['baseline','candidate']: check(builds[v]==master_builds[v],'group build receipt '+v)
 check(builds['kevy']==builds['baseline'],'unused Kevy identity alias')
 blocks=[dict(rep=0,work=args['works'],threads=int(args['threads']),payload=p,**{'pass':'latency'},seed=args['seed']) for p in [64,4096]]
 random.Random(args['seed']).shuffle(blocks)
 expected_plan=[dict(**block,block=i,within_block=j,variant=v) for i,block in enumerate(blocks) for j,v in enumerate(args['variants'].split(','))]
 check(plan==expected_plan and len(plan)==4,'adjacent registered blocks')
 lines=[json.loads(x) for x in blob(D/'rows.jsonl').splitlines()]
 check(len(lines)==4,'group rows')
 actual=[]
 for row,spec in zip(lines,plan):
  label=str(D.name)+'/'+row['id']; check(label not in seen,'duplicate id'); seen.add(label)
  rec=read(D/(row['id']+'.json')); raw=json.loads(rec['stdout']); c=raw['config']; n=raw['operations']; v=spec['variant']
  check(rec['spec']==spec and rec['returncode']==0 and not rec.get('incomplete',False) and rec['stderr']=='','process exit/spec/stderr '+label)
  check({k:row[k] for k in raw}==raw and all(row[k]==x for k,x in spec.items()),'row vs raw '+label)
  check(rec['binary_sha256']==master_builds[v]['binary_sha256'] and rec['argv'][0]==master_builds[v]['binary'],'per-process ELF '+label)
  check(c['engine']=='nazo' and c['stop_mode']=='keep-callers' and c['pass']=='latency' and c['fault_kind']=='none','config mode '+label)
  for k in ['work','threads','payload','seed']: check(c[k]==spec[k],'config/spec '+k+' '+label)
  for ck,ak in [('operations_per_thread','operations'),('keys','keys'),('shards','shards')]: check(c[ck]==args[ak],'config/arguments '+ck+' '+label)
  check(c['cpus']==[int(x) for x in args['cpus'].split(',')],'CPU affinity config '+label)
  av=rec['argv']; parsed=dict(zip(av[1::2],av[2::2]))
  for flag,field in [('--work','work'),('--threads','threads'),('--payload','payload'),('--seed','seed'),('--pass','pass'),('--stop-mode','stop_mode'),('--keys','keys'),('--shards','shards'),('--directory','directory'),('--operations','operations_per_thread')]:
   check(parsed[flag]==str(c[field]),'argv/config '+flag+' '+label)
  workers=raw['workers']; check([w['worker_id'] for w in workers]==list(range(c['threads'])),'worker IDs '+label)
  expected=[0,0,0]; period={'changing_write':[1],'mixed50':[0,1],'mixed_tx':[1,2,0,0]}[c['work']]
  for w in workers:
   count=w['actual_operations']; full,rem=divmod(count,len(period)); roles=[full*period.count(i)+sum(period[(j+w['worker_id'])%len(period)]==i for j in range(rem)) for i in range(3)]
   check(count==sum(w['roles']) and count>=c['operations_per_thread'] and w['roles']==roles,'actual worker role pattern '+label)
   expected=[a+b for a,b in zip(expected,roles)]
   check(w['error'] is None and 0<=w['start_ns']<=w['threshold_ns']<=raw['stop']['common_stop_ns']<=w['stop_observed_ns']<=w['end_ns']<=raw['cpu_window_wall_ns'],'worker/stop timestamps '+label)
   if w['threshold_ordinal']==c['threads']: check(count==c['operations_per_thread'],'last threshold worker extra operation '+label)
  worker_total+=len(workers); stop=raw['stop']; ends=[w['end_ns'] for w in workers]
  check(sorted(w['threshold_ordinal'] for w in workers)==list(range(1,c['threads']+1)),'unique thresholds '+label)
  check(stop['mode']=='keep-callers' and not stop['aborted'] and stop['thresholds_reached']==c['threads'] and stop['minimum_operations_per_worker']==c['operations_per_thread'],'stop protocol '+label)
  check(stop['first_threshold_ns']==min(w['threshold_ns'] for w in workers) and stop['last_threshold_ns']==max(w['threshold_ns'] for w in workers),'threshold endpoints '+label)
  check(n==sum(expected)==sum(w['actual_operations'] for w in workers),'actual denominator '+label)
  check(raw['worker_service_wall_ns']==raw['last_worker_end_ns']==max(ends) and raw['first_worker_end_ns']==min(ends),'service ends '+label)
  check(raw['drain_tail_ns']==max(ends)-min(ends) and close(raw['drain_tail_fraction'],(max(ends)-min(ends))/max(ends)),'first-end drain '+label)
  check(stop['common_stop_drain_ns']==max(ends)-stop['common_stop_ns'] and close(stop['common_stop_drain_fraction'],stop['common_stop_drain_ns']/max(ends)),'common-stop drain '+label)
  check(raw['worker_cpu_ns']==sum(w['thread_cpu_ns'] for w in workers) and raw['process_cpu_ns']>=raw['worker_cpu_ns'],'CPU numerators '+label)
  for field,value in [('cpu_ns_op',raw['process_cpu_ns']/n),('worker_cpu_ns_op',raw['worker_cpu_ns']/n),('ops_s',n*1e9/max(ends)),('mean_cpu_cores',raw['process_cpu_ns']/raw['cpu_window_wall_ns'])]: check(close(raw[field],value),'CPU/rate arithmetic '+field+' '+label)
  check(raw['service_end_to_cpu_end_ns']==raw['cpu_window_wall_ns']-max(ends),'CPU/service boundary '+label)
  oracle=raw['oracle']; check(raw['data_valid'] and oracle['clean_reopen'] and oracle['exact_version_counters'] and not oracle['sigkill'],'oracle flags '+label)
  check(oracle['live_full_payload_keys']==oracle['recovered_full_payload_keys']==c['keys'],'full-key oracle '+label)
  check(raw['logical_mutations']==oracle['logical_mutation_count']==expected[1]+2*expected[2],'mutation ledger '+label)
  check(not Path(c['directory']).exists(),'successful directory cleanup '+label)
  population_counts={}
  for i,role in enumerate(role_names):
   entry=raw['roles'][role]; check(entry['operations']==expected[i],'aggregate roles '+label)
   for boundary in ['request','api']:
    h=entry[boundary]; bins=h['buckets']; size=h['samples']; check(size==expected[i]==sum(b[1] for b in bins),'HDR population '+label)
    check(h['p999_min_samples']==100000 and h['hdr_significant_digits']==3,'HDR config '+label)
    check(all(x>0 and cnt>0 for x,cnt in bins) and all(a[0]<b[0] for a,b in zip(bins,bins[1:])),'HDR bins '+label)
    for quantile,q in [('p95_ns',.95),('p99_ns',.99),('p999_ns',.999)]:
     value=None
     if size:
      target=math.ceil(q*size); running=0
      for val,cnt in bins:
       running+=cnt
       if running>=target: value=val; break
     check(h[quantile]==value,'HDR reconstructed '+quantile+' '+label+' '+role+' '+boundary)
    check(h['max_ns']==(bins[-1][0] if bins else None),'HDR max '+label)
    if size: check(size>=100000,'active population not independently qualified '+label); populations+=1
    else: inactive+=1
   population_counts[role]=entry['request']['samples']
  case_qualification[label]=population_counts
  samples=raw['memory_samples']; bounds=raw['memory_samples_bounds_ns']; check(len(samples)==len(bounds)==raw['memory_sample_count']>=2,'memory population '+label)
  for s,b in zip(samples,bounds): check([s['start_ns'],s['end_ns']]==b and 0<=b[0]<=b[1]<=raw['cpu_window_wall_ns'],'memory bounds '+label)
  check(all(a[1]<=b[0] for a,b in zip(bounds,bounds[1:])) and bounds[-1][0]>=max(ends),'memory sample order/final join '+label)
  check(raw['memory_first_sample_ns']==bounds[0][0] and raw['memory_last_sample_ns']==bounds[-1][1] and raw['memory_max_interval_ns']==max(b[0]-a[0] for a,b in zip(bounds,bounds[1:])),'memory intervals '+label)
  for key in ['rss_kib','pss_kib']:
   values=[s[key] for s in samples]; check(all(x is not None for x in values),'missing memory observation '+label)
   check(raw['sampled_peak'][key]==max(values) and raw['memory_after'][key]==values[-1],'RSS/PSS raw maximum '+label)
  memory_samples+=len(samples)
  actual.append({'spec':spec,'raw':raw})
  cases.append({'id':label,'variant':v,'work':c['work'],'threads':c['threads'],'payload':c['payload'],'actual_operations':n,'minimum_operations':c['threads']*c['operations_per_thread'],'extra_operations':n-c['threads']*c['operations_per_thread'],'role_samples':population_counts,'process_cpu_ns':raw['process_cpu_ns'],'cpu_ns_op':raw['cpu_ns_op'],'sampled_peak':raw['sampled_peak'],'memory_samples':len(samples),'memory_max_interval_ns':raw['memory_max_interval_ns'],'common_stop_drain_ns':stop['common_stop_drain_ns'],'common_stop_drain_fraction':stop['common_stop_drain_fraction'],'request_quantiles':{role:{k:raw['roles'][role]['request'][k] for k in ['samples','p95_ns','p99_ns','p999_ns']} for role in role_names}})
 check(len(pairs)==2,'two payload pairs '+D.name)
 for p in pairs:
  check(p['ratio']=='candidate/baseline' and p['pass']=='latency' and p['work']==group['work'] and p['threads']==group['threads'],'paired cell identity')
  selected={x['spec']['variant']:x['raw'] for x in actual if x['spec']['payload']==p['payload']}
  check(set(selected)=={'baseline','candidate'},'paired sources')
  expected_names={'ops_s','cpu_ns_op','worker_cpu_ns_op','sampled_peak.rss_kib','sampled_peak.pss_kib'}|{f'{role}.{boundary}.{q}' for role in role_names for boundary in ['request','api'] for q in ['p95_ns','p99_ns','p999_ns']}
  check(set(p['metrics'])==expected_names,'all paired metrics')
  ratios={}
  for name,stored in p['metrics'].items():
   def get(raw):
    value=raw
    for part in (['roles']+name.split('.') if name.split('.')[0] in role_names else name.split('.')): value=value[part]
    return value
   left,right=get(selected['candidate']),get(selected['baseline']); values=[] if left is None or right is None else [left/right]
   check(stored['per_rep']==values,'paired per-process ratio '+name)
   for stat in ['median','min','max']: check(stored[stat]==(values[0] if values else None),'paired aggregation '+name)
   if 'valid_repetitions' in stored: check(stored['valid_repetitions']==len(values),'paired population '+name)
   ratios[name]=values[0] if values else None; metrics_checked+=1
  paired.append({'work':p['work'],'threads':p['threads'],'payload':p['payload'],'candidate_baseline_ratios':ratios})
check(len(cases)==24 and len(seen)==24 and populations==96 and inactive==48 and worker_total==60,'full independent population cardinalities')
check(len({(x['variant'],x['work'],x['threads'],x['payload']) for x in cases})==24,'unique experiment cells')
qualifications=read(T/'tail-qualification.json'); check(len(qualifications)==24,'qualification receipt count')
for q in qualifications:
 matches=[c for c in cases if c['id'].endswith('/'+q['id']) and (c['variant'],c['work'],c['threads'],c['payload'])==(q['variant'],q['work'],q['threads'],q['payload'])]
 check(len(matches)==1 and q['all_active_roles_qualified'] and q['repetitions']==1 and not q['confirmation_replicated'],'qualification identity')
 for role,boundaries in q['roles'].items():
  for boundary,h in boundaries.items(): check(h['qualified'] and h['samples']==matches[0]['role_samples'][role] and h['samples']>=100000,'qualification counts')
report={'reviewed_utc':datetime.now(timezone.utc).isoformat(),'scope':'Independent direct recomputation from all 24 raw process stdout receipts, their registered plans, retained HDR buckets and individual memory samples; existing independent-review.json not used. No compile, engine execution or recovery rerun.','passed':True,'invariants_failed':[],'fixed_baseline':fixed,'execution_seconds':(execution['end_utc_ns']-execution['start_utc_ns'])/1e9,'processes':len(cases),'workers':worker_total,'active_role_boundary_populations':populations,'inactive_null_populations':inactive,'active_population_min':min(n for c in cases for n in c['role_samples'].values() if n),'active_population_max':max(n for c in cases for n in c['role_samples'].values() if n),'all_actual_operations':sum(c['actual_operations'] for c in cases),'all_minimum_operations':sum(c['minimum_operations'] for c in cases),'all_extra_operations':sum(c['extra_operations'] for c in cases),'memory_samples_reconstructed':memory_samples,'paired_cells':len(paired),'paired_metrics_recomputed':metrics_checked,'common_stop_drain_fraction':stats([c['common_stop_drain_fraction'] for c in cases]),'four_caller_common_stop_drain_fraction':stats([c['common_stop_drain_fraction'] for c in cases if c['threads']==4]),'memory_max_interval_ns':stats([c['memory_max_interval_ns'] for c in cases]),'identities':identity_report,'cases':cases,'paired_results':paired,'source_and_evidence_sha256':DIGESTS,'limits':['One process per source/cell qualifies its own role samples but does not establish repetition stability.','Raw HDR three-significant-digit bucket quantiles were reconstructed; sample sizes are not pooled across processes or roles.','Common-stop tails include final in-flight requests and caller sample weights differ; total work may differ between sources.','RSS/PSS maxima reconstruct retained samples only and cannot exclude inter-sample peaks.','Clean reopen and exact full-payload oracle success claims were checked against raw exit-zero receipts and source; no independent crash rerun.','Default RandomState does not force shared physical shard collision topology.']}
with OUTPUT.open('x') as f: json.dump(report,f,ensure_ascii=False,indent=2);f.write('\n')
print(json.dumps({k:report[k] for k in ['passed','processes','workers','active_role_boundary_populations','inactive_null_populations','active_population_min','active_population_max','all_actual_operations','all_extra_operations','memory_samples_reconstructed','paired_cells','paired_metrics_recomputed','common_stop_drain_fraction','four_caller_common_stop_drain_fraction','memory_max_interval_ns']},indent=2))
for p in paired:
 if p['threads']==4:
  print(p['work'],p['payload'],{r:p['candidate_baseline_ratios'][r+'.request.p999_ns'] for r in role_names if p['candidate_baseline_ratios'][r+'.request.p999_ns'] is not None})
