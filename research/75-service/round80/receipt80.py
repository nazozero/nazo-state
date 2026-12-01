#!/usr/bin/env python3
import argparse,hashlib,json,os,platform,subprocess
from pathlib import Path
p=argparse.ArgumentParser();p.add_argument('--site',required=True);p.add_argument('--baseline',type=Path,required=True);p.add_argument('--fixed',type=Path,required=True);p.add_argument('--output',type=Path,required=True);a=p.parse_args()
def shell(x):return subprocess.check_output(x,shell=True,text=True).strip()
d=dict(site=a.site,kernel=platform.uname()._asdict(),versions={'rust':shell('rustc +1.100.0 -Vv'),'gcc':shell('gcc -dumpfullversion')},
       cpu=shell('lscpu'),cgroup={str(p):p.read_text().strip() for p in [
        Path('/sys/fs/cgroup/cpu.max'),Path('/sys/fs/cgroup/cpu,cpuacct/cpu.cfs_quota_us'),
        Path('/sys/fs/cgroup/cpu,cpuacct/cpu.cfs_period_us'),Path('/sys/fs/cgroup/memory/memory.limit_in_bytes')] if p.exists()},
       cpus=sorted(os.sched_getaffinity(0)),
       filesystem=shell('findmnt -T /tmp'),binary_sha256={k:hashlib.sha256(v.read_bytes()).hexdigest() for k,v in [('baseline',a.baseline),('fixed',a.fixed)]},
       baseline_commit='49d1cd59afd024985e770cdaa101c49a762d3615',fixed_commit='b422cbb9fb8f03910e5bf204d002aef8721d0fac',
       measurement='Single server CPU and single client CPU. Per-site flock excludes our other timing/jobs. Two environments run independently at the same time; shared underlying storage/host interference is unobservable. No physical-device or cache attribution.')
a.output.write_text(json.dumps(d,indent=2)+'\n')

