"""Exact source-pair optimized replication oracle; no measurements or retries."""
from __future__ import annotations
import argparse, hashlib, json, os, re, shutil, subprocess, time, traceback
from pathlib import Path

PARENT = 'b266f875110e982443b9a03512973e52739253b2'
CANDIDATE = '03faf3de748948bbdf0a33b5de83edbedd969618'
PRIMARY = 'crates/nazo-state-server/src/replication/primary.rs'
TESTS = 'crates/nazo-state-server/src/replication/primary/backlog_tests.rs'
FEATURES = ['cluster', 'default', 'probabilistic', 'replication', 'sentinel', 'timeseries', 'vector']
MODULE = '#[cfg(test)]\n#[path = "primary/backlog_tests.rs"]\nmod backlog_tests;\n'
SHIM = '''    #[cfg(test)]
    fn backlog_after(&self, offset: i64) -> impl Iterator<Item = &(i64, Arc<[u8]>)> {
        self.backlog
            .iter()
            .filter(move |(start, bytes)| *start + bytes.len() as i64 > offset)
    }
'''

def sha(path):
    with Path(path).open('rb') as f: return hashlib.file_digest(f, 'sha256').hexdigest()
def save(path, value):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(value, indent=2, sort_keys=True) + '\n')
def git(repo, *args):
    return subprocess.check_output(['git', '-C', str(repo), *args])
def command(args, directory, env, stem, timeout=3000):
    save(stem.with_suffix('.command.json'), {'argv': list(map(str,args)), 'cwd': str(directory), 'started_ns': time.time_ns()})
    with stem.with_suffix('.stdout.log').open('wb') as out, stem.with_suffix('.stderr.log').open('wb') as err:
        result = subprocess.run(list(map(str,args)), cwd=directory, env=env, stdout=out, stderr=err, timeout=timeout)
    save(stem.with_suffix('.exit.json'), {'returncode': result.returncode, 'ended_ns': time.time_ns()})
    if result.returncode: raise RuntimeError(f'{stem.name}: exit {result.returncode}; original logs retained')

