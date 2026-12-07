"""Rebuild two Nazo commits plus pinned peers and run reply-checked TCP Memory or per-command synchronous persistence comparisons."""
import argparse
import hashlib
import importlib.util
import io
import itertools
import json
import os
import platform
import shutil
import statistics
import subprocess
import tarfile
import zipfile
from pathlib import Path

p = argparse.ArgumentParser(description=__doc__)
p.add_argument('baseline')
p.add_argument('candidate')
p.add_argument('output', type=Path)
p.add_argument('--sync', action='store_true', help='run the #133 per-ACK SIGKILL/reopen comparison')
args = p.parse_args()
repo = Path(subprocess.check_output(['git', 'rev-parse', '--show-toplevel'], text=True).strip())
out = args.output.resolve()
work, evidence = out/'build', out/'evidence'
work.mkdir(exist_ok=True, parents=True)
evidence.mkdir(exist_ok=True, parents=True)
common = repo/'research/encoded-engine/continuation/evidence/adoption/tcp-memory'
old = json.loads((common/'identity.json').read_text())
upstream = json.loads((common/'upstream.json').read_text())
sources = {}
bins = {}
omitted = {}
def run(cmd, **kwargs):
    return subprocess.run(cmd, check=True, **kwargs)
def output(cmd):
    return subprocess.check_output(cmd, text=True).strip()
def digest(data):
    return hashlib.sha256(data).hexdigest()
def download(url, target):
    run(['curl','-fLsS','--retry','2','--connect-timeout','12','--max-time','150',url,'-o',str(target)])
def source_tree(arm, rev):
    tree = work/arm
    tree.mkdir()
    sha = output(['git','-C',str(repo),'rev-parse',rev+'^{commit}'])
    with (tree/'product.tar').open('wb') as file:
        run(['git','-C',str(repo),'archive',sha,'Cargo.lock','Cargo.toml','src','crates',
             'rust-toolchain.toml','README.md'], stdout=file)
    run(['tar','-xf',str(tree/'product.tar'),'-C',str(tree)])
    run(['cargo','build','--locked','--release','-p','nazo-state-server',
         '--target-dir',str(tree/'target')], cwd=tree)
    bins[arm] = tree/'target/release/nazo-state-server'
    sources[arm] = dict(commit=sha, product_trees=output(['git','-C',str(repo),'ls-tree',sha,'src','crates','Cargo.lock']),
                        build='cargo build --release --locked -p nazo-state-server')
def c_server(name, slug, commit, version, make_args):
    tree = work/name
    tree.mkdir()
    archive = tree/'source.tar.gz'
    download(f'https://codeload.github.com/{slug}/tar.gz/{commit}', archive)
    run(['tar','--strip-components=1','-xf',str(archive),'-C',str(tree)])
    jobs = str(min(os.cpu_count() or 1, 4))
    cmd = ['make','-j'+jobs,'BUILD_TLS=no',*make_args,name+'-server']
    run(cmd, cwd=tree)
    bins[name] = tree/('src/'+name+'-server')
    actual = output([str(bins[name]),'--version'])
    if 'v='+version not in actual:
        raise RuntimeError(actual)
    sources[name] = dict(repository=slug, commit=commit, version=actual, build=cmd,
                         source_tar_sha256=digest(archive.read_bytes()))
def locate_elf(data, expected, depth=0):
    if data.startswith(b'\x7fELF'):
        return data if digest(data)==expected else None
    if depth>=3:
        return None
    if zipfile.is_zipfile(io.BytesIO(data)):
        with zipfile.ZipFile(io.BytesIO(data)) as z:
            members = [z.read(i) for i in z.infolist() if 0<i.file_size<100_000_000]
    else:
        try:
            with tarfile.open(fileobj=io.BytesIO(data), mode='r:*') as t:
                members = [t.extractfile(i).read() for i in t if i.isfile() and 0<i.size<100_000_000]
        except tarfile.ReadError:
            return None
    for m in members:
        elf = locate_elf(m, expected, depth+1)
        if elf is not None:
            return elf
def optional_peer(name, slug):
    artifact = upstream[name]
    archive = work/(name+'.zip')
    routes = [
        ['gh','api',f'repos/{slug}/actions/artifacts/{artifact["id"]}/zip'],
        ['curl','-fLsS','--retry','2','--max-time','90',
         f'https://nightly.link/{slug}/actions/artifacts/{artifact["id"]}.zip'],
    ]
    attempts = []
    for route in routes:
        with archive.open('wb') as target:
            attempt = subprocess.run(route, stdout=target, stderr=subprocess.PIPE, text=True)
        if attempt.returncode:
            attempts.append(dict(source=route[-1], error=attempt.stderr.strip()[-500:]))
            continue
        raw = archive.read_bytes()
        if digest(raw) != artifact['digest'].split(':')[1]:
            attempts.append(dict(source=route[-1], error='archive SHA-256 mismatch'))
            continue
        elf = locate_elf(raw, old[name]['sha256'])
        if elf is None:
            attempts.append(dict(source=route[-1], error='registered ELF SHA-256 missing'))
            continue
        path = work/name
        path.write_bytes(elf)
        path.chmod(0o755)
        bins[name] = path
        sources[name] = dict(repository=slug, commit=artifact['workflow_run']['head_sha'],
                             version=old[name]['version'], archive_sha256=digest(raw),
                             artifact_id=artifact['id'], download=route[-1])
        return
    omitted[name] = attempts

