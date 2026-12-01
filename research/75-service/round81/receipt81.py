#!/usr/bin/env python3
import argparse,hashlib,json,os,platform,subprocess,sys
from pathlib import Path
import perf81 as p
q=argparse.ArgumentParser()
q.add_argument('--site',required=True);q.add_argument('--source',type=Path,required=True)
for k in ['baseline','candidate','study','output']:q.add_argument('--'+k,type=Path,required=True)
for k in ['core','client','writer']:q.add_argument('--'+k,type=int,required=True)
a=q.parse_args()
def shell(args):return subprocess.check_output(args,text=True).strip()
def sha(data):return hashlib.sha256(data).hexdigest()
inputs={}
for f in [a.source/'Cargo.toml',a.source/'Cargo.lock',*sorted((a.source/'src').rglob('*.rs')),
          a.source/'research/75-service/Cargo.toml',a.source/'research/75-service/Cargo.lock',
          *sorted((a.source/'research/75-service/src').rglob('*.rs'))]:
    b=f.read_bytes();inputs[str(f.relative_to(a.source))]=dict(raw_sha256=sha(b),git_lf_sha256=sha(b.replace(b'\r\n',b'\n')))
threads={}
for sync in (False,True):
    with p.r.server('nazo',a.candidate,a.core,sync=sync) as (addr,proc):
        threads['Sync' if sync else 'Memory']={tid.name:sorted(os.sched_getaffinity(int(tid.name))) for tid in Path(f'/proc/{proc.pid}/task').iterdir()}
assert len(threads['Memory'])==1 and len(threads['Sync'])==2
assert all(aff==[a.core] for rows in threads.values() for aff in rows.values())
paths=['/sys/fs/cgroup/cpu.max','/sys/fs/cgroup/cpu,cpuacct/cpu.cfs_quota_us','/sys/fs/cgroup/cpu,cpuacct/cpu.cfs_period_us','/sys/fs/cgroup/memory/memory.limit_in_bytes']
row=dict(site=a.site,baseline_commit='fc14d56a134fd7b1e6bc7bfaaa3b002c96fea746',research_parent='d7277dd69e06aa0a63a5c1ddb7aa4e4d6e60fd6a',
    rust=shell(['rustc','+1.100.0','-Vv']),gcc=shell(['gcc','-dumpfullversion']),python=sys.version,kernel=platform.uname()._asdict(),
    cpu=shell(['lscpu']),cgroup={f:Path(f).read_text().strip() for f in paths if Path(f).exists()},
    filesystem=shell(['findmnt','-T','/tmp']),server_core=a.core,client_core=a.client,writer_core=a.writer,actual_threads=threads,
    build='cargo +1.100.0 build --locked --offline --release --manifest-path research/75-service/Cargo.toml; candidate --features io-isolation; study --features study,io-isolation; thin LTO, codegen-units=1',
    build_environment={k:os.environ.get(k) for k in ['RUSTFLAGS','CARGO_ENCODED_RUSTFLAGS','CARGO_BUILD_TARGET']},
    binaries={k:dict(path=str(getattr(a,k)),sha256=sha(getattr(a,k).read_bytes())) for k in ['baseline','candidate','study']},
    compiler_inputs=inputs,limits='Single guest CPU per server; no physical-core exclusivity, PMU or power-loss claim. Per-site flock excludes our timed/diagnostic work; shared underlying host/storage interference is unobservable. Windows working-tree CRLF and Git LF hashes both recorded.')
a.output.write_text(json.dumps(row,indent=2)+'\n')
print('source and environment receipt fixed')
