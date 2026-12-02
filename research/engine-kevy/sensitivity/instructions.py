"""Compare the exact normal single-key overwrite monomorphization in the executed Linux observers."""
import collections,difflib,hashlib,json,re,subprocess,sys
from pathlib import Path
args=list(map(Path,sys.argv[1:]))
def command(*args):
    return subprocess.check_output(args,text=True)
def extract(exe):
    symbols=[]
    names={}
    for line in command("nm","-SC","--defined-only",exe).splitlines():
        parts=line.split(None,3)
        if len(parts)!=4:continue
        at,n,kind,sym=parts
        names[int(at,16)]=sym
        if sym.startswith("<nazo_state::store::Store<[u8; 16], alloc::vec::Vec<u8>>>::mutate::<(), !,") and ">::insert::{closure#0}" in sym:
            symbols.append((int(at,16),int(n,16),sym))
    assert len(symbols)==1,symbols
    begin,size,sym=symbols[0]
    relocs={}
    for line in command("readelf","-rW",exe).splitlines():
        fields=line.split()
        if len(fields)>=4 and re.fullmatch("[a-f0-9]{16}",fields[0]):
            if fields[2]=="R_X86_64_RELATIVE":
                relocs[int(fields[0],16)]=names.get(int(fields[3],16))
            elif len(fields)>=5:
                relocs[int(fields[0],16)]=fields[4]
    lines=command("objdump","-dwC","--no-show-raw-insn",f"--start-address={begin}",f"--stop-address={begin+size}",exe)
    rows=[]
    for line in lines.splitlines():
        m=re.match(r"^\s*([0-9a-f]+):\s+([a-z0-9.]+)\s*(.*?)\s*$",line)
        if m:rows.append((int(m[1],16),m[2],m[3]))
    index={pc:i for i,(pc,*_) in enumerate(rows)}
    normal=[]
    for pc,op,arg in rows:
        if op.startswith("j") or op.startswith("call"):
            target=re.match(r"^([0-9a-f]+)\s+<(.*)>$",arg)
            if target:
                addr=int(target[1],16)
                arg="label_"+str(index[addr]) if addr in index else target[2]
        if "(%rip)" in arg:
            body,_,label=arg.partition("#")
            # Keep symbolic call and data names when objdump resolves one.
            dest=re.search(r"<(.+)>",label)
            name=dest[1] if dest else "unresolved"
            if op=="call":
                pc_match=re.search(r"\b([0-9a-f]+)\s+<",label)
                resolved=relocs.get(int(pc_match[1],16)) if pc_match else None
                name=resolved or name
            # GOT and read-only data may resolve to an offset within the nearest unrelated symbol.
            arg=re.sub(r"-?(?:0x)?[0-9a-f]+\(%rip\)", "DISP(%rip)",body).strip()+" -> "+name
        normal.append((op+" "+arg).rstrip())
    with exe.open("rb") as f:elf=hashlib.file_digest(f,"sha256").hexdigest()
    return normal,dict(elf=elf,start=hex(begin),bytes=size,symbol=sym,instructions=len(normal),opcodes=dict(collections.Counter(op for _,op,_ in rows)))
left,info1=extract(args[0]);right,info2=extract(args[1])
def basic(xs):
    return [x.split(" -> ")[0] for x in xs]
a,b=basic(left),basic(right)
op1=[i.split()[0] for i in left];op2=[i.split()[0] for i in right]
delta=list(difflib.unified_diff(left,right,fromfile="parent",tofile="combination",n=0,lineterm=""))
meta={"parent":info1,"combination":info2,"same_opcode_sequence":op1==op2,"same_instructions_except_rip_symbols":a==b,
      "same_with_objdump_resolved_names":left==right,"opcode_sequence_sha256":[hashlib.sha256("\n".join(x).encode()).hexdigest() for x in (op1,op2)],
      "unequal_groups":[[tag,i,j,k,l] for tag,i,j,k,l in difflib.SequenceMatcher(None,a,b,autojunk=False).get_opcodes() if tag!="equal"]}
p=args[2];p.mkdir();(p/"comparison.json").write_text(json.dumps(meta,indent=2)+"\n")
(p/"normal.diff").write_text("\n".join(delta)+"\n")
