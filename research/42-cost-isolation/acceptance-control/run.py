#!/usr/bin/env python3
"""80 fixed public-API processes, serial, using the unmodified af3 harness."""
import argparse,datetime,fcntl,hashlib,json,os,pathlib,subprocess
HERE=pathlib.Path(__file__).resolve().parent
ap=argparse.ArgumentParser();ap.add_argument('--out',type=pathlib.Path,required=True)
ap.add_argument('--qualify-only',action='store_true')
a=ap.parse_args();a.out.mkdir(parents=True,exist_ok=False)
build=json.loads((HERE/'BUILD.json').read_text())
variants={x['label']:x for x in build['variants']}
servers={'redis':'/workspace/scratch/aa65c106dd42/redis-8.12.0/src/redis-server','valkey':'/workspace/scratch/f24e11454917/toolchain/valkey-9.2.1/src/valkey-server'}
def digest(path):return hashlib.sha256(pathlib.Path(path).read_bytes()).hexdigest()
for v in variants.values():assert digest(v['binary'])==v['binary_sha256']
sources={x:variants['tiny' if x=='tiny' else 'baseline'] for x in ['baseline','tiny','kevy','redis','valkey']}
planned=[]
def append(label,work,pass_,rnd,seconds,keys=65536,warmup=.25):
 engine='nazo' if label in ['baseline','tiny'] else label
 ident=f'{work}-{pass_}-r{rnd}-{label}'
 command=['taskset','-c','0,1,2,3',sources[label]['binary'],'--engine',engine,'--workload',work,'--mode','memory','--pass',pass_,'--threads','4','--shards','256','--keys',str(keys),'--payload','64','--seconds',str(seconds),'--warmup',str(warmup),'--seed',str(42+rnd*17),'--pipeline','1','--io-threads','1','--directory',str(a.out/'data')]
 if engine in servers:command+=['--server',servers[engine]]
 planned.append({'id':ident,'label':label,'round':rnd,'workload':work,'pass':pass_,'binary_sha256':sources[label]['binary_sha256'],'command':command})
if a.qualify_only:
 for label in sources:append(label,'tx2','verify',0,.02,1024,.01)
else:
 for rnd in range(5):
  pair=['baseline','tiny'] if rnd%2==0 else ['tiny','baseline']
  works=['read','changing_write','mixed50'];works=works[rnd%3:]+works[:rnd%3]
  for work in works:
   for label in pair:append(label,work,'throughput',rnd,2)
  labels=list(sources);labels=labels[rnd:]+labels[:rnd]
  if rnd%2:labels.reverse()
  for pass_,seconds in [('throughput',2),('latency',5)]:
   for label in labels:append(label,'tx2',pass_,rnd,seconds)
plan={'count':len(planned),'qualify_only':a.qualify_only,'cpu_allowlist':[0,1,2,3],'hardware_exclusive':False,'mode':'memory','transaction_contract':'two integer counters +1/-1, not 64B transaction payload; public API successful prevalidated contract','core_contract':'borrowed Vec64 reads; changing_write alternates values; mixed50 repeats version one','references':json.loads((HERE/'REFERENCES.json').read_text()),'build':build,'runs':planned,'tail_gate':'each reported population separately >=100000; never pool repeats','scope':'finite target/collateral gate; does not rerun historical matrices or certify full-engine universal superiority'}
(a.out/'PLAN.json').write_text(json.dumps(plan,indent=2)+'\n')
with open('/tmp/nazo-state-round5-timing.lock','a') as lock:
 fcntl.flock(lock,fcntl.LOCK_EX|fcntl.LOCK_NB)
 for row in planned:
  began=datetime.datetime.now(datetime.timezone.utc).isoformat()
  stdout=a.out/(row['id']+'.stdout');stderr=a.out/(row['id']+'.stderr')
  with stdout.open('w') as o,stderr.open('w') as e:
   p=subprocess.run(row['command'],stdout=o,stderr=e,timeout=120)
  receipt={**row,'started_utc':began,'finished_utc':datetime.datetime.now(datetime.timezone.utc).isoformat(),'returncode':p.returncode,'stdout_sha256':digest(stdout),'stderr_sha256':digest(stderr)}
  (a.out/(row['id']+'.receipt.json')).write_text(json.dumps(receipt,indent=2)+'\n')
  if p.returncode:raise SystemExit('failed; retained without retry: '+row['id'])
  result=json.loads(stdout.read_text())
  assert result['result']['oracle']['passed'],row['id']
  print(row['id'],flush=True)
