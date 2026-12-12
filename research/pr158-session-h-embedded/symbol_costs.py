"""Summarize the linked code, not cycles or executed instruction counts."""
import sys,subprocess as sp,re,json
from pathlib import Path
for name in sys.argv[1:]:
    f=Path('bin',name)
    for line in sp.check_output(['nm','-CS',f],text=True).splitlines():
        if not line.endswith(('>::native_put','>::native_take_string','>::put_observed','>::try_native_put')):
            continue
        addr,size,typ,sym=line.split(maxsplit=3)
        if 'byte_memory::ByteStore' not in sym:
            continue
        code=sp.check_output(['objdump','-d',f,'--start-address='+hex(int(addr,16)),
             '--stop-address='+hex(int(addr,16)+int(size,16))],text=True)
        stack=re.search(r'sub\s+\$0x([\da-f]+),%rsp',code)
        print(json.dumps(dict(elf=str(f),sym=sym.split('>::')[-1],addr=addr,size=int(size,16),
              prologue_sub=int(stack[1],16) if stack else None)))
