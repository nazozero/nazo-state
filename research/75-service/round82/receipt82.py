#!/usr/bin/env python3
import argparse,hashlib,json,os,platform,subprocess
from pathlib import Path
p=argparse.ArgumentParser();p.add_argument('--site',required=True);p.add_argument('--source',type=Path,required=True)
p.add_argument('--binary',type=Path,required=True);p.add_argument('--core',type=int,required=True);p.add_argument('--output',type=Path,required=True)
a=p.parse_args()
def cmd(*args):return subprocess.check_output(args,text=True).strip()
files=[a.source/'Cargo.toml',a.source/'Cargo.lock',*sorted((a.source/'src').rglob('*.rs')),a.source/'research/75-service/Cargo.toml',a.source/'research/75-service/Cargo.lock',*sorted((a.source/'research/75-service/src').rglob('*.rs')),a.source/'research/75-service/round82/handoff82.rs']
sha=lambda b:hashlib.sha256(b).hexdigest()
row=dict(site=a.site,base='7c6d99a15e87e1d2996be9b211728c44298c284e',rust=cmd('rustc','+1.100.0','-Vv'),kernel=platform.uname()._asdict(),
 core=a.core,affinity=cmd('taskset','-cp',str(os.getpid())),quota=Path('/sys/fs/cgroup/cpu,cpuacct/cpu.cfs_quota_us').read_text().strip(),
 period=Path('/sys/fs/cgroup/cpu,cpuacct/cpu.cfs_period_us').read_text().strip(),filesystem=cmd('findmnt','-n','-o','FSTYPE','-T','/tmp'),
 elf_sha256=sha(a.binary.read_bytes()),compiler_inputs={str(f.relative_to(a.source)):sha(f.read_bytes().replace(b'\r\n',b'\n')) for f in files},
 build='Rust1.100.0 Edition2024 release thin-LTO codegen-units1 --features cost-study,io-isolation; same ELF for inline/lane/quiet; no command_start/observe command instrumentation',
 limits='Inherited guest single-CPU affinity; no PMU/exclusive physical core claim, no power-loss experiment. No environment qualification rerun.')
a.output.write_text(json.dumps(row,indent=2)+'\n')

