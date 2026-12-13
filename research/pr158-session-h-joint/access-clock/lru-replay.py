"""The scheduler stops a reader after it has sampled time, not after it has written."""
from pathlib import Path
import hashlib,subprocess as sp,os
import sys

source=Path(__file__).resolve().parent
here=Path(sys.argv[1]).resolve()
here.mkdir()
pr='1f146de293fc478e190aad1dd33cf4fe2500e68b'
fixed='3384bffb31fb86287ab7ea3c2c0f0439bb8379df'
def git(*args):
    return sp.check_output(['git','-C',source.parents[2],*args])
git('archive','--output',here/'pr.tar',pr,'--','src','crates','Cargo.toml','Cargo.lock','rust-toolchain.toml','tests','README.md','examples','tools')
out=here/'out'
out.mkdir(exist_ok=True)
run=dict(os.environ,RUSTUP_TOOLCHAIN='1.100.0',CARGO_PROFILE_TEST_DEBUG='0',CARGO_INCREMENTAL='0')
for label in ['pr','h','corrected']:
    folder=here/('test-'+label)
    folder.mkdir()
    with open(out/(label+'.log'),'wb') as log:
        sp.run(['tar','xf',here/'pr.tar','-C',folder],check=True)
        # This target only builds the root library. The other four overlay
        # files from the original reproduction were server-only.
        p=folder/'src/byte_memory/access.rs'
        if label!='pr':
            p.write_bytes(git('show',fixed+('^' if label=='h' else '')+':src/byte_memory/access.rs'))
        print(label,'original',sp.check_output(['git','hash-object','--no-filters',str(p)],text=True).strip(),flush=True)
        sig=b'fn seconds() -> u32 {\n'
        b=p.read_bytes()
        assert b.count(sig)==1
        p.write_bytes(b.replace(sig,sig+b'    #[cfg(test)]\n    if let Some(now)=clock_control::next(){return now;}\n')+b'\n#[cfg(test)]\nmod clock_control;\n')
        t=p.with_suffix('')/'clock_control.rs'
        t.parent.mkdir(exist_ok=True)
        t.write_bytes((source/'clock_control.rs').read_bytes().replace(b'\r',b'')+b'\n'+(source/'lru.rs').read_bytes().replace(b'\r',b''))
        for f in [p,t,folder/'Cargo.lock']: print(label,f.name,hashlib.sha256(f.read_bytes()).hexdigest(),flush=True)
        test='byte_memory::access::clock_control::'
        result=sp.run(['cargo','test','--locked','-j4','-p','nazo-state','--lib','--',
                     test+('lru_readers' if label!='corrected' else ''),'--nocapture','--test-threads=1'],
                     cwd=folder,env=run,stdout=log,stderr=sp.STDOUT)
    txt=(out/(label+'.log')).read_text()
    for line in txt.splitlines():
        if any(x in line for x in ('LRU birth=','result:','test result:','mode=Lru','overlap at','left:','right:')):print(label,line,flush=True)
    for f in (folder/'target').rglob('nazo_state-*'):
        if f.suffix=='' and f.is_file() and os.access(f,os.X_OK):
            print(label,f.name,hashlib.sha256(f.read_bytes()).hexdigest(),flush=True)
    assert txt.count('LRU birth=')==4
    assert txt.count('idle_before_resume=Some(0) idle_after='+('0' if label=='corrected' else '1'))==4
    assert result.returncode==(0 if label=='corrected' else 101) and ('6 passed; 0 failed' if label=='corrected' else '0 passed; 1 failed') in txt
