import subprocess as sp,re,sys,json
for a in sys.argv[1:]:
    prog="bin/"+a
    for l in sp.check_output(["nm","-SC",prog],text=True).splitlines():
        if not re.search(r'diagnostics::Probe>::(start|report)$|client::Registry>::admit_(inner|controlled)|client::pause::Activity as core::ops::drop::Drop|diagnostics::Stats>::(record|error|slow_entry)$', l):continue
        pos,n,mode,name=l.split(None,3)
        first=int(pos,16);size=int(n,16)
        asm=sp.check_output(['objdump','-d','--no-show-raw-insn','--start-address='+hex(first),'--stop-address='+hex(first+size),prog],text=True)
        print(json.dumps(dict(arm=a,symbol=name[:140],start=pos,size=size,calls=len(re.findall(r'\bcallq?\s',asm)),locked=len(re.findall(r'\block\s|\bxchg\s[^\n]*\(',asm)),lines=sum('\t' in x for x in asm.splitlines()))))
