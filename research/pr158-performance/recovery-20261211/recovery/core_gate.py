"""Run actual core tests for the recovered source without release claims."""
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import time

ROOT = Path('/workspace/scratch/9b095fa4a08b')
REPO = ROOT / 'core-source'
OUT = ROOT / 'validation/core-tests'
HEAD = 'd99565f4b2d8b5b09371f5dc658427fe01b2c6f0'

def git(*args):
    return subprocess.check_output(['git', '-C', str(REPO), *args], text=True).strip()

def sha(path):
    with Path(path).open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()

def main():
    assert git('rev-parse', 'HEAD') == HEAD and not git('status', '--porcelain')
    assert not OUT.exists()
    OUT.mkdir(parents=True)
    env = os.environ.copy()
    env.update(CARGO_TARGET_DIR=str(ROOT/'dev-target'), CARGO_BUILD_JOBS='1', CARGO_INCREMENTAL='0',
               CARGO_PROFILE_DEV_DEBUG='0', CARGO_PROFILE_TEST_DEBUG='0',
               CARGO_PROFILE_DEV_OPT_LEVEL='0', CARGO_PROFILE_TEST_OPT_LEVEL='0',
               CARGO_PROFILE_DEV_CODEGEN_UNITS='512', CARGO_PROFILE_TEST_CODEGEN_UNITS='512')
    for key in ('RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS', 'RUSTC_WRAPPER', 'RUSTC_WORKSPACE_WRAPPER'):
        env.pop(key, None)
    manifest = {'head': HEAD, 'tree': git('rev-parse', 'HEAD^{tree}'), 'source_clean': True,
                'scope': 'Actual O0 core test gates; not release performance or release CI completion.',
                'source_identity_basis': 'complete Git tree, not the stale intermediate source-manifest file',
                'env': {k:v for k,v in env.items() if k.startswith('CARGO_PROFILE_')}, 'stages': []}
    def save():
        (OUT/'manifest.json').write_text(json.dumps(manifest, indent=2)+'\n')
    def run(label, command):
        started=time.monotonic()
        log=OUT/(label+'.log')
        with log.open('x') as f:
            result=subprocess.run(command,cwd=REPO,env=env,text=True,stdout=f,stderr=subprocess.STDOUT)
        stage={'label':label,'command':command,'exit_code':result.returncode,'seconds':time.monotonic()-started,'log':str(log)}
        manifest['stages'].append(stage);save()
        print(json.dumps(stage),flush=True)
        assert result.returncode==0, label
        return log
    run('clean', ['cargo','clean','--offline','--locked','--profile','dev','-p','nazo-state','-p','nazo-state-server','-p','nazo-linux-io'])
    for label, options in [('fixed-clock',['--features','fixed-clock']),('all-features',['--all-features'])]:
        log=run('build-'+label,['cargo','test','--offline','--locked','-p','nazo-state','--lib',*options,'--no-run','--message-format=json-render-diagnostics'])
        artifacts=[]
        for line in log.read_text().splitlines():
            try: item=json.loads(line)
            except ValueError: continue
            if item.get('reason')=='compiler-artifact' and item['target']['name']=='nazo_state' and item.get('executable'):
                artifacts.append(item)
        assert len(artifacts)==1
        artifact=artifacts[0]
        assert artifact['profile']['test'] is True and artifact['fresh'] is False
        source=Path(artifact['executable']); target=OUT/('tests-'+label)
        os.link(source,target)
        listed=run('list-'+label,[str(target),'--list'])
        result=run('test-'+label,[str(target),'--test-threads=1'])
        match=re.search(r'test result: ok\. (\d+) passed; (\d+) failed; (\d+) ignored; (\d+) measured; (\d+) filtered out;',result.read_text())
        assert match
        counts=dict(zip(['passed','failed','ignored','measured','filtered'],map(int,match.groups())))
        assert counts['passed']>0 and counts['failed']==0 and counts['filtered']==0
        manifest[label]={'artifact':artifact,'binary':str(target),'sha256':sha(target),'counts':counts,'listed_sha256':sha(listed),'result_sha256':sha(result)}
        save()
    assert git('rev-parse','HEAD')==HEAD and not git('status','--porcelain')
    manifest['complete']=True;save()
    print(json.dumps({'complete':True,'head':HEAD,'fixed':manifest['fixed-clock']['counts'],'all':manifest['all-features']['counts']}),flush=True)

if __name__=='__main__':
    main()
