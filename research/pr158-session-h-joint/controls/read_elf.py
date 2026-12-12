"""Resolve x86_64 direct edges and ELF RELATIVE GOT entries. Not dynamic timing."""
from pathlib import Path
import subprocess as sp,sys,re,json
def cmd(*cmd):
    return sp.check_output(cmd,text=True)
def machine(arm):
    p=Path(arm,'target-builtin/release/nazo-state-server')
    pc={}
    tr='nazo_state_server::client::tracking::'
    names=dict(read=tr+'read',active=tr+'read_active',finish='<'+tr+'Read>::finish',complete='<'+tr+'Read>::complete',drop='<'+tr+'Read as core::ops::drop::Drop>::drop')
    direct='nazo_state_server::engine::execute_observed::<nazo_state_server::database::Database<nazo_state::byte_memory::ByteStore>'
    for l in cmd('nm','-CS','--defined-only',p).splitlines():
        parts=l.split(None,3)
        if len(parts)!=4 or parts[2].lower()!='t':continue
        a,b,_,sym=parts
        k=next((k for k,n in names.items() if n==sym),None)
        if sym.startswith(direct): k='engine'
        if sym.startswith('<nazo_state_server::Connection>::step_with_session::<nazo_state::byte_memory::ByteStore>'):k='tcp'
        if sym.startswith('nazo_state_server::embedded::dispatch_inner::<nazo_state::byte_memory::ByteStore>'): k='embedded'
        if k and int(b,16)>pc.get(k,(0,0))[1]:pc[k]=(int(a,16),int(b,16))
    addrs={a:k for k,(a,n) in pc.items()}
    got={}
    for l in cmd('readelf','-rW',p).splitlines():
        f=l.split()
        if len(f)==4 and f[2]=='R_X86_64_RELATIVE' and int(f[3],16) in addrs:got[int(f[0],16)]=int(f[3],16)
    for k,(a,n) in pc.items():
        body=cmd('objdump','-d','--no-show-raw-insn','--start-address='+hex(a),'--stop-address='+hex(a+n),p)
        ins=[re.sub(' <[^>]+>','',s.strip()) for s in body.splitlines() if re.match(r'^\s*[a-f0-9]+:\s+',s)]
        edges=[]
        for i,s in enumerate(ins):
            direct=re.search(r'\s(?:call|jmp)q?\s+([a-f0-9]+)',s)
            indirect=re.search(r'\s(?:call|jmp)q?\s+\*[^#]+#\s*([a-f0-9]+)',s)
            dest=int(direct[1],16) if direct else got.get(int(indirect[1],16)) if indirect else None
            if dest in addrs: edges.append([s,addrs[dest]])
        print(json.dumps(dict(arm=arm,site=k,addr=hex(a),size=n,edges=edges,
                              entry=ins[:25] if k in names else []),separators=(',',':')),flush=True)
for v in sys.argv[1:]: machine(v)