if not args.sync:
    source_tree('baseline', args.baseline)
source_tree('candidate', args.candidate)
c_server('redis','redis/redis',old['redis']['source_commit'],'8.12.0',['OPT=-O2','MALLOC=libc'])
c_server('valkey','valkey-io/valkey','d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef','9.2.1',
         ['MALLOC=jemalloc','OPT=-O3 -flto=auto -ffat-lto-objects -fno-omit-frame-pointer'])
if args.sync:
    driver = common.parent/'tcp-sync/compare.py'
    device = out/'device'
    device.mkdir()
    cpus = sorted(os.sched_getaffinity(0))
    if len(cpus)<2:
        raise RuntimeError('Two allowed CPUs are required')
    run(['python3',str(driver),str(repo),str(device),str(evidence),str(bins['candidate']),
         str(bins['valkey']),str(bins['redis']),'--server-cpu',str(cpus[0]),
         '--client-cpu',str(cpus[-1]),'--rounds','6'])
    identity = json.loads((evidence/'identity.json').read_text())
    identity.update(sources=sources,compare_sha256=digest(driver.read_bytes()),
                    device=output(['df','-PT',str(device)]),rustc=output(['rustc','-Vv']),
                    cc=output(['cc','--version']).splitlines()[0])
    (evidence/'identity.json').write_text(json.dumps(identity,indent=2)+'\n')
    import csv
    with (evidence/'results.csv').open() as f:
        rows=list(csv.DictReader(f))
    assert len(rows)==36 and len({(r['round'],r['width'],r['engine']) for r in rows})==36
    assert all(int(r['set_acks'])==1536 and int(r['keys_verified_after_sigkill'])==128 for r in rows)
    raise SystemExit(0)
optional_peer('kevy','goliajp/kevy')
optional_peer('kivi','kividbio/kividb')
client = work/'client'
run(['g++','-std=c++20','-O2','-pthread',str(common/'client.cc'),'-o',str(client)])
cpus = sorted(os.sched_getaffinity(0))
if len(cpus)<2:
    raise RuntimeError('At least two allowed CPUs are required by the recorded split')
server_count = min(3, max(1, len(cpus)//2))
os.environ.update(SERVER_CPUS=','.join(map(str,cpus[:server_count])),
                  CLIENT_CPUS=','.join(map(str,cpus[server_count:server_count+2])),
                  PEER_THREADS=str(server_count),CLIENT_BIN=str(client))
for name in ('redis','valkey','kevy','kivi'):
    if name in bins: os.environ[name.upper()+'_BIN']=str(bins[name])
spec=importlib.util.spec_from_file_location('peer', common/'run.py')
panel=importlib.util.module_from_spec(spec)
spec.loader.exec_module(panel)
panel.path=evidence
for arm, binary in bins.items():
    sources[arm]['elf_sha256']=digest(binary.read_bytes())
identity=dict(engines=sources, omitted=omitted, host=list(platform.uname()), cpus=cpus,
              rustc=output(['rustc','-Vv']), compiler=output(['g++','--version']).splitlines()[0],
              client_sha256=digest(client.read_bytes()), client_source_sha256=digest((common/'client.cc').read_bytes()),
              harness_sha256=digest((common/'run.py').read_bytes()), server_cpus=panel.server_cpus,
              client_cpus=panel.client_cpus, thread_option=panel.threads, connections=panel.conns)
(evidence/'identity.json').write_text(json.dumps(identity,indent=2)+'\n')
profiles=[p for p in panel.profiles if p[0] in ('hot-incr','set32','mix32-p16')]
assert len(profiles)==3
arms=list(bins)
rows=[]
with (evidence/'raw.jsonl').open('x',buffering=1) as f:
    for rnd in range(3):
        for ix, profile in enumerate(profiles):
            shift=(rnd*2+ix)%len(arms)
            order=arms[shift:]+arms[:shift]
            for pos, arm in enumerate(order):
                engine=arm
                if arm in ('baseline','candidate'):
                    engine='nazo'
                    panel.bins[engine]=str(bins[arm])
                row=panel.run(engine,profile,rnd+1)
                assert row['validated'] and row['ops']==panel.conns*profile[-1]
                row.update(arm=arm,position=pos,source_commit=sources[arm]['commit'],
                           elf_sha256=sources[arm]['elf_sha256'],throughput=row['ops']*1e9/row['ns'])
                rows.append(row)
                print(json.dumps(row,sort_keys=True),file=f)
summary=[]
for profile in profiles:
    for arm in arms:
        group=[r for r in rows if r['profile']==profile[0] and r['arm']==arm]
        assert len(group)==3
        summary.append(dict(arm=arm,profile=profile[0],throughput_median=statistics.median(r['throughput'] for r in group),
                            p99_batch_us_median=statistics.median(r['batch_p99_ns']/1000 for r in group),
                            cpu_ns_per_op_median=statistics.median(1e9*r['processes_cpu_ticks']/r['ticks_per_s']/r['ops'] for r in group),
                            end_pss_kib_median=statistics.median(r['after_kib']['Pss'] for r in group)))
(evidence/'summary.json').write_text(json.dumps(summary,indent=2)+'\n')
