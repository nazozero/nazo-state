"""Collect identities without moving executable artifacts out of CNB."""
import hashlib, json, os, platform, re, subprocess as sp, sys
from pathlib import Path

def out(*args):
    return sp.check_output(args,text=True).strip()
def digest(p):
    h=hashlib.sha256()
    with open(p,'rb') as f:
        for b in iter(lambda:f.read(1024*1024),b''):h.update(b)
    return h.hexdigest()
def record(p,elf=True):
    p=Path(p)
    row={'path':str(p),'sha256':digest(p),'bytes':p.stat().st_size}
    if elf:
        s=re.search(r'Build ID: (\w+)',out('readelf','-n',str(p)))
        row.update(build_id=s.group(1) if s else None)
    print(json.dumps(row))
print(json.dumps(dict(linux=platform.release(),arch=platform.machine(),
      cpu=next(x.split(':',1)[-1].strip() for x in open('/proc/cpuinfo') if x.startswith('model name')),
      allowed=next(x.split(':')[-1].strip() for x in open('/proc/self/status') if 'Cpus_allowed_list' in x),
      quota=out('cat','/sys/fs/cgroup/cpu/cpu.cfs_quota_us'),
      period=out('cat','/sys/fs/cgroup/cpu/cpu.cfs_period_us'),
      memory_limit=out('cat','/sys/fs/cgroup/memory/memory.limit_in_bytes'),
      rust=out('rustc','-vV'),cargo=out('cargo','-V'),python=platform.python_version(),
      libc=out('getconf','GNU_LIBC_VERSION'))))
for a in sys.argv[1:]:
    def git(*args):return out('git','-C',a,*args)
    tree=git('write-tree')
    assert not git('diff','--name-only')
    print(json.dumps(dict(arm=a,tree=tree,src=git('rev-parse',tree+':src'),
                 crates=git('rev-parse',tree+':crates'),lock=digest(a+'/Cargo.lock'),
                 manifest_sha=digest(a+'/Cargo.toml'))))
    for mode in ('direct','builtin','union'):
        target=Path(a,'target-'+mode,'release')
        if not target.is_dir():continue
        for fp in sorted(target.glob('build/nazo-state*/*/fingerprint/*.json')):
            if fp.name not in ('lib-nazo_state.json','bin-nazo-state-server.json','lib-nazo_state_server.json'):continue
            f=json.loads(fp.read_text())
            print(json.dumps(dict(fp=str(fp),features=json.loads(f['features']),rustflags=f['rustflags'],profile=f['profile'])))
            if fp.name.startswith('lib-'):
                for p in (fp.parent.parent/'out').glob('libnazo_state*.rlib'):record(p,False)
        if mode=='builtin': record(target/'nazo-state-server')
        for pref in ('','native-','commands-'):
            p=Path('bin',pref+a+'-'+mode)
            if p.exists():record(p)
    for p in (Path('bin',a+'-path'),Path('bin','usage-'+a)):
        if p.is_file():record(p)
for p in ('tcp/client','libsample.so','libevents.so'):record(p)
for p in ('tcp/panel2.py','tcp/run.py','driver.rs','adriver.rs','../client.rs','../sample.rs','../events.rs'):
    record(p,False)
