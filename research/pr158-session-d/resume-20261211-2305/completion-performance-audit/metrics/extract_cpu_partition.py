#!/usr/bin/env python3
"""Describe the frozen runner's observed guest CPU roles without attributing timing noise."""
import argparse, hashlib, json, zipfile
from pathlib import Path
parser=argparse.ArgumentParser(description=__doc__)
parser.add_argument('--archive',type=Path,required=True)
parser.add_argument('--output',type=Path,required=True)
a=parser.parse_args()
with zipfile.ZipFile(a.archive) as z:
 name='completion-count-performance-evidence/manifest.json'
 m=json.loads(z.read(name));raw=m['cpuinfo']
 cpus=[]
 for block in raw.strip().split('\n\n'):
  fields={k.strip():v.strip() for line in block.splitlines() if ':' in line for k,v in [line.split(':',1)]}
  if 'processor' not in fields:continue
  cpu=int(fields['processor'])
  if cpu in m['affinity']:
   cpus.append({'cpu':cpu,'physical_package_id':int(fields['physical id']),'core_id':int(fields['core id']),'reported_cpu_cores':int(fields['cpu cores']),'reported_siblings':int(fields['siblings'])})
 server={int(x) for x in m['server_cpus'].split(',')};driver={int(x) for x in m['driver_cpus'].split(',')}
 groups={}
 for c in cpus:
  key=(c['physical_package_id'],c['core_id']);groups.setdefault(key,[]).append(c['cpu'])
 shared=[{'physical_package_id':k[0],'core_id':k[1],'server_cpus':sorted(set(v)&server),'driver_cpus':sorted(set(v)&driver)} for k,v in groups.items() if set(v)&server and set(v)&driver]
 result={'source':{'run':48813408572,'artifact':16546492237,'member':name,'field':'cpuinfo','field_bytes':len(raw.encode()),'field_sha256':hashlib.sha256(raw.encode()).hexdigest()},'affinity':m['affinity'],'server_cpus':sorted(server),'driver_cpus':sorted(driver),'observed_cpus':cpus,'cross_role_guest_core_groups':shared,'interpretation':'Observed guest topology only. This records a cross-role sharing boundary, not a proved cause of the order effect or a claim about cloud-host physical exclusivity. Original data and gates are unchanged. The unstarted demand study prospectively partitions complete observed core groups and still requires its full AA quality gates.'}
 assert len(cpus)==len(m['affinity']) and len(shared)==1
 a.output.write_text(json.dumps(result,sort_keys=True,indent=2)+'\n')
 print(json.dumps({'observed_cpus':cpus,'shared_groups':shared}))
