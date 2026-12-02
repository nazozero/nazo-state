#!/usr/bin/env python3
"""Resolve static GOT slots to symbol addresses; retain focused disassembly only."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess

p=argparse.ArgumentParser();p.add_argument('directory',type=Path);a=p.parse_args()
def command(args):return subprocess.check_output(args,text=True)
receipts={}
for variant in ['baseline','candidate']:
    binary=a.directory/variant
    syms={}
    for line in command(['nm','-S','-C',str(binary)]).splitlines():
        m=re.match(r'^([0-9a-f]+) ([0-9a-f]+) \w (.*)$',line)
        if m:syms[int(m[1],16)]={'size':int(m[2],16),'name':m[3]}
    slots={}
    for line in command(['readelf','-Wr',str(binary)]).splitlines():
        m=re.match(r'^([0-9a-f]+)\s+\S+\s+R_X86_64_RELATIVE\s+([0-9a-f]+)',line)
        if m:slots[int(m[1],16)]=int(m[2],16)
    sections={};current=None
    for line in command(['objdump','-Cd',str(binary)]).splitlines():
        m=re.match(r'^([0-9a-f]+) <(.*)>:$',line)
        if m:current=int(m[1],16);sections[current]=[line]
        elif current is not None:sections[current].append(line)
    calls=[]
    for address,lines in sections.items():
        for i,line in enumerate(lines):
            m=re.search(r'# ([0-9a-f]+) <',line)
            target=slots.get(int(m[1],16)) if m else None
            name=syms.get(target,{}).get('name','')
            if '<write@GLIBC_' in line and 'nazo_state' in syms.get(address,{}).get('name',''):
                name='libc::write'
            if name == 'libc::write' or ('<std::fs::File as' in name and ('write_vectored' in name or 'write_all' in name)):
                calls.append({'caller':syms.get(address,{}),'address':hex(address),
                              'callee':name,'instruction':line,
                              'context':lines[max(0,i-4):i+5]})
    selected={address:s for address,s in syms.items() if
              ('journal::Journal>::checkpoint' in s['name'] or 'journal::write_frame' in s['name'])}
    for i,address in enumerate(selected):
        (a.directory/f'{variant}-io-{i}.asm').write_text('\n'.join(sections[address])+'\n')
    receipts[variant]={'elf':hashlib.sha256(binary.read_bytes()).hexdigest(),
                       'size':command(['size',str(binary)]),'selected':selected,'file_write_refs':calls}
(a.directory/'elf.json').write_text(json.dumps(receipts,indent=2)+'\n')
for v,r in receipts.items():
    print(v,'frame/checkpoint sizes',[(s['name'],s['size']) for s in r['selected'].values()])
    for c in r['file_write_refs']:
        print(c['caller'].get('name','unknown')[:200], '->',c['callee'])
