"""Compare actual ELF functions. Disassembler counts are static, not retired instructions."""
import subprocess,re,hashlib,collections,json,tempfile,os
def run(*args):return subprocess.check_output(args,text=True)
def sha(s):return hashlib.sha256(s.encode()).hexdigest()
out={}
intervals={}
import sys
from pathlib import Path
for arm,path in zip(('base','old','platform'),sys.argv[1:],strict=True):
    symbols={}
    for row in run('nm','-nSC',path).splitlines():
        m=re.match(r'([\da-f]+) ([\da-f]+) [tT] (.*)',row)
        if m:symbols[int(m[1],16)]=(int(m[2],16),m[3])
    chosen={}
    for a,(n,s) in symbols.items():
        if s=='nazo_state::journal::write_frame':chosen['frame']=a
        if s.startswith('<nazo_state::durable::PersistentStore<') and ', false>>::change::<(), ' in s and s.endswith('::insert::{closure#0}>'):chosen['update']=a
        if s=='u_control::main':chosen['driver']=a
    assert len(chosen)==3, chosen
    obj={}
    for label,start in chosen.items():
        size,symbol=symbols[start]
        dis=run('objdump','-d','--no-show-raw-insn','--start-address='+hex(start),'--stop-address='+hex(start+size),path)
        ops=[]
        for line in dis.splitlines():
            m=re.match(r'^\s*([\da-f]+):\s+(\S+)\s*(.*)$',line)
            if m:ops.append((int(m[1],16),m[2],m[3]))
        idx={a:i for i,(a,_,_) in enumerate(ops)}
        norm=[];calls=collections.Counter();update_calls=[]
        for a,op,args in ops:
            args=args.split('#')[0].strip()
            dest=re.match(r'^([\da-f]+)\s*<',args)
            if dest:
                addr=int(dest[1],16)
                args=('@'+str(idx[addr]) if addr in idx else symbols.get(addr,(0,'external'))[1])
                if op.startswith('call') and addr==chosen['update']:update_calls.append(hex(a))
            args=re.sub(r'-?0x[\da-f]+\(%rip\)','DISP(%rip)',args)
            if op.startswith('call'):calls[args]+=1
            norm.append(op+' '+args)
        obj[label]=dict(start=hex(start),bytes=size,instructions=len(ops),mnemonics_sha256=sha('\n'.join(o for _,o,_ in ops)),normalized_sha256=sha('\n'.join(norm)),static_calls=sum(calls.values()),direct_write_update_calls=update_calls)
        if label=='driver':
            hits=[]
            for i,(a,op,args) in enumerate(ops[:-1]):
                if op!='cmp' or '$0x4e20,' not in args:continue
                _,branch,dst=ops[i+1]
                if branch!='je':continue
                end=int(dst.split()[0],16)
                timed=[p for p in update_calls if a<int(p,16)<end]
                if not timed:continue
                assert len(timed)==1
                j=idx[end]
                lines=run('addr2line','-i','-e',path,timed[0]).strip().splitlines()
                assert any(line.endswith('u_control.rs:59') for line in lines)
                # Static interval from the iteration bound to its equality exit.
                intervals[arm]=[x for _,x,_ in ops[i:j]]
                hits.append(dict(start=hex(a),end=hex(end),overwrite_pc=timed[0],
                                 dwarf=[line.split('/')[-1] for line in lines],
                                 instructions=j-i,span_bytes=end-a,
                                 mnemonics_sha256=sha('\n'.join(op for _,op,_ in ops[i:j]))))
            assert len(hits)==1
            obj['timed_interval']=hits[0]
    with tempfile.TemporaryDirectory() as temp:
        dump=temp+'/text'
        run('objcopy','--dump-section','.text='+dump,path,temp+'/copy')
        obj['text_sha256']=hashlib.sha256(Path(dump).read_bytes()).hexdigest()
    obj['file_sha256']=hashlib.sha256(Path(path).read_bytes()).hexdigest()
    obj['build_id']=re.search(r'Build ID: (\w+)',run('readelf','-n',path))[1]
    out[arm]=obj
import difflib
out['base_to_old_interval_opcode_changes']=[
    dict(kind=tag,base_offset=i,old_offset=k,base=intervals['base'][i:j],old=intervals['old'][k:l])
    for tag,i,j,k,l in difflib.SequenceMatcher(None,intervals['base'],intervals['old'],autojunk=False).get_opcodes()
    if tag!='equal']
print(json.dumps(out,indent=2))
