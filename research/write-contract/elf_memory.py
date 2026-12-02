#!/usr/bin/env python3
"""Normalize only relocations/branch addresses, retaining instruction operands."""
import hashlib,json,re,subprocess
from pathlib import Path
bins={'main':Path('/root/nazo-main5498/target/release/examples/reliability_probe'),
 'candidate':Path('/root/nazo-write-contract/target/release/examples/reliability_probe'),
 'candidate_no_write_adapter':Path('/root/wc-sync-adapter/release/examples/reliability_probe')}
result={};bodies={}
for label,path in bins.items():
 result[label]={}
 symbols=subprocess.check_output(['nm','-S','-C',str(path)],text=True).splitlines()
 selected={}
 for line in symbols:
  cols=line.split(maxsplit=3)
  if len(cols)!=4:continue
  at,size,_,name=cols
  if '::mutate::<(), !,' in name and name.startswith('<nazo_state::store::Store'):selected['memory_mutate']=(int(at,16),int(size,16),name)
  if name.startswith('std::sys::backtrace::__rust_begin_short_backtrace::<reliability_probe::probe::run<nazo_state::store::Store'):selected['memory_worker']=(int(at,16),int(size,16),name)
 for key,(start,size,name) in selected.items():
  raw=subprocess.check_output(['objdump','-d','-C','--no-show-raw-insn',f'--start-address={start}',f'--stop-address={start+size}',str(path)],text=True)
  instructions=[]
  for line in raw.splitlines():
   m=re.match(r'\s*([a-f0-9]+):\s+(.*)',line)
   if not m:continue
   ins=m[2]
   ins=re.sub(r'# [0-9a-f]+', '# RELOCATION',ins)
   ins=re.sub(r'[-+]?0x[0-9a-f]+\(%rip\)', 'RELOCATION(%rip)',ins)
   def branch(m):
    addr=int(m[2],16)
    return m[1]+(f'LOCAL+{addr-start:x}' if start<=addr<start+size else 'EXTERNAL')
   ins=re.sub(r'^(\w+j?\s+)([0-9a-f]+)(?= <)',branch,ins)
   ins=re.sub(r'<[^>]*\+0x[0-9a-f]+>', '<LOCAL>',ins)
   instructions.append(ins)
  bodies[label,key]=instructions
  result[label][key]={'symbol':name,'bytes':size,'instructions':len(instructions),'normalized_sha256':hashlib.sha256('\n'.join(instructions).encode()).hexdigest()}
for label in bins:
 if label=='main':continue
 for key in result[label]:
  left=bodies['main',key];right=bodies[label,key]
  result[label][key]['first_differences']=[{'line':i,'main':x,'candidate':y} for i,(x,y) in enumerate(zip(left,right)) if x!=y][:5]
Path('/root/write-results/elf-memory.json').write_text(json.dumps(result,indent=2)+'\n')
print(json.dumps(result,indent=2))
