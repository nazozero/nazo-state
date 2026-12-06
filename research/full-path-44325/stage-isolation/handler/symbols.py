import itertools,re,struct,subprocess,sys
from pathlib import Path

def sym(path):
    out={}
    for l in subprocess.check_output(['nm','-S','-C',str(path)],text=True).splitlines():
        cols=l.split(maxsplit=3)
        if len(cols)==4 and re.fullmatch(r'[0-9a-f]+',cols[0]) and re.fullmatch(r'[0-9a-f]+',cols[1]):
            out[cols[3]]=tuple(int(x,16) for x in cols[:2])
    return out

def raw(path,start,size):
    data=path.read_bytes()
    assert data[:6]==b'\x7fELF\x02\x01'
    phoff=struct.unpack_from('<Q',data,32)[0]
    stride,count=struct.unpack_from('<HH',data,54)
    for i in range(count):
        ptype,_,offset,vaddr,_,filesz,_,_=struct.unpack_from('<IIQQQQQQ',data,phoff+i*stride)
        if ptype==1 and vaddr<=start and start+size<=vaddr+filesz:
            off=offset+start-vaddr
            return data[off:off+size]
    raise ValueError('symbol not in a loaded file range')
def instructions(path,start,size):
    t=subprocess.check_output(['objdump','-d','-C','--no-show-raw-insn',f'--start-address={start}',f'--stop-address={start+size}',str(path)],text=True)
    arr=[]
    for line in t.splitlines():
        m=re.match(r'\s*([\da-f]+):\s*(.*)',line)
        if m:
            addr,inst=m.groups()
            arr.append((int(addr,16)-start,inst))
    return arr

a,b=map(Path,sys.argv[1:])
aa,bb=sym(a),sym(b)
need={
 'memory-step': lambda s:s=='<nazo_state_server::Connection>::step::<nazo_state::byte_memory::ByteStore>',
 'memory-get': lambda s:s.startswith('<nazo_state::byte_memory::ByteStore as nazo_state_server::engine::Engine>::get::<') and 'Connection>::step<nazo_state::byte_memory::ByteStore>' in s,
}
for label,test in need.items():
    keys=[s for s in aa.keys() & bb.keys() if test(s)]
    assert len(keys)==1,keys
    i,n=aa[keys[0]];j,m=bb[keys[0]]
    ta,tb=raw(a,i,n),raw(b,j,m)
    ai,bi=instructions(a,i,n),instructions(b,j,m)
    print(label,'sizes',n,m,'relative_instruction_offsets_equal',[o for o,_ in ai]==[o for o,_ in bi],
          'different_machine_bytes',sum(x!=y for x,y in itertools.zip_longest(ta,tb)))
    for x,y in zip(ai,bi):
        mnemonic=lambda z:z.split()[0]
        assert x[1] and y[1]
        if mnemonic(x[1])!=mnemonic(y[1]):
            print('different mnemonic',x,y)
    diff=[(x,y) for x,y in zip(ai,bi) if x!=y]
    print('operand_or_annotation_differences',len(diff))
    for x,y in diff[:8]: print(x,y)
