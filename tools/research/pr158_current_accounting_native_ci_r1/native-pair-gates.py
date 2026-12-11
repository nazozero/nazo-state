"""Run complete Native library gates for two immutable source roles."""
import argparse,hashlib,json,os,shutil,subprocess,time
from pathlib import Path
p=argparse.ArgumentParser();p.add_argument('--parent',type=Path,required=True);p.add_argument('--candidate',type=Path,required=True);p.add_argument('--output',type=Path,required=True);p.add_argument('--target',type=Path,required=True);a=p.parse_args()
a.output.mkdir(parents=True,exist_ok=False);a.target.mkdir(parents=True,exist_ok=True)
def sha(path):return hashlib.sha256(Path(path).read_bytes()).hexdigest()
def git(repo,*args):return subprocess.check_output(['git','-C',str(repo),*args],text=True).strip()
env=dict(os.environ,CARGO_TARGET_DIR=str(a.target.resolve()),CARGO_BUILD_JOBS='1',CARGO_INCREMENTAL='0',CARGO_PROFILE_DEV_DEBUG='0',CARGO_PROFILE_TEST_DEBUG='0',CARGO_PROFILE_DEV_CODEGEN_UNITS='256',CARGO_PROFILE_TEST_CODEGEN_UNITS='256')
for k in ('RUSTFLAGS','CARGO_ENCODED_RUSTFLAGS','RUSTC_WRAPPER','RUSTC_WORKSPACE_WRAPPER'):env.pop(k,None)
r={'schema':'pr158-native-common-pair-gates-v1','complete':False,'roles':{},'stages':[],'rustc':subprocess.check_output(['rustc','-Vv'],text=True,env=env),'environment':{k:v for k,v in env.items() if k.startswith('CARGO_PROFILE_') or k in ('CARGO_TARGET_DIR','CARGO_BUILD_JOBS','CARGO_INCREMENTAL')}}
def save():(a.output/'execution.json').write_text(json.dumps(r,indent=2)+'\n')
for label,repo in [('parent',a.parent),('candidate',a.candidate)]:
 assert not git(repo,'status','--porcelain')
 r['roles'][label]={'repo':str(repo.resolve()),'head':git(repo,'rev-parse','HEAD'),'tree':git(repo,'rev-parse','HEAD^{tree}')}
save()
try:
 for features in ('default-fixed','all'):
  for label,repo in [('parent',a.parent),('candidate',a.candidate)]:
   output=a.output/(label+'-'+features);output.mkdir()
   subprocess.run(['cargo','clean','--offline','--locked','-p','nazo-state'],cwd=repo,env=env,stdout=(output/'clean.log').open('w'),stderr=subprocess.STDOUT,check=True)
   cmd=['cargo','test','-p','nazo-state','--lib','--offline','--locked','--no-run','--message-format=json-render-diagnostics']
   cmd+=['--features','fixed-clock'] if features=='default-fixed' else ['--all-features']
   stage={'role':label,'features_label':features,'command':cmd,'state':'compiling'};r['stages'].append(stage);save()
   with (output/'cargo.jsonl').open('w') as log,(output/'cargo.log').open('w') as errors:
    result=subprocess.run(cmd,cwd=repo,env=env,stdout=log,stderr=errors)
   stage['build_exit_code']=result.returncode;save();result.check_returncode()
   artifacts=[json.loads(line) for line in (output/'cargo.jsonl').read_text().splitlines() if line.startswith('{')]
   products=[x for x in artifacts if x.get('reason')=='compiler-artifact' and x.get('executable') and x['target']['name']=='nazo_state']
   assert len(products)==1
   product=products[0];binary=output/'native-lib-tests';shutil.copy2(product['executable'],binary)
   stage.update(executable=str(binary.resolve()),binary_sha256=sha(binary),binary_bytes=binary.stat().st_size,actual_features=product['features'],profile=product['profile'],state='testing');save()
   with (output/'list.txt').open('w') as log:subprocess.run([str(binary.resolve()),'--list'],cwd=repo,env=env,stdout=log,stderr=subprocess.STDOUT,check=True)
   test_command=[str(binary.resolve()),'--test-threads=1','--show-output']
   stage['test_command']=test_command;save()
   started=time.monotonic()
   with (output/'tests.log').open('w') as log: result=subprocess.run(test_command,cwd=repo,env=env,stdout=log,stderr=subprocess.STDOUT)
   stage.update(test_exit_code=result.returncode,test_elapsed_seconds=time.monotonic()-started,test_log_sha256=sha(output/'tests.log'),state='finished');save();result.check_returncode()
   assert stage['binary_sha256']==sha(binary)
   assert not git(repo,'status','--porcelain') and git(repo,'rev-parse','HEAD')==r['roles'][label]['head']
   print(label,features,'passed',flush=True)
 for features in ('default-fixed','all'):
  assert (a.output/('parent-'+features)/'list.txt').read_bytes()==(a.output/('candidate-'+features)/'list.txt').read_bytes()
 r['complete']=True;save()
except BaseException as error:
 r['error']=type(error).__name__+': '+str(error);save();raise
print(a.output/'execution.json',flush=True)
