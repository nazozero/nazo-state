"""Inspect linked x86_64 call sites, not execution counts. No timing here."""
import hashlib,json,re,subprocess as sp,sys
from pathlib import Path
def digest(b):
    return hashlib.sha256(b).hexdigest()
def identify(name):
    if name.endswith('::step_with_session::<nazo_state::byte_memory::ByteStore>'):return 'step_byte'
    for k in ('start','finish','report'):
        if name=='<nazo_state_server::diagnostics::Probe>::'+k:return k
    if name in ('nazo_state_server::diagnostics::enter','nazo_state_server::diagnostics::begin'):return name.split('::')[-1]
    if name=='<nazo_state_server::diagnostics::Stats>::info':return 'info'
    if name.startswith('nazo_state_server::commands::metadata::find::<core::iter::adapters::copied::Copied') and 'closure' not in name:return 'verb'
def read(arm):
    binary='tcp/bin/'+arm
    text=sp.check_output(['nm','-SC',binary],text=True)
    for line in text.splitlines():
        m=re.fullmatch(r'([0-9a-f]+) ([0-9a-f]+) [tT] (.+)',line)
        if not m: continue
        start,size,name=m.groups()
        tag=identify(name)
        if not tag: continue
        start=int(start,16);size=int(size,16)
        code=sp.check_output(['objdump','-wdC','--start-address='+str(start),'--stop-address='+str(start+size),binary],text=True)
        data=bytearray()
        mnemonics=[]
        sites=[];leading=[]
        for line in code.splitlines():
            m=re.fullmatch(r'\s*([0-9a-f]+):\t([a-f0-9 ]+)\t(.*)',line)
            if not m:continue
            address,s,body=m.groups()
            data+=bytes.fromhex(s)
            instruction=' '.join(body.partition('#')[0].strip().split())
            if instruction.startswith('lock '):sites.append(instruction)
            if tag=='step_byte' and int(address,16)-start<512:
                if instruction.startswith('lock '):leading.append(instruction)
                elif instruction.startswith('call') and 'diagnostics::' in instruction:leading.append(instruction.partition('<')[2].rstrip('>'))
            mnemonics.append(' '.join(instruction.split()[:2 if instruction.startswith('lock ') else 1]))
        assert len(data)==size,(arm,tag,len(data),size)
        print(json.dumps(dict(arm=arm,part=tag,start=hex(start),size=size,
            sha256=digest(data),mnemonic_sha256=digest(' '.join(mnemonics).encode()),
            instructions=len(mnemonics),lock_sites=len(sites),
            **(dict(lock_asm=sites) if tag in ('report','enter','begin') else {}),
            **(dict(leading=leading) if leading else {})),separators=(',',':')))
for arm in sys.argv[1:]:read(arm)
