#!/usr/bin/env python3
"""Serial finite new-control matrix; every attempt retained, no auto retries."""
import argparse,datetime,hashlib,json,os,pathlib,subprocess
ap=argparse.ArgumentParser()
ap.add_argument('--build',required=True,type=pathlib.Path)
ap.add_argument('--output',required=True,type=pathlib.Path)
ap.add_argument('--seconds',default=2.0,type=float)
ap.add_argument('--rounds',default=3,type=int)
a=ap.parse_args();a.output.mkdir(parents=True,exist_ok=False)
build=json.loads(a.build.read_text());labels=[v['label'] for v in build['variants']]
by_label={v['label']:v for v in build['variants']}
cells=[('write64','write',1,0,64,1),('write4096x4','write',4,0,4096,256),('mixed64','write',1,1,64,1),('mixed_ttl64','ttl',1,1,64,1),('mixed_tx2','tx2',1,1,64,1)]
plan=[]
for rnd in range(a.rounds):
 order=labels[rnd%len(labels):]+labels[:rnd%len(labels)]
 if rnd%2:order=list(reversed(order))
 for cell,work,writers,readers,payload,shards in cells:
  for pass_ in ['throughput','latency']:
   for label in order:
    ident=f'{cell}-{pass_}-r{rnd}-{label}'
    v=by_label[label]
    plan.append({'id':ident,'label':label,'round':rnd,'cell':cell,'elf_sha256':v['elf_sha256'],'command':[v['elf'],str(a.output/'data'/ident),label,work,str(writers),str(readers),str(payload),str(shards),str(a.seconds),pass_]})
(a.output/'PLAN.json').write_text(json.dumps(plan,indent=2)+'\n')
(a.output/'BUILD.json').write_bytes(a.build.read_bytes())
for row in plan:
 binary=pathlib.Path(row['command'][0]);assert hashlib.sha256(binary.read_bytes()).hexdigest()==row['elf_sha256']
 begin=datetime.datetime.now(datetime.timezone.utc).isoformat()
 try:
  p=subprocess.run(row['command'],capture_output=True,text=True,timeout=90)
  result={**row,'started_utc':begin,'finished_utc':datetime.datetime.now(datetime.timezone.utc).isoformat(),'returncode':p.returncode,'stderr':p.stderr,'stdout':p.stdout}
 except subprocess.TimeoutExpired as x:
  result={**row,'started_utc':begin,'returncode':'timeout','stderr':str(x),'stdout':''}
 (a.output/(row['id']+'.json')).write_text(json.dumps(result,indent=2)+'\n')
 if result['returncode']!=0: raise SystemExit('failure retained; stop matrix: '+row['id'])
 print(row['id'],flush=True)
