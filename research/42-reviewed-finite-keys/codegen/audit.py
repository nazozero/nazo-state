#!/usr/bin/env python3
"""Inspect the two measured x86-64 closed-loop ELFs, without executing either."""
import argparse
import hashlib
import json
import re
import struct
import subprocess
from pathlib import Path

def digest(data):
    return hashlib.sha256(data).hexdigest()

def output(*args):
    return subprocess.check_output(args,text=True)

def sections(path):
    rows = output('objdump','-h',path).splitlines()
    result = {}
    for i, row in enumerate(rows):
        fields = row.split()
        if len(fields)==7 and fields[0].isdigit() and 'ALLOC' in rows[i+1]:
            result[fields[1]] = (int(fields[2],16),int(fields[3],16),int(fields[5],16),'CONTENTS' in rows[i+1])
    return result

def symbols(path, text, base):
    selected = {}
    for line in output('nm','-nS','-C','--defined-only',path).splitlines():
        fields=line.split(' ',3)
        if len(fields)!=4:
            continue
        addr,size,kind,name=fields
        if name=='std::sys::backtrace::__rust_begin_short_backtrace::<acceptance_closed::phase<acceptance_closed::engines::Nazo>::{closure#0}::{closure#0}, ()>':
            key='worker'
        elif name=='acceptance_closed::phase::<acceptance_closed::engines::Nazo>':
            key='phase'
        elif name.startswith('<nazo_state::store::Store<[u8; 16], alloc::vec::Vec<u8>>>::mutate::<(), !,') and '::insert::{closure#0}' in name:
            key='changing_write_mutate'
        else:
            continue
        pos,size=int(addr,16),int(size,16)
        assert kind=='t' and key not in selected
        selected[key]=dict(symbol=name,vma=hex(pos),bytes=size,sha256=digest(text[pos-base:pos-base+size]))
    assert len(selected)==3
    return selected

def inspect(path):
    path=Path(path)
    binary=path.read_bytes()
    assert binary[:6]==b'\x7fELF\x02\x01'
    # PT_LOAD with PF_X: compare actual executable segment bytes including padding.
    phoff=struct.unpack_from('<Q',binary,32)[0]
    entsize,n=struct.unpack_from('<HH',binary,54)
    executable=[]
    for i in range(n):
        typ,flags,off,vaddr,_,filesz,memsz,_=struct.unpack_from('<IIQQQQQQ',binary,phoff+i*entsize)
        if typ==1 and flags&1:
            executable.append(dict(vma=hex(vaddr),file_offset=hex(off),file_bytes=filesz,memory_bytes=memsz,
                                   sha256=digest(binary[off:off+filesz])))
    assert executable
    meta=sections(path)
    alloc={name:binary[off:off+size] for name,(size,_,off,content) in meta.items() if content}
    return binary,meta,alloc,dict(elf_sha256=digest(binary),executable_load_segments=executable,
             text=dict(vma=hex(meta['.text'][1]),bytes=len(alloc['.text']),sha256=digest(alloc['.text'])),
             symbols=symbols(path,alloc['.text'],meta['.text'][1]))

def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('af3_closed',type=Path)
    p.add_argument('reviewed_closed',type=Path)
    args=p.parse_args()
    _,am,a,ar=inspect(args.af3_closed)
    _,bm,b,br=inspect(args.reviewed_closed)
    assert am==bm and a.keys()==b.keys()
    assert ar['symbols']==br['symbols'] and ar['executable_load_segments']==br['executable_load_segments']
    diffs={name:[i for i,(x,y) in enumerate(zip(av,b[name])) if x!=y] for name,av in a.items() if av!=b[name]}
    assert set(diffs)=={'.note.gnu.build-id','.data.rel.ro'}
    rel={int(m[1],16):int(m[2],16) for m in re.finditer(r'^([0-9a-f]+)\s+[0-9a-f]+\s+R_X86_64_RELATIVE\s+([0-9a-f]+)$',output('readelf','-Wr',args.af3_closed),re.M)}
    rows=[]
    sec='.data.rel.ro'
    for i in diffs[sec]:
        # Check the encoded source location: relocated &str, its length, line and column.
        addr=am[sec][1]+i
        target=rel[addr-16]-am['.rodata'][1]
        n=struct.unpack_from('<Q',a[sec],i-8)[0]
        file=a['.rodata'][target:target+n].decode()
        al,ac=struct.unpack_from('<II',a[sec],i)
        bl,bc=struct.unpack_from('<II',b[sec],i)
        assert file.endswith('/src/store.rs') and ac==bc and bl==al+3
        rows.append(dict(location_word_vma=hex(addr),file=file,source_line_A=al,source_line_B=bl,column=ac))
    report=dict(format='x86-64 little-endian PIE, linked VMAs; binutils objdump/nm/readelf',
                inputs={'A':ar['elf_sha256'],'B':br['elf_sha256']},
                identical_executable_load_segments=ar['executable_load_segments'],
                identical_text=ar['text'],identical_symbols=ar['symbols'],
                alloc_section_count=len(am),identical_alloc_section_layout=True,
                differing_alloc_file_backed_sections={k:len(v) for k,v in diffs.items()},
                source_location_changes=rows,
                bounds='Exact linked bytes and VMAs only. Runtime load address, randomized Store salt, page placement, memory system, host scheduling and timing perturbation were not controlled by this comparison.')
    print(json.dumps(report,indent=2))

if __name__=='__main__':
    main()
