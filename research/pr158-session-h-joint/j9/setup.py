"""Prepare the measured sources without touching the checkout or its index.
Run from a full clone. Destination must not exist. No SSH or host credentials.
"""
from pathlib import Path
import hashlib, os, shutil, subprocess as sp, sys, tempfile

here = Path(__file__).resolve().parent
repo, root = map(lambda x: Path(x).resolve(), sys.argv[1:])
root.mkdir()
refs = dict(base='6b95449d493b72690265a5ec23ec0c7dcad1bf8e',
            head='1f146de293fc478e190aad1dd33cf4fe2500e68b',
            prior='e700095adfe8d991c15eafd5c463674d730afb1b',
            fixed='160a78cd3ae315b29d0d04588828d63d54a99965')
combo='450bfe8f47dca2d3306b60608bffe0bcd700efcd'
cpu='3481376b639b873f18705ef82657bb5cc13c8dfd'
joint=refs['fixed']+':research/pr158-session-h-joint/'
embedded='8a6f777ec8c89c9632d41f7483a1a2297e66872e:research/pr158-session-h-embedded/'
early='18ac31ce42226e04e32a0f32d15d85aecbcce5af:research/pr158-session-h/'
def git(*args, stdin=None, env=None):
    return sp.check_output(['git','-C',str(repo),'-c','core.autocrlf=false','-c','core.abbrev=7',
                            '-c','diff.noprefix=false',*args],input=stdin,env=env)
def digest(f):
    return hashlib.sha256(f.read_bytes()).hexdigest()
def dir_(name):
    return root/('sq6-'+name)
def stage(path,ref,files):
    for f in files.split():
        (path/Path(f).name).write_bytes(git('show',ref+f))
r=dir_('r1')
r.mkdir()
for name in ('a','q','p','l','x','y','m','z'):
    shutil.copytree(here/name,dir_(name),ignore=shutil.ignore_patterns('__pycache__'))
a,p,q,x=map(dir_,('a','p','q','x'))
with (r/'objects.txt').open('w',encoding='utf8',newline='\n') as f:
    for label,ref in refs.items():
        print(label,ref,git('rev-parse',ref+':src',ref+':crates',ref+':Cargo.lock').decode().split(),file=f)
        paths=set('Cargo.toml Cargo.lock rust-toolchain.toml src crates tests examples benches tools build.rs README.md .cargo scripts LICENSE LICENSE-MIT LICENSE-APACHE'.split())
        available=git('ls-tree','--name-only',ref).decode().splitlines()
        git('archive','--format=tar.gz','--output',str(r/(label+'.tar.gz')),ref,'--',
            *(s for s in available if s in paths))
    print('leaf: head + control.diff. No updated manifest, research tree only.',file=f)
srv='crates/nazo-state-server/src/'
edits=[('e86b85c3',[srv+'diagnostics.rs']),('bff10726',[srv+'diagnostics.rs']),
       ('a27a8ce1',[srv+'diagnostics.rs']),('e139d8c6',['src/byte_memory/access.rs']),
       ('734efbe8',[srv+'embedded.rs']),('82ad8287',[srv+'client.rs',srv+'client/clock_tests.rs'])]
with tempfile.TemporaryDirectory() as td:
    env=dict(os.environ,GIT_INDEX_FILE=str(Path(td)/'index'))
    git('read-tree',refs['head'],env=env)
    for ref,files in edits:
        git('apply','--cached','-',env=env,stdin=git('diff','--binary',ref+'^',ref,'--',*files))
    leaf=git('write-tree',env=env).decode().strip()
    assert leaf=='80e982ade1306c871733b288ec48c06f7c70d73e'
    (r/'control.diff').write_bytes(git('diff','--binary',refs['head'],leaf))
    assert digest(r/'control.diff')=='97dbc518748e99c5c8e69c8ba2827f83f274f006b216a699db7604808953676f'
    (a/'overlay.diff').write_bytes(git('diff','--binary',leaf,combo,'--','src','crates'))
    git('apply','--cached','-',env=env,stdin=(a/'overlay.diff').read_bytes())
    out=git('write-tree',env=env).decode().strip()
    for f in ('src','crates','Cargo.lock','Cargo.toml'):
        assert git('rev-parse',combo+':'+f)==git('rev-parse',out+':'+f)
stage(r,joint,'report.py contrast.py panel.py slowreport.py controls/sessions.rs controls/sessions_link.sh controls/session_panel.py controls/observe_wire.py controls/slowbench.py j1/tcp/run.py j1/tcp/panel2.py j1/tcp/client.rs')
stage(r,embedded,'memory_wire.py')
for name in ('bench.sh','affinity.py'):
    shutil.copyfile(here/name,r/name)
(r/'SHA256SUMS').write_bytes(''.join(digest(f)+'  '+f.name+'\n' for f in sorted(r.iterdir()) if f.is_file()).encode())
stage(p,joint,'controls/counter_wire.py extras.py j8/pock8.diff j1/profile1.py j8/s8.py screen.py j8/watch.py j8/watch8.rs')
stage(p,embedded,'driver.rs link.sh run.py')
stage(q,joint,'controls/ru_extra.rs controls/ru_tcp.py')
stage(q,early,'events.rs sample.rs')
(q/'thread.diff').write_bytes(git('diff',cpu+'^',cpu,'--',srv+'diagnostics/cpu.rs'))
(q/'oracle9.diff').write_bytes(git('diff','--binary','--full-index',refs['fixed'],cpu,'--',srv+'diagnostics/cpu.rs',srv+'diagnostics/cpu/contract_tests.rs'))
(p/'before.rs').write_bytes(git('show',refs['fixed']+':src/byte_memory/usage.rs'))
assert (p/'before.rs').read_bytes()==git('show',combo+':src/byte_memory/usage.rs')
anchor='f1820c609000e2338d21563efad39aacb31110ed'
(dir_('m')/'anchor.diff').write_bytes(git('diff','--binary',combo,anchor,'--','src','crates'))
assert digest(dir_('m')/'anchor.diff')=='d85ef34c0057a59095f8a9bd4de3998b0e9f3b0f9b063ff04c69e35f018fb755'
shutil.copyfile(here/'replay.sh',root/'replay.sh')
print('Prepared',root, 'leaf',leaf, 'A',combo)
