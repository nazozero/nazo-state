"""Static direct calls and .text size, not dynamic weights. Resolve numbers in the actual binaries."""
import json,subprocess as sp,re
for arm in ('base','anchor','first','focus'):
    binary='tcp/bin/focus' if arm=='focus' else '../load39/tcp/bin/'+arm
    text=next(int(l.split()[1]) for l in sp.check_output(['size','-A',binary],text=True).splitlines() if l.startswith('.text '))
    group=[]
    refs={}; span={}
    needles=['<nazo_state_server::Connection>::step_with_session','nazo_state_server::engine::execute_inner::','<nazo_state_server::diagnostics::Probe>::start','<nazo_state_server::diagnostics::Stats>::record','<nazo_state_server::client::Record>::note_command','<nazo_state_server::session::Session>::authorize','nazo_state_server::embedded::execute::']
    for l in sp.check_output(['nm','-S','-C',binary],text=True).splitlines():
        fields=l.split(None,3)
        if len(fields)!=4 or fields[2] not in ('t','T'):continue
        addr,n=int(fields[0],16),int(fields[1],16)
        sym=fields[-1]
        m=re.fullmatch(r'<nazo_state_server::resp::Args>::(at|get)(?:\.llvm\.\d+)?',sym)
        if m:
            refs[addr]=m[1]
            span[m[1]]=n
        if any(sym.startswith(s) for s in needles) and 'closure' not in sym:
            group.append((addr,n,sym[:131]))
    rec=[]
    for addr,n,sym in group:
        hits={'at':0,'get':0}
        if refs:
            raw=sp.check_output(['objdump','--no-show-raw-insn','-d',f'--start-address={addr}',f'--stop-address={addr+n}',binary],text=True)
            for target in re.findall(r'\bcallq?\s+([0-9a-f]+)\b',raw):
                if k:=refs.get(int(target,16)):hits[k]+=1
        rec.append(dict(name=sym,addr=hex(addr),bytes=n,calls=hits))
    assert rec
    print(json.dumps(dict(arm=arm,text=text,accessors=span,sites=rec),separators=(',',':')),flush=True)