def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('--repo', required=True, type=Path)
    p.add_argument('--output', required=True, type=Path)
    p.add_argument('--work', required=True, type=Path)
    a=p.parse_args(); a.repo=a.repo.resolve(); a.output.mkdir(parents=True,exist_ok=False); a.work.mkdir(parents=True,exist_ok=True)
    assert os.environ.get('GITHUB_ACTIONS') == 'true', 'isolated workflow only'
    receipt={'passed':False,'parent':PARENT,'candidate':CANDIDATE,'scope':'O3/LTO-off default-full-feature replication lib tests; no performance/default-ThinLTO claim','arms':{}}
    env=os.environ.copy()
    for k in list(env):
        if k.startswith('CARGO_PROFILE_') or k in ('RUSTFLAGS','CARGO_ENCODED_RUSTFLAGS','RUSTC_WRAPPER','RUSTC_WORKSPACE_WRAPPER'): env.pop(k)
    env.update(CARGO_INCREMENTAL='0',CARGO_BUILD_JOBS='2',CARGO_PROFILE_RELEASE_LTO='off',CARGO_PROFILE_RELEASE_CODEGEN_UNITS='128',CARGO_PROFILE_RELEASE_DEBUG='0')
    receipt['environment']={k:v for k,v in env.items() if k.startswith('CARGO_')}
    receipt['rustc']=subprocess.check_output(['rustc','-Vv'],text=True)
    common=git(a.repo,'show',CANDIDATE+':'+TESTS)
    (a.output/'backlog_tests.rs').write_bytes(common)
    expected=re.findall(r'^fn (\w+)\(\)', common.decode(), re.M)
    expected=[n for n in expected if re.search(r'#\[test\]\nfn '+re.escape(n)+r'\(', common.decode())]
    assert len(expected)==7,expected
    receipt['common_oracles']=expected
    receipt['common_oracle_sha256']=hashlib.sha256(common).hexdigest()
    try:
      for role, revision in [('parent',PARENT),('candidate',CANDIDATE)]:
        root=a.work/role
        command(['git','worktree','add','--detach',root,revision],a.repo,env,a.output/(role+'-checkout'),300)
        assert git(root,'rev-parse','HEAD').decode().strip()==revision
        original=(root/PRIMARY).read_text(); source=original
        if role=='parent':
            assert 'mod backlog_tests;' not in original and 'fn backlog_after' not in original
            assert original.count('    fn refresh(')==1
            source=original.replace('const BACKLOG: usize = 1 << 20;\n','const BACKLOG: usize = 1 << 20;\n'+MODULE,1).replace('    fn refresh(',SHIM+'    fn refresh(',1)
            (root/PRIMARY).write_text(source)
            (root/TESTS).parent.mkdir(parents=True,exist_ok=True); (root/TESTS).write_bytes(common)
            # Ensure the original sender is byte-identical; only test visibility is overlaid.
            start=original.index('    fn send('); stop=original.index('\n#[cfg(test)]',start)
            assert original[start:stop]==source[source.index('    fn send('):source.index('\n#[cfg(test)]',source.index('    fn send('))]
            assert source.replace(MODULE,'',1).replace(SHIM,'',1)==original
        else: assert (root/TESTS).read_bytes()==common
        delta=git(root,'diff','--binary','HEAD');(a.output/(role+'-test-overlay.patch')).write_bytes(delta)
        inputs={}
        for raw in git(root,'ls-files','-z','Cargo.toml','Cargo.lock','src','crates','tests').split(b'\0'):
            if raw:
                name=raw.decode(); path=root/name
                if path.is_file(): inputs[name]={'sha256':sha(path),'bytes':path.stat().st_size}
        if role=='parent': inputs[TESTS]={'sha256':sha(root/TESTS),'bytes':len(common)}
        save(a.output/(role+'-source-inputs.json'),inputs)
        row={'commit':revision,'tree':git(root,'rev-parse','HEAD^{tree}').decode().strip(),'overlay_sha256':hashlib.sha256(delta).hexdigest(),'source_files':len(inputs),'sender_untouched':True,'test_shim_only':role=='parent'}
        receipt['arms'][role]=row;save(a.output/'receipt.json',receipt)
        env['CARGO_TARGET_DIR']=str(a.work/('target-'+role))
        args=['cargo','test','--release','--locked','-p','nazo-state-server','--lib','--no-run','--message-format=json','-vv']
        command(args,root,env,a.output/(role+'-build'))
        events=[json.loads(line) for line in (a.output/(role+'-build.stdout.log')).read_text().splitlines() if line.startswith('{')]
        artifacts=[e for e in events if e.get('reason')=='compiler-artifact' and e['target']['name']=='nazo_state_server' and e.get('executable') and e['profile']['test']]
        assert len(artifacts)==1, len(artifacts)
        artifact=artifacts[0]; assert artifact['features']==FEATURES,artifact['features']
        assert artifact['profile']['opt_level']=='3' and not artifact['profile']['debug_assertions'] and not artifact['profile']['overflow_checks']
        executable=Path(artifact['executable']);row['artifact']=artifact;row['elf']={'sha256':sha(executable),'bytes':executable.stat().st_size}
        command([executable,'replication::','--nocapture'],root,env,a.output/(role+'-tests'),300)
        log=(a.output/(role+'-tests.stdout.log')).read_text()
        actual=re.findall(r'^test (\S+) \.\.\. ok$',log,re.M)
        for name in expected:
            matching=[n for n in actual if n.endswith('::backlog_tests::'+name)]
            assert len(matching)==1,(name,matching)
        summary=re.findall(r'test result: ok\. (\d+) passed; (\d+) failed; (\d+) ignored;',log)
        assert len(summary)==1 and int(summary[0][0])==len(actual) and summary[0][1:]==('0','0'),summary
        row['actual_passed']=actual;row['test_count']=len(actual)
        after={name:{'sha256':sha(root/name),'bytes':(root/name).stat().st_size} for name in inputs}
        assert after==inputs, 'source changed while testing'
        assert sha(executable)==row['elf']['sha256']
        save(a.output/'receipt.json',receipt)
      for arm in receipt['arms'].values():
          assert len(arm['actual_passed'])==len(set(arm['actual_passed'])), 'duplicate passed test name'
      assert sorted(receipt['arms']['parent']['actual_passed'])==sorted(receipt['arms']['candidate']['actual_passed'])
      receipt['passed']=True
    except BaseException as error:
      receipt['error']=repr(error);receipt['traceback']=traceback.format_exc();raise
    finally:
      save(a.output/'receipt.json',receipt)
      save(a.output/'file-hashes.json',{str(x.relative_to(a.output)):{'bytes':x.stat().st_size,'sha256':sha(x)} for x in sorted(a.output.rglob('*')) if x.is_file() and x.name!='file-hashes.json'})
if __name__=='__main__':main()
