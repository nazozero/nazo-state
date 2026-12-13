"""Real linked code, not hotness estimates. Focus the thread handle and the clock."""
import hashlib,json,re,subprocess as sp,sys
def output(*args):
    return sp.check_output(args,text=True)
for arm in sys.argv[1:]:
    p='bin/sessions-'+arm+'-builtin'
    found=0
    for line in output('nm','-SC',p).splitlines():
        m=re.fullmatch(r'([0-9a-f]+) ([0-9a-f]+) [tT] (.+)',line)
        if not m: continue
        start,size,fn=m.groups()
        if 'nazo_state_server' not in fn: continue
        if not (fn.endswith('::EmbeddedConnection>::execute') or fn.endswith('::cpu::Window>::start') or fn.endswith('::diagnostics::Turn>::cpu_at') or ('::embedded::dispatch' in fn and '{' not in fn) or fn.endswith('::diagnostics::Binding>::enter')):continue
        found+=1
        start=int(start,16);size=int(size,16)
        code=output('objdump','--no-show-raw-insn','-wdC','--start-address='+str(start),'--stop-address='+str(start+size),p)
        sites=[]
        for row in code.splitlines():
            fields=re.match(r'\s*([0-9a-f]+):\s+(.+)',row)
            if not fields:continue
            pc,ins=fields.groups()
            if 'lock ' in ins and ('inc' in ins or 'dec' in ins) and (int(pc,16)-start <1000 or 'Thread' in ins): sites.append([pc,ins.strip().split('#')[0].strip()])
            elif 'call' in ins and any(k in ins for k in ('Timespec>::now','Timespec>::sub_timespec','<getrusage','current::init_current','Window>::start','Turn>::cpu_at')):
                sites.append([pc,ins.strip()[:140]])
        print(json.dumps(dict(arm=arm,fn=fn,start=hex(start),size=size,sha=hashlib.sha256(code.encode()).hexdigest(),sites=sites),separators=(',',':')))
    assert found,arm
